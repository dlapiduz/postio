use std::ops::Range;
use std::sync::Arc;

use postio_classify::{OwnText, Unavailable};
use postio_model::AccountId;

use serde_json::Value;

use crate::client::{Model, Question};
use crate::needs_action::span_of;
use crate::schema::{Field, Kind, Schema};

const SCHEMA: Schema = Schema {
    name: "follow_up",
    fields: &[
        Field {
            name: "kind",
            kind: Kind::Choice(&["question", "none"]),
        },
        Field {
            name: "quote",
            kind: Kind::Text { max: 600 },
        },
    ],
};

const ASKED: &str = "You help one person keep track of the email they sent. The email you \
    are given was written by them to somebody else. Decide whether it asks the recipient a \
    direct question that the recipient is expected to answer.\n\
    - kind: \"question\" when the author asks the recipient a question that wants an answer; \
    \"none\" otherwise. Pleasantries, rhetorical questions, thanks, and questions the author \
    answers themselves are \"none\". When unsure, answer \"none\".\n\
    - quote: the one sentence that asks, copied exactly as it is written in the email, \
    character for character, with nothing added, left out or changed. Empty when kind is \
    \"none\".";

pub const WAIT: jiff::SignedDuration = jiff::SignedDuration::from_hours(72);

#[derive(Debug, Clone)]
pub struct FollowUps {
    client: Arc<dyn Model>,
}

impl FollowUps {
    pub fn new(client: Arc<dyn Model>) -> Self {
        Self { client }
    }

    /// The asking sentence's range in characters; a quote not in the text byte for byte is none.
    pub fn asked(
        &self,
        text: &OwnText<'_>,
        account: Option<AccountId>,
    ) -> Result<Option<Range<usize>>, Unavailable> {
        if text.as_str().trim().is_empty() {
            return Ok(None);
        }
        let answer = self
            .client
            .ask(&Question {
                schema: &SCHEMA,
                instructions: ASKED,
                data: text.as_str(),
                account,
                image: None,
            })
            .map_err(|_| Unavailable)?;
        if answer.get("kind").and_then(Value::as_str) != Some("question") {
            return Ok(None);
        }
        let quote = answer.get("quote").and_then(Value::as_str);
        let span = quote.and_then(|quote| span_of(quote, text));
        tracing::debug!(
            asked = span.is_some(),
            "the model answered the follow-up question"
        );
        Ok(span)
    }
}

pub fn is_due(sent: jiff::Timestamp, now: jiff::Timestamp) -> bool {
    now.duration_since(sent) >= WAIT
}

#[cfg(test)]
mod tests {
    use postio_config::ModelEndpoint;

    use super::*;
    use crate::Client;
    use crate::fake::{FakeRuntime, Reply};

    const VENUE: &str = "Could you confirm the venue by Friday so I can book the rooms?";

    fn text() -> String {
        format!("Hi Bram,\n\n{VENUE}\n\nThanks,\nAda")
    }

    fn follow_ups(runtime: &FakeRuntime) -> FollowUps {
        FollowUps::new(Arc::new(
            Client::new(
                ModelEndpoint::parse("http://127.0.0.1:11434/v1").expect("loopback"),
                "a-small-model",
            )
            .with_transport(Arc::new(runtime.clone())),
        ))
    }

    fn answered(content: &str) -> Result<Option<Range<usize>>, Unavailable> {
        let runtime = FakeRuntime::always(Reply::content(content));
        let text = text();
        follow_ups(&runtime).asked(&OwnText::new(&text), None)
    }

    #[test]
    fn the_model_s_quote_becomes_a_span_of_the_sent_text() {
        let start = "Hi Bram,\n\n".chars().count();
        assert_eq!(
            answered(&format!(r#"{{"kind":"question","quote":"{VENUE}"}}"#)),
            Ok(Some(start..start + VENUE.chars().count()))
        );
    }

    #[test]
    fn a_quote_that_is_not_verbatim_in_the_text_is_dropped() {
        for quote in [
            "Can you confirm the venue by Friday so I can book the rooms?",
            "could you confirm the venue by friday so i can book the rooms?",
            "Which venue?",
            "Hi",
        ] {
            assert_eq!(
                answered(&format!(r#"{{"kind":"question","quote":"{quote}"}}"#)),
                Ok(None),
                "{quote:?}"
            );
        }
    }

    #[test]
    fn nothing_asked_comes_back_with_nothing() {
        assert_eq!(answered(r#"{"kind":"none","quote":""}"#), Ok(None));
    }

    #[test]
    fn a_model_that_cannot_answer_is_unavailable() {
        for content in [
            r#"{"kind":"question"}"#,
            r#"{"kind":"overdue","quote":"x"}"#,
            "It asks a question.",
        ] {
            assert_eq!(answered(content), Err(Unavailable), "{content}");
        }
    }

    #[test]
    fn the_sent_text_stays_in_its_fence() {
        let runtime = FakeRuntime::always(Reply::content(r#"{"kind":"none","quote":""}"#));
        let text = text();
        follow_ups(&runtime)
            .asked(&OwnText::new(&text), None)
            .expect("an answer");

        let request = &runtime.requests()[0];
        assert_eq!(request.data(), format!("<<<DATA-0\n{text}\nDATA-0>>>"));
        let instructions = request.body["messages"][0]["content"].as_str().unwrap();
        assert!(!instructions.contains("venue"), "{instructions}");
    }

    #[test]
    fn a_question_comes_back_after_three_days_and_not_before() {
        let sent = jiff::Timestamp::from_second(1_790_000_000).unwrap();
        let after = |hours| sent + jiff::SignedDuration::from_hours(hours);
        assert!(!is_due(sent, after(71)));
        assert!(is_due(sent, after(72)));
        assert!(is_due(sent, after(200)));
        assert!(!is_due(after(1), sent), "a clock that went back");
    }
}
