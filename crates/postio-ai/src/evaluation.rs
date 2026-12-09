use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use postio_classify::{
    BodyMessage, Facts, FiledMessage, ModelLayer, NeedsAction, OwnText, ReasonKind, Rules, Senders,
    Unavailable,
};
use postio_model::{AccountId, EmailAddress, Identity, MailboxId, MailboxRole, Message, ThreadId};
use serde_json::Value;

use crate::client::Model;
use crate::filing::FilingModel;
use crate::follow_up::FollowUps;
use crate::needs_action::NeedsActionModel;
use crate::pressing::{Pressing, Ranked};
use crate::scam::ScamWarnings;

const NEEDS_ACTION_SET: &str = include_str!("../data/needs-action-set.json");
const FILING_SET: &str = include_str!("../data/filing-set.json");
const FOLLOW_UP_SET: &str = include_str!("../data/follow-up-set.json");
const PRESSING_SET: &str = include_str!("../data/pressing-set.json");
const SCAM_SET: &str = include_str!("../data/scam-set.json");
const RECORD: &str = include_str!("../data/evaluations.json");

/// Over one labelled set: a mark on a message that asks counts as right, as does no mark on one
/// that does not.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Tally {
    pub right: u32,
    pub wrong_marks: u32,
    pub missed: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Evaluation {
    pub messages: u32,
    pub model: Tally,
    /// The same messages through the path that works without the model.
    pub without_model: Tally,
    /// Questions the model did not answer, so the detector answered in its place.
    pub fell_back: u32,
}

impl Evaluation {
    /// At least as many right as the detector, no more wrong marks, and answered by the model
    /// itself for nine in ten messages, so a model that was not there is not measured as good.
    pub fn passes(&self) -> bool {
        self.model.right >= self.without_model.right
            && self.model.wrong_marks <= self.without_model.wrong_marks
            && self.fell_back * 10 <= self.messages
    }
}

/// The needs-action question, through `model` and through the built-in detector, over the set
/// shipped with this crate.
pub fn needs_action(model: Arc<dyn Model>) -> Evaluation {
    let set: Value = serde_json::from_str(NEEDS_ACTION_SET).expect("the set is JSON");
    let reader = &set["reader"];
    let identities = vec![Identity::new(
        AccountId::new(1),
        EmailAddress::new(
            reader["name"].as_str(),
            reader["address"].as_str().unwrap_or(""),
        ),
    )];
    let asked = Counting {
        layer: NeedsActionModel::new(model),
        fell_back: AtomicU32::new(0),
    };
    let mut evaluation = Evaluation {
        messages: 0,
        model: Tally::default(),
        without_model: Tally::default(),
        fell_back: 0,
    };
    for labelled in set["messages"].as_array().into_iter().flatten() {
        let message = letter(labelled, &identities[0].address);
        let text = labelled["text"].as_str().unwrap_or_default();
        let body = BodyMessage {
            filed: FiledMessage {
                message: &message,
                thread: None,
                role: MailboxRole::Inbox,
            },
            identities: &identities,
        };
        let asks = labelled["asks"].as_bool().unwrap_or(false);
        let by_detector = postio_classify::at_body(&body, &OwnText::new(text), &Everyone, &Shipped);
        let by_model = postio_classify::at_body_with(
            &body,
            &OwnText::new(text),
            &Everyone,
            &Shipped,
            Some(&asked),
        );
        count(
            &mut evaluation.without_model,
            asks,
            by_detector.marker.is_some(),
        );
        count(&mut evaluation.model, asks, by_model.marker.is_some());
        evaluation.messages += 1;
    }
    evaluation.fell_back = asked.fell_back.load(Ordering::Relaxed);
    evaluation
}

/// The filter question, through `model` and through the guards and rules alone, over the set
/// shipped with this crate. A wrong mark is mail filed that belongs in the inbox. Each message has
/// a thread of its own, since mail with none is guarded and never filed.
pub fn filing(model: Arc<dyn Model>) -> Evaluation {
    let set: Value = serde_json::from_str(FILING_SET).expect("the set is JSON");
    let asked = Counting {
        layer: FilingModel::new(model),
        fell_back: AtomicU32::new(0),
    };
    let mut evaluation = Evaluation {
        messages: 0,
        model: Tally::default(),
        without_model: Tally::default(),
        fell_back: 0,
    };
    let reader = EmailAddress::new(Some("Ada Norwood"), "ada@example.com");
    for (number, labelled) in set["messages"].as_array().into_iter().flatten().enumerate() {
        let mut message = letter(labelled, &reader);
        message.preview = labelled["preview"].as_str().map(str::to_owned);
        if labelled["list"].as_bool() == Some(true) {
            message.list_id = Some("<list.example>".to_owned());
        }
        let filed = FiledMessage {
            message: &message,
            thread: Some(ThreadId::new(number as i64 + 1)),
            role: MailboxRole::Inbox,
        };
        let belongs_filed = labelled["filed"].as_bool().unwrap_or(false);
        let by_rules = postio_classify::at_filing(&filed, &Nobody, &Shipped);
        let by_model = postio_classify::at_filing_with(&filed, &Nobody, &Shipped, Some(&asked));
        count(
            &mut evaluation.without_model,
            belongs_filed,
            by_rules.filter.is_some(),
        );
        count(
            &mut evaluation.model,
            belongs_filed,
            by_model.filter.is_some(),
        );
        evaluation.messages += 1;
    }
    evaluation.fell_back = asked.fell_back.load(Ordering::Relaxed);
    evaluation
}

pub fn follow_ups(model: Arc<dyn Model>) -> Evaluation {
    let asked = FollowUps::new(model);
    judged(FOLLOW_UP_SET, "asks", |labelled| {
        let text = labelled["text"].as_str().unwrap_or_default();
        asked
            .asked(&OwnText::new(text), None)
            .map(|found| found.is_some())
    })
}

fn judged(set: &str, label: &str, ask: impl Fn(&Value) -> Result<bool, Unavailable>) -> Evaluation {
    let set: Value = serde_json::from_str(set).expect("the set is JSON");
    let mut evaluation = Evaluation {
        messages: 0,
        model: Tally::default(),
        without_model: Tally::default(),
        fell_back: 0,
    };
    for labelled in set["messages"].as_array().into_iter().flatten() {
        let asks = labelled[label].as_bool().unwrap_or(false);
        let marked = ask(labelled).unwrap_or_else(|Unavailable| {
            evaluation.fell_back += 1;
            false
        });
        count(&mut evaluation.without_model, asks, false);
        count(&mut evaluation.model, asks, marked);
        evaluation.messages += 1;
    }
    evaluation
}

pub fn scam_warnings(model: Arc<dyn Model>) -> Evaluation {
    let asked = ScamWarnings::new(model);
    judged(SCAM_SET, "scam", |labelled| {
        let text = labelled["text"].as_str().unwrap_or_default();
        asked
            .warns(&OwnText::new(text), None)
            .map(|found| found.is_some())
    })
}

/// The order of Needs you, through `model` and through `rule_order`, counted over every pair a
/// person ordered. A list the model did not order keeps the rule order and counts as fallen back.
pub fn pressing(model: Arc<dyn Model>) -> Evaluation {
    let set: Value = serde_json::from_str(PRESSING_SET).expect("the set is JSON");
    let pressing = Pressing::new(model);
    let mut evaluation = Evaluation {
        messages: 0,
        model: Tally::default(),
        without_model: Tally::default(),
        fell_back: 0,
    };
    for case in set["cases"].as_array().into_iter().flatten() {
        let candidates = case["candidates"].as_array().cloned().unwrap_or_default();
        let wanted: Vec<usize> = case["order"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|index| index.as_u64().map(|index| index as usize))
            .collect();
        let mut rows: Vec<postio_model::today::NeedsYou> = candidates
            .iter()
            .enumerate()
            .map(|(index, candidate)| needs_you(index, candidate))
            .collect();
        postio_model::today::rule_order(&mut rows);
        let by_rules: Vec<usize> = rows.iter().map(|row| row.message.get() as usize).collect();
        let shown: Vec<Ranked<'_>> = candidates
            .iter()
            .map(|candidate| Ranked {
                sender: candidate["sender"].as_str(),
                subject: candidate["subject"].as_str(),
                excerpt: candidate["excerpt"].as_str(),
                due: candidate["due"].as_str().filter(|due| !due.is_empty()),
            })
            .collect();
        let by_model = match pressing.order(&shown, None) {
            Ok(Some(order)) => order,
            _ => {
                evaluation.fell_back += 1;
                by_rules.clone()
            }
        };
        pairs(&mut evaluation.without_model, &wanted, &by_rules);
        pairs(&mut evaluation.model, &wanted, &by_model);
        evaluation.messages += 1;
    }
    evaluation
}

fn pairs(tally: &mut Tally, wanted: &[usize], shown: &[usize]) {
    let place = |order: &[usize], index: usize| order.iter().position(|at| *at == index);
    for (at, first) in wanted.iter().enumerate() {
        for second in &wanted[at + 1..] {
            if place(shown, *first) < place(shown, *second) {
                tally.right += 1;
            } else {
                tally.wrong_marks += 1;
            }
        }
    }
}

fn needs_you(index: usize, candidate: &Value) -> postio_model::today::NeedsYou {
    let day = |text: &str| {
        jiff::civil::Date::strptime("%Y-%m-%d", text)
            .ok()
            .and_then(|date| {
                date.at(12, 0, 0, 0)
                    .to_zoned_datetime(jiff::tz::TimeZone::UTC)
                    .ok()
            })
            .map(|zoned| zoned.timestamp())
    };
    let sent = jiff::civil::date(2026, 9, 26)
        .at(12, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .expect("a day every zone has")
        .timestamp();
    let age = candidate["age_days"].as_i64().unwrap_or(0);
    postio_model::today::NeedsYou {
        message: postio_model::MessageId::new(index as i64),
        thread: None,
        account: AccountId::new(1),
        kind: if candidate["kind"].as_str() == Some("todo") {
            postio_model::listing::MarkerKind::Todo
        } else {
            postio_model::listing::MarkerKind::Question
        },
        due_at: candidate["due"].as_str().and_then(day),
        excerpt: None,
        subject: None,
        received_at: sent - jiff::SignedDuration::from_hours(24 * age),
        sender: None,
        sender_address: None,
        sender_sent_count: candidate["sent_count"].as_u64().unwrap_or(0) as u32,
    }
}

/// Whether the record shipped with the app says `feature` passed on the system model that
/// names itself `identity`.
pub fn passed(feature: &str, identity: &str) -> bool {
    passed_in(RECORD, feature, identity)
}

fn passed_in(record: &str, feature: &str, identity: &str) -> bool {
    let record: Value = serde_json::from_str(record).expect("the record is JSON");
    record["passed"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|row| {
            row["feature"].as_str() == Some(feature) && row["system"].as_str() == Some(identity)
        })
}

fn count(tally: &mut Tally, asks: bool, marked: bool) {
    match (asks, marked) {
        (true, true) | (false, false) => tally.right += 1,
        (false, true) => tally.wrong_marks += 1,
        (true, false) => tally.missed += 1,
    }
}

fn letter(labelled: &Value, reader: &EmailAddress) -> Message {
    let sent = jiff::civil::datetime(2026, 9, 26, 12, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .expect("a day every zone has")
        .timestamp();
    let mut message = Message::new(AccountId::new(1), MailboxId::new(1), sent);
    message.date = Some(sent);
    message.from = vec![EmailAddress::new(
        labelled["from_name"].as_str(),
        labelled["from"].as_str().unwrap_or_default(),
    )];
    message.to = vec![reader.clone()];
    message.subject = labelled["subject"].as_str().map(str::to_owned);
    message
}

struct Counting<L> {
    layer: L,
    fell_back: AtomicU32,
}

impl<L: ModelLayer> ModelLayer for Counting<L> {
    fn filter(&self, message: &FiledMessage<'_>) -> Result<Option<ReasonKind>, Unavailable> {
        let answer = self.layer.filter(message);
        if answer.is_err() {
            self.fell_back.fetch_add(1, Ordering::Relaxed);
        }
        answer
    }

    fn needs_action(
        &self,
        message: &BodyMessage<'_>,
        text: &OwnText<'_>,
    ) -> Result<Option<NeedsAction>, Unavailable> {
        let answer = self.layer.needs_action(message, text);
        if answer.is_err() {
            self.fell_back.fetch_add(1, Ordering::Relaxed);
        }
        answer
    }
}

struct Everyone;

impl Facts for Everyone {
    fn wrote_to(&self, _: &EmailAddress) -> bool {
        true
    }
    fn took_part(&self, _: ThreadId) -> bool {
        true
    }
    fn own_domain(&self, _: &EmailAddress) -> bool {
        false
    }
    fn never_filter(&self, _: &EmailAddress) -> bool {
        true
    }
}

struct Nobody;

impl Facts for Nobody {
    fn wrote_to(&self, _: &EmailAddress) -> bool {
        false
    }
    fn took_part(&self, _: ThreadId) -> bool {
        false
    }
    fn own_domain(&self, _: &EmailAddress) -> bool {
        false
    }
    fn never_filter(&self, _: &EmailAddress) -> bool {
        false
    }
}

struct Shipped;

impl Rules for Shipped {
    fn senders(&self) -> &Senders {
        Senders::shipped()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeSystemModel;
    use crate::{System, SystemRefusal};

    fn through(answer: &str) -> Evaluation {
        let model = FakeSystemModel::always(Ok(answer.to_owned()));
        needs_action(Arc::new(System::new(Arc::new(model))))
    }

    #[test]
    fn a_model_that_never_marks_misses_every_message_that_asks() {
        let evaluation = through(r#"{"kind":"none","quote":"","due":""}"#);
        assert_eq!(evaluation.messages, 30);
        assert_eq!(evaluation.model.wrong_marks, 0);
        assert_eq!(evaluation.model.missed, 12);
        assert_eq!(evaluation.model.right, 18);
        assert_eq!(evaluation.fell_back, 0);
    }

    #[test]
    fn a_model_that_is_not_there_is_not_measured_as_good() {
        let model = FakeSystemModel::always(Err(SystemRefusal::Unavailable));
        let evaluation = needs_action(Arc::new(System::new(Arc::new(model))));
        assert_eq!(
            evaluation.model, evaluation.without_model,
            "the detector answered"
        );
        assert!(!evaluation.passes(), "{evaluation:?}");
    }

    fn followed(answer: &str) -> Evaluation {
        let model = FakeSystemModel::always(Ok(answer.to_owned()));
        follow_ups(Arc::new(System::new(Arc::new(model))))
    }

    #[derive(Debug)]
    struct QuotesEverything;

    impl Model for QuotesEverything {
        fn ask(
            &self,
            question: &crate::Question<'_>,
        ) -> Result<serde_json::Map<String, Value>, crate::AiError> {
            let line = question
                .data
                .lines()
                .max_by_key(|line| line.len())
                .unwrap_or_default();
            Ok(serde_json::json!({"kind": if question.schema.name == "scam_warning" { "scam" } else { "question" }, "quote": line})
                .as_object()
                .cloned()
                .expect("an object"))
        }
    }

    #[derive(Debug)]
    struct QuotesWhenScam;

    impl Model for QuotesWhenScam {
        fn ask(
            &self,
            question: &crate::Question<'_>,
        ) -> Result<serde_json::Map<String, Value>, crate::AiError> {
            let lowered = question.data.to_lowercase();
            let scam = [
                "password",
                "gift card",
                "transfer the",
                "handling fee",
                "customs fee",
                "refund of",
                "recovery phrase",
                "send us 700",
            ]
            .iter()
            .any(|word| lowered.contains(word));
            let line = question
                .data
                .lines()
                .max_by_key(|line| line.len())
                .unwrap_or_default();
            Ok(serde_json::json!({"kind": if scam {"scam"} else {"none"}, "quote": if scam {line} else {""}})
                .as_object()
                .cloned()
                .expect("an object"))
        }
    }

    #[test]
    fn a_model_that_brings_nothing_back_matches_the_path_without_it() {
        let evaluation = followed(r#"{"kind":"none","quote":""}"#);
        assert_eq!(evaluation.messages, 20);
        assert_eq!(
            evaluation.model,
            Tally {
                right: 12,
                wrong_marks: 0,
                missed: 8
            }
        );
        assert_eq!(evaluation.model, evaluation.without_model);
        assert!(evaluation.passes(), "{evaluation:?}");
    }

    #[test]
    fn a_model_that_brings_everything_back_fails_on_its_false_alarms() {
        let evaluation = follow_ups(Arc::new(QuotesEverything));
        assert_eq!(
            evaluation.model,
            Tally {
                right: 8,
                wrong_marks: 12,
                missed: 0
            }
        );
        assert!(!evaluation.passes(), "{evaluation:?}");
    }

    #[test]
    fn follow_ups_are_not_measured_as_good_when_the_model_is_not_there() {
        let model = FakeSystemModel::always(Err(SystemRefusal::Unavailable));
        let evaluation = follow_ups(Arc::new(System::new(Arc::new(model))));
        assert_eq!(evaluation.fell_back, 20);
        assert!(!evaluation.passes(), "{evaluation:?}");
    }

    fn warned(answer: &str) -> Evaluation {
        let model = FakeSystemModel::always(Ok(answer.to_owned()));
        scam_warnings(Arc::new(System::new(Arc::new(model))))
    }

    #[test]
    fn a_model_that_warns_on_nothing_matches_the_path_without_it() {
        let evaluation = warned(r#"{"kind":"none","quote":""}"#);
        assert_eq!(evaluation.messages, 24);
        assert_eq!(
            evaluation.model,
            Tally {
                right: 16,
                wrong_marks: 0,
                missed: 8
            }
        );
        assert_eq!(evaluation.model, evaluation.without_model);
        assert!(evaluation.passes(), "{evaluation:?}");
    }

    #[test]
    fn a_model_that_warns_on_everything_fails_on_its_false_alarms() {
        let evaluation = scam_warnings(Arc::new(QuotesEverything));
        assert_eq!(
            evaluation.model,
            Tally {
                right: 8,
                wrong_marks: 16,
                missed: 0
            }
        );
        assert!(!evaluation.passes(), "{evaluation:?}");
    }

    #[test]
    fn a_model_that_catches_every_scam_but_alarms_on_a_mere_mention_of_a_password_fails() {
        let model = Arc::new(QuotesWhenScam);
        let evaluation = scam_warnings(model);
        assert_eq!(evaluation.model.missed, 0);
        assert_eq!(evaluation.model.wrong_marks, 3);
        assert!(!evaluation.passes(), "{evaluation:?}");
    }

    #[test]
    fn the_detector_is_measured_over_the_same_set() {
        let evaluation = through(r#"{"kind":"none","quote":"","due":""}"#);
        let detector = evaluation.without_model;
        assert_eq!(detector.right + detector.wrong_marks + detector.missed, 30);
    }

    #[test]
    fn a_model_that_keeps_everything_files_only_what_the_rules_file() {
        let model = FakeSystemModel::always(Ok(r#"{"file":"inbox"}"#.to_owned()));
        let evaluation = filing(Arc::new(System::new(Arc::new(model))));
        assert_eq!(evaluation.messages, 30);
        assert_eq!(evaluation.model, evaluation.without_model);
        assert_eq!(
            evaluation.without_model.wrong_marks, 0,
            "the rules file no person's mail"
        );
        assert!(
            evaluation.without_model.missed > 0,
            "the rules leave some for the model"
        );
    }

    #[test]
    fn a_model_that_files_everything_it_is_asked_files_people_s_mail() {
        let model = FakeSystemModel::always(Ok(r#"{"file":"promotion"}"#.to_owned()));
        let evaluation = filing(Arc::new(System::new(Arc::new(model))));
        assert!(evaluation.model.missed < evaluation.without_model.missed);
        assert!(evaluation.model.wrong_marks > 0);
        assert!(!evaluation.passes(), "{evaluation:?}");
    }

    fn labelled_order(case: usize) -> Vec<usize> {
        let set: Value = serde_json::from_str(PRESSING_SET).expect("JSON");
        set["cases"][case]["order"]
            .as_array()
            .expect("an order")
            .iter()
            .map(|index| index.as_u64().expect("an index") as usize)
            .collect()
    }

    fn ranking(order: &[usize]) -> Result<String, SystemRefusal> {
        let rows: Vec<String> = order
            .iter()
            .map(|index| format!(r#"{{"number":{}}}"#, index + 1))
            .collect();
        Ok(format!(r#"{{"ranked":[{}]}}"#, rows.join(",")))
    }

    fn ordered_by(answers: Vec<Result<String, SystemRefusal>>) -> Evaluation {
        let model = FakeSystemModel::replying(answers);
        pressing(Arc::new(System::new(Arc::new(model))))
    }

    #[test]
    fn a_model_that_orders_as_a_person_does_agrees_on_every_pair() {
        let evaluation = ordered_by((0..8).map(|case| ranking(&labelled_order(case))).collect());
        assert_eq!(evaluation.messages, 8);
        assert_eq!(evaluation.model.right, 48);
        assert_eq!(evaluation.model.wrong_marks, 0);
        assert_eq!(evaluation.fell_back, 0);
        assert!(evaluation.passes(), "{evaluation:?}");
    }

    #[test]
    fn a_model_that_orders_backwards_does_not_pass() {
        let evaluation = ordered_by(
            (0..8)
                .map(|case| {
                    let mut order = labelled_order(case);
                    order.reverse();
                    ranking(&order)
                })
                .collect(),
        );
        assert_eq!(evaluation.model.right, 0);
        assert!(!evaluation.passes(), "{evaluation:?}");
    }

    #[test]
    fn a_model_that_is_not_there_leaves_the_rule_order_and_is_not_measured_as_good() {
        let evaluation = ordered_by(vec![Err(SystemRefusal::Unavailable); 8]);
        assert_eq!(evaluation.fell_back, 8);
        assert_eq!(evaluation.model, evaluation.without_model);
        assert!(!evaluation.passes(), "{evaluation:?}");
    }

    #[test]
    fn the_rule_order_is_measured_over_the_same_pairs() {
        let evaluation = ordered_by(vec![Err(SystemRefusal::Unavailable); 8]);
        let rules = evaluation.without_model;
        assert_eq!(rules.right + rules.wrong_marks + rules.missed, 48);
        assert!(rules.wrong_marks > 0, "the labels are not just the rules");
        assert!(
            rules.right > rules.wrong_marks,
            "the rules are mostly right"
        );
    }

    #[test]
    fn nothing_has_passed_until_a_measurement_is_recorded() {
        assert!(!passed("needs_action", "macOS 99"));
        let record = r#"{"passed":[{"feature":"needs_action","system":"macOS 27"}]}"#;
        assert!(passed_in(record, "needs_action", "macOS 27"));
        assert!(
            !passed_in(record, "needs_action", "macOS 28"),
            "a newer macOS waits for its own"
        );
        assert!(
            !passed_in(record, "filing", "macOS 27"),
            "a pass is for one feature"
        );
    }
}
