use std::ops::Range;
use std::sync::Arc;

use postio_classify::{OwnText, Unavailable};
use postio_model::AccountId;

use serde_json::Value;

use crate::client::{Model, Question};
use crate::needs_action::span_of;
use crate::schema::{Field, Kind, Schema};

const SCHEMA: Schema = Schema {
    name: "scam_warning",
    fields: &[
        Field {
            name: "kind",
            kind: Kind::Choice(&["scam", "none"]),
        },
        Field {
            name: "quote",
            kind: Kind::Text { max: 600 },
        },
    ],
};

const ASKED: &str = "You help one person spot scams in email from people they have never \
    written to. Decide whether the email, as written, tries to get a password, a payment, \
    card or bank details, or a rushed decision out of its reader by pressure or deceit.\n\
    - kind: \"scam\" when it does; \"none\" otherwise. Ordinary bills, receipts, reminders, \
    password-reset messages the reader asked for, newsletters and sales are \"none\", and so \
    is a message that only warns the reader about scams. When unsure, answer \"none\". Never \
    judge a message safe; \"none\" only means no warning.\n\
    - quote: the one sentence that asks for the password, the payment or the haste, copied \
    exactly as it is written in the email, character for character, with nothing added, left \
    out or changed. Empty when kind is \"none\".";

#[derive(Debug, Clone)]
pub struct ScamWarnings {
    client: Arc<dyn Model>,
}

impl ScamWarnings {
    pub fn new(client: Arc<dyn Model>) -> Self {
        Self { client }
    }

    /// The sentence of `text` that asks for a password, a payment or haste, in characters, when
    /// the message reads as a scam; the caller asks only about a sender the person never wrote
    /// to. `None` is no warning, never a verdict that the message is safe.
    pub fn warns(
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
        if answer.get("kind").and_then(Value::as_str) != Some("scam") {
            return Ok(None);
        }
        let quote = answer.get("quote").and_then(Value::as_str);
        let span = quote.and_then(|quote| span_of(quote, text));
        tracing::debug!(
            warned = span.is_some(),
            "the model answered the scam question"
        );
        Ok(span)
    }
}

#[cfg(test)]
mod tests {
    use postio_config::ModelEndpoint;

    use super::*;
    use crate::Client;
    use crate::fake::{FakeRuntime, Reply};

    const ASKS: &str = "Confirm your password at the link below to keep your account.";

    fn text() -> String {
        format!("Dear user,\n\nYour mailbox will be closed within 24 hours. {ASKS}\n\nMail Support")
    }

    fn scam_warnings(runtime: &FakeRuntime) -> ScamWarnings {
        ScamWarnings::new(Arc::new(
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
        scam_warnings(&runtime).warns(&OwnText::new(&text), None)
    }

    #[test]
    fn the_model_s_quote_becomes_a_span_of_the_message() {
        let start = "Dear user,\n\nYour mailbox will be closed within 24 hours. "
            .chars()
            .count();
        assert_eq!(
            answered(&format!(r#"{{"kind":"scam","quote":"{ASKS}"}}"#)),
            Ok(Some(start..start + ASKS.chars().count()))
        );
    }

    #[test]
    fn a_quote_that_is_not_verbatim_in_the_text_is_dropped() {
        for quote in [
            "Confirm your password at the link to keep your account.",
            "confirm your password at the link below to keep your account.",
            "Send money.",
        ] {
            assert_eq!(
                answered(&format!(r#"{{"kind":"scam","quote":"{quote}"}}"#)),
                Ok(None),
                "{quote:?}"
            );
        }
    }

    #[test]
    fn nothing_alarming_is_no_warning() {
        assert_eq!(answered(r#"{"kind":"none","quote":""}"#), Ok(None));
    }

    #[test]
    fn the_model_cannot_call_a_message_safe() {
        assert!(
            !SCHEMA.fields.iter().any(
                |field| matches!(field.kind, Kind::Choice(choices) if choices.contains(&"safe"))
            ),
        );
        assert_eq!(
            answered(&format!(r#"{{"kind":"safe","quote":"{ASKS}"}}"#)),
            Err(Unavailable)
        );
    }

    #[test]
    fn a_model_that_cannot_answer_is_unavailable() {
        for content in [r#"{"kind":"scam"}"#, "It looks like a scam."] {
            assert_eq!(answered(content), Err(Unavailable), "{content}");
        }
    }

    #[test]
    fn the_message_stays_in_its_fence() {
        let runtime = FakeRuntime::always(Reply::content(r#"{"kind":"none","quote":""}"#));
        let text = text();
        scam_warnings(&runtime)
            .warns(&OwnText::new(&text), None)
            .expect("an answer");

        let request = &runtime.requests()[0];
        assert_eq!(request.data(), format!("<<<DATA-0\n{text}\nDATA-0>>>"));
        let instructions = request.body["messages"][0]["content"].as_str().unwrap();
        assert!(!instructions.contains("mailbox"), "{instructions}");
    }
}
