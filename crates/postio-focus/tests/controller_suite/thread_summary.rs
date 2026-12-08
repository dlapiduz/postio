use crate::search_support::{asks, shown};
use postio_client::protocol::{ThreadSummaryReply, ThreadSummarySource};
use postio_config::paths::Platform;
use postio_config::{Config, FocusConfig};
use postio_core::CommandId;
use postio_focus::{
    Effect, FocusController, Input, Intent, Policy, Reply, Request, RowFacts, Rows,
    ThreadSummaryBody, ThreadSummaryView,
};
use postio_model::summary::{SummaryReference, ThreadKind, ThreadStatement, ThreadSynopsis};
use postio_model::{MessageId, ThreadId};

struct List;

impl Rows for List {
    fn len(&self) -> u32 {
        3
    }
    fn facts(&self, position: u32) -> Option<RowFacts> {
        (position < 3).then(|| RowFacts {
            id: MessageId::new(100 + i64::from(position)),
            digest: false,
            threads: vec![ThreadId::new(500 + i64::from(position))],
            writes: false,
        })
    }
    fn position_of(&self, message: MessageId) -> Option<u32> {
        (0..3).find(|at| self.facts(*at).is_some_and(|row| row.id == message))
    }
}

fn config(model: &str) -> FocusConfig {
    Config::from_toml_str(model).expect("a config").focus
}

const MODEL: &str =
    "[focus.model]\nendpoint = \"http://127.0.0.1:11434/v1\"\nmodel = \"a-small-model\"\n";

fn on_row_two(config: FocusConfig) -> FocusController {
    let mut focus = FocusController::new(Policy::for_platform(Platform::Freedesktop));
    let _ = focus.handle(Input::Config(config));
    let _ = focus.landed(&List, true);
    let _ = focus.handle_on(Input::Command(CommandId::NextMessage), &List);
    let _ = focus.handle_on(Input::Command(CommandId::NextMessage), &List);
    focus
}

fn run(focus: &mut FocusController, command: CommandId) -> Vec<Effect> {
    focus.handle_on(Input::Command(command), &List)
}

fn drawn(effects: &[Effect]) -> Option<Option<ThreadSummaryView>> {
    shown(effects)
        .into_iter()
        .rev()
        .find_map(|intent| match intent {
            Intent::ThreadSummary(view) => Some(view.map(|view| *view)),
            _ => None,
        })
}

fn statement(kind: ThreadKind, text: &str, number: u32, message: i64) -> ThreadStatement {
    ThreadStatement {
        kind,
        text: text.to_owned(),
        reference: SummaryReference {
            number,
            message: MessageId::new(message),
            excerpt: format!("passage {number}"),
        },
    }
}

fn written() -> ThreadSummaryReply {
    ThreadSummaryReply::Written {
        synopsis: ThreadSynopsis {
            statements: vec![
                statement(ThreadKind::Open, "The budget is not yet sent.", 2, 101),
                statement(ThreadKind::Decided, "The launch moves to May.", 1, 100),
            ],
            newest: MessageId::new(102),
            used: 2,
            messages: 2,
        },
        model: "a-small-model".to_owned(),
        sources: vec![
            ThreadSummarySource {
                message: MessageId::new(100),
                sender: "Grace".to_owned(),
                sent: None,
            },
            ThreadSummarySource {
                message: MessageId::new(101),
                sender: "Ada".to_owned(),
                sent: None,
            },
        ],
    }
}

fn summarised(focus: &mut FocusController, reply: ThreadSummaryReply) -> Vec<Effect> {
    let asking = run(focus, CommandId::SummariseThread);
    let (ticket, request) = asks(&asking)
        .into_iter()
        .find(|(_, request)| matches!(request, Request::ThreadSummary { .. }))
        .expect("the model is asked");
    let Request::ThreadSummary { stamp, .. } = request else {
        unreachable!()
    };
    focus.handle_on(
        Input::Reply(
            ticket,
            Reply::ThreadSummary {
                stamp,
                answer: Ok(reply),
            },
        ),
        &List,
    )
}

#[test]
fn with_no_model_the_key_does_nothing_and_asks_nothing() {
    let mut focus = on_row_two(FocusConfig::default());
    let effects = run(&mut focus, CommandId::SummariseThread);
    assert!(asks(&effects).is_empty(), "{effects:?}");
    assert_eq!(drawn(&effects), None);

    let mut off = on_row_two(config(&format!("{MODEL}thread_summary = false\n")));
    assert!(asks(&run(&mut off, CommandId::SummariseThread)).is_empty());
}

#[test]
fn the_key_asks_for_the_cursor_s_message_and_draws_the_wait_at_once() {
    let mut focus = on_row_two(config(MODEL));
    let effects = run(&mut focus, CommandId::SummariseThread);
    let asked: Vec<MessageId> = asks(&effects)
        .into_iter()
        .filter_map(|(_, request)| match request {
            Request::ThreadSummary { message, .. } => Some(message),
            _ => None,
        })
        .collect();
    assert_eq!(asked, [MessageId::new(102)]);
    let view = drawn(&effects).flatten().expect("a card at once");
    assert_eq!(
        view.body,
        ThreadSummaryBody::Waiting("Summarising\u{2026}".to_owned())
    );
}

#[test]
fn a_written_summary_reads_under_headings_with_its_footer() {
    let mut focus = on_row_two(config(MODEL));
    let landed = summarised(&mut focus, written());
    let view = drawn(&landed).flatten().expect("the summary");
    let ThreadSummaryBody::Sections { sections, focused } = &view.body else {
        panic!("{view:?}");
    };
    let headings: Vec<&str> = sections.iter().map(|section| section.heading).collect();
    assert_eq!(headings, ["Decided", "Open"]);
    assert_eq!(*focused, Some(0));
    assert_eq!(
        view.footer.as_deref(),
        Some("Written by a-small-model on this computer \u{b7} All 2 messages")
    );
}

#[test]
fn references_are_walked_opened_and_left_with_the_keys_the_reader_already_has() {
    let mut focus = on_row_two(config(MODEL));
    let _ = summarised(&mut focus, written());

    let moved = run(&mut focus, CommandId::NextInConversation);
    let ThreadSummaryBody::Sections { focused, .. } =
        drawn(&moved).flatten().expect("redrawn").body
    else {
        panic!("sections")
    };
    assert_eq!(focused, Some(1));

    let opened = run(&mut focus, CommandId::OpenMessage);
    let card = drawn(&opened).flatten().expect("the passage");
    assert_eq!(
        card.reference,
        Some((MessageId::new(101), "passage 2".to_owned())),
        "the message it quotes is the one to show, the passage the one to mark"
    );
    let ThreadSummaryBody::Passage { title, quote } = card.body else {
        panic!("a passage")
    };
    assert_eq!(title, "[2] Ada");
    assert_eq!(quote, "passage 2");

    let back = run(&mut focus, CommandId::Back);
    let again = drawn(&back).flatten().expect("the summary again");
    assert!(matches!(again.body, ThreadSummaryBody::Sections { .. }));
    assert_eq!(again.reference, None, "nothing is marked in the message");
    let closed = run(&mut focus, CommandId::Back);
    assert_eq!(drawn(&closed), Some(None), "the card is gone");
}

#[test]
fn a_model_that_is_not_answering_is_said_where_it_was_asked() {
    let mut focus = on_row_two(config(MODEL));
    let landed = summarised(
        &mut focus,
        ThreadSummaryReply::NotAnswering {
            at: "127.0.0.1:11434".to_owned(),
        },
    );
    let view = drawn(&landed).flatten().expect("a notice");
    assert_eq!(
        view.body,
        ThreadSummaryBody::Notice("Your model at 127.0.0.1:11434 isn't answering".to_owned())
    );
    assert_eq!(view.footer, None);
}

#[test]
fn any_other_command_puts_the_card_away_and_runs() {
    let mut focus = on_row_two(config(MODEL));
    let _ = summarised(&mut focus, written());
    let moved = run(&mut focus, CommandId::NextMessage);
    assert_eq!(drawn(&moved), Some(None));
}

#[test]
fn an_answer_for_a_card_that_was_closed_is_ignored() {
    let mut focus = on_row_two(config(MODEL));
    let asking = run(&mut focus, CommandId::SummariseThread);
    let (ticket, request) = asks(&asking).into_iter().next().expect("asked");
    let Request::ThreadSummary { stamp, .. } = request else {
        panic!("{request:?}")
    };
    let _ = run(&mut focus, CommandId::Back);
    let late = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::ThreadSummary {
                stamp,
                answer: Ok(written()),
            },
        ),
        &List,
    );
    assert_eq!(drawn(&late), None);
}

fn asked_what_was_sent(focus: &mut FocusController, text: Option<&str>) -> Vec<Effect> {
    let asking = run(focus, CommandId::ShowModelInput);
    let (ticket, request) = asks(&asking)
        .into_iter()
        .find(|(_, request)| matches!(request, Request::ModelInput { .. }))
        .expect("the host is asked what the model was sent");
    let Request::ModelInput { stamp } = request else {
        unreachable!()
    };
    focus.handle_on(
        Input::Reply(
            ticket,
            Reply::ModelInput {
                stamp,
                text: text.map(str::to_owned),
            },
        ),
        &List,
    )
}

#[test]
fn what_was_sent_reads_as_the_exact_text_and_back_returns_to_the_summary() {
    let mut focus = on_row_two(config(MODEL));
    let _ = summarised(&mut focus, written());

    let shown_text = asked_what_was_sent(
        &mut focus,
        Some("You summarise one thread.\n\n[1] From: Ada"),
    );
    let view = drawn(&shown_text).flatten().expect("a card");
    assert_eq!(
        view.body,
        ThreadSummaryBody::Passage {
            title: "What was sent to the model".to_owned(),
            quote: "You summarise one thread.\n\n[1] From: Ada".to_owned(),
        }
    );

    let back = drawn(&run(&mut focus, CommandId::Back))
        .flatten()
        .expect("the summary again");
    assert!(
        matches!(back.body, ThreadSummaryBody::Sections { .. }),
        "{back:?}"
    );
}

#[test]
fn with_nothing_sent_yet_it_says_so_and_back_puts_the_card_away() {
    let mut focus = on_row_two(config(MODEL));
    let said = asked_what_was_sent(&mut focus, None);
    let view = drawn(&said).flatten().expect("a card");
    assert_eq!(
        view.body,
        ThreadSummaryBody::Notice("Nothing has been sent to the model yet.".to_owned())
    );
    assert_eq!(drawn(&run(&mut focus, CommandId::Back)), Some(None));
}

#[test]
fn with_no_model_what_was_sent_does_nothing() {
    let mut focus = on_row_two(FocusConfig::default());
    assert!(asks(&run(&mut focus, CommandId::ShowModelInput)).is_empty());
}

fn caught_up_written(covered: u32, total: u32) -> postio_client::protocol::CatchUpReply {
    postio_client::protocol::CatchUpReply::Written {
        synopsis: ThreadSynopsis {
            statements: vec![
                statement(ThreadKind::AskedOfYou, "Confirm the caterer.", 2, 101),
                statement(ThreadKind::Decided, "The launch moves to May.", 1, 100),
            ],
            newest: MessageId::new(102),
            used: covered,
            messages: total,
        },
        model: "a-small-model".to_owned(),
        sources: vec![ThreadSummarySource {
            message: MessageId::new(100),
            sender: "Grace".to_owned(),
            sent: None,
        }],
        threads: vec![(MessageId::new(100), ThreadId::new(500))],
        since: "2026-12-03T09:00:00Z".parse().expect("a time"),
        covered,
        total,
    }
}

fn brief_drawn(effects: &[Effect]) -> Option<Option<ThreadSummaryView>> {
    shown(effects)
        .into_iter()
        .rev()
        .find_map(|intent| match intent {
            Intent::CatchUp(view) => Some(view.map(|view| *view)),
            _ => None,
        })
}

fn answered(
    focus: &mut FocusController,
    asking: &[Effect],
    reply: postio_client::protocol::CatchUpReply,
) -> Vec<Effect> {
    let (ticket, request) = asks(asking)
        .into_iter()
        .find(|(_, request)| matches!(request, Request::CatchUp { .. }))
        .expect("the brief is asked for");
    let Request::CatchUp { stamp, .. } = request else {
        unreachable!()
    };
    focus.handle_on(
        Input::Reply(
            ticket,
            Reply::CaughtUp {
                stamp,
                answer: Ok(reply),
            },
        ),
        &List,
    )
}

fn sections_of(view: &ThreadSummaryView) -> Vec<(&'static str, Vec<String>)> {
    let ThreadSummaryBody::Sections { sections, .. } = &view.body else {
        panic!("sections: {:?}", view.body);
    };
    sections
        .iter()
        .map(|section| {
            (
                section.heading,
                section.lines.iter().map(|line| line.text.clone()).collect(),
            )
        })
        .collect()
}

#[test]
fn catch_me_up_is_absent_without_a_model() {
    let mut focus = on_row_two(config(""));
    let effects = run(&mut focus, CommandId::CatchMeUp);
    assert!(
        asks(&effects).is_empty() && brief_drawn(&effects).is_none(),
        "{effects:?}"
    );
}

#[test]
fn the_brief_sits_over_the_list_and_opens_no_message() {
    let mut focus = on_row_two(config(MODEL));
    let waiting = run(&mut focus, CommandId::CatchMeUp);
    let view = brief_drawn(&waiting).flatten().expect("the brief");
    assert!(
        matches!(view.body, ThreadSummaryBody::Waiting(_)),
        "{view:?}"
    );
    assert!(
        drawn(&waiting).is_none(),
        "no card over a message: {waiting:?}"
    );

    let effects = answered(&mut focus, &waiting, caught_up_written(25, 40));
    let view = brief_drawn(&effects).flatten().expect("the brief");
    let title = view.title.clone().expect("a heading");
    assert!(
        title.starts_with("Since ") && title.ends_with(": 1 decided, 1 asked of you"),
        "{title}"
    );
    assert!(
        view.footer
            .as_deref()
            .is_some_and(|footer| footer.contains("From 25 of 40 threads")),
        "{:?}",
        view.footer
    );
    assert_eq!(
        sections_of(&view),
        [
            ("Decided", vec!["The launch moves to May.".to_owned()]),
            ("Asked of you", vec!["Confirm the caterer.".to_owned()]),
        ]
    );
}

#[test]
fn the_list_stays_usable_and_a_line_opens_its_message_at_the_passage() {
    let mut focus = on_row_two(config(MODEL));
    let waiting = run(&mut focus, CommandId::CatchMeUp);
    let _ = answered(&mut focus, &waiting, caught_up_written(2, 2));

    let moved = run(&mut focus, CommandId::PrevMessage);
    assert_ne!(brief_drawn(&moved), Some(None), "moving does not close it");

    let first = run(&mut focus, CommandId::NextInConversation);
    let view = brief_drawn(&first).flatten().expect("the brief");
    assert!(matches!(
        view.body,
        ThreadSummaryBody::Sections {
            focused: Some(0),
            ..
        }
    ));

    let opened = run(&mut focus, CommandId::OpenMessage);
    let card = drawn(&opened).flatten().expect("the passage");
    assert!(
        matches!(card.body, ThreadSummaryBody::Passage { .. }),
        "{card:?}"
    );
    assert_eq!(card.message, MessageId::new(100));
    assert_eq!(
        card.reference.map(|(message, _)| message),
        Some(MessageId::new(100))
    );

    let closed = run(&mut focus, CommandId::Back);
    assert_eq!(drawn(&closed), Some(None), "one Escape leaves the message");
    let back = run(&mut focus, CommandId::Back);
    assert_eq!(
        brief_drawn(&back),
        Some(None),
        "and the next puts the brief away"
    );
}

#[test]
fn a_brief_over_every_thread_says_so_and_nothing_new_says_since_when() {
    let mut focus = on_row_two(config(MODEL));
    let waiting = run(&mut focus, CommandId::CatchMeUp);
    let effects = answered(&mut focus, &waiting, caught_up_written(12, 12));
    let footer = brief_drawn(&effects)
        .flatten()
        .and_then(|view| view.footer)
        .expect("a footer");
    assert!(footer.contains("All 12 threads"), "{footer}");

    let mut focus = on_row_two(config(MODEL));
    let waiting = run(&mut focus, CommandId::CatchMeUp);
    let effects = answered(
        &mut focus,
        &waiting,
        postio_client::protocol::CatchUpReply::Nothing {
            since: "2026-12-03T09:00:00Z".parse().expect("a time"),
            total: 0,
        },
    );
    let view = brief_drawn(&effects).flatten().expect("the notice");
    let ThreadSummaryBody::Notice(said) = view.body else {
        panic!("a notice: {:?}", view.body);
    };
    assert!(said.starts_with("Nothing new since"), "{said}");
}
