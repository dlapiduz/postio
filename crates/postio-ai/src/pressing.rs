use postio_classify::OwnText;
use postio_model::AccountId;
use serde_json::{Map, Value};
use std::ops::Range;
use std::sync::Arc;

use crate::client::{AiError, Model, Question};
use crate::needs_action::span_of;
use crate::schema::{Field, Kind, Schema};

const SCHEMA: Schema = Schema {
    name: "pressing",
    fields: &[
        Field {
            name: "why",
            kind: Kind::Text { max: 120 },
        },
        Field {
            name: "quote",
            kind: Kind::Text { max: 600 },
        },
    ],
};

const ASKED: &str = "You help one person decide what in their email needs them. The email \
    you are given was sent to them and asks something of them.\n\
    - why: one short line, in your own words, saying what is asked of them and by when, \
    such as \"Asks for the slides before Thursday\". Never more than one sentence.\n\
    - quote: the one sentence of the email that asks, copied exactly as it is written, \
    character for character, with nothing added, left out or changed.";

/// What the model is given about one message: its own text, the sender's name and the subject,
/// and nothing else of the person's mail (spec 018 D6).
#[derive(Debug, Clone, Copy)]
pub struct Pressed<'a> {
    pub text: &'a str,
    pub sender: Option<&'a str>,
    pub subject: Option<&'a str>,
    pub account: Option<AccountId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Why {
    pub why: String,
    /// Characters of the message's own text.
    pub quote: Range<usize>,
}

#[derive(Debug, Clone)]
pub struct Pressing {
    client: Arc<dyn Model>,
}

impl Pressing {
    pub fn new(client: Arc<dyn Model>) -> Self {
        Self { client }
    }

    /// `Ok(None)` when the model's quote is not in the text byte for byte: no quote, no "why".
    pub fn why(&self, message: &Pressed<'_>) -> Result<Option<Why>, AiError> {
        if message.text.trim().is_empty() {
            return Ok(None);
        }
        let instructions = format!(
            "{ASKED}\n\nIt was sent by {}. Its subject is: {}.",
            message.sender.unwrap_or("(unknown)"),
            message.subject.unwrap_or("(none)")
        );
        let answer = self.client.ask(&Question {
            schema: &SCHEMA,
            instructions: &instructions,
            data: message.text,
            account: message.account,
        })?;
        Ok(read(&answer, message.text))
    }
}

fn read(answer: &Map<String, Value>, text: &str) -> Option<Why> {
    let why = answer.get("why")?.as_str()?.trim();
    if why.is_empty() || why.contains('\n') {
        return None;
    }
    let quote = span_of(answer.get("quote")?.as_str()?, &OwnText::new(text))?;
    Some(Why {
        why: why.to_owned(),
        quote,
    })
}

#[cfg(test)]
mod tests {
    use postio_config::ModelEndpoint;

    use super::*;
    use crate::Client;
    use crate::fake::{FakeRuntime, Reply};

    const ASK: &str = "Could you send me the slides before Thursday?";

    fn text() -> String {
        format!("Hi Ada,\n\n{ASK}\n\nQuinn")
    }

    fn answered(runtime: &FakeRuntime) -> Result<Option<Why>, AiError> {
        let text = text();
        Pressing::new(Arc::new(
            Client::new(
                ModelEndpoint::parse("http://127.0.0.1:11434/v1").expect("loopback"),
                "a-small-model",
            )
            .with_transport(Arc::new(runtime.clone())),
        ))
        .why(&Pressed {
            text: &text,
            sender: Some("Quinn"),
            subject: Some("Slides"),
            account: None,
        })
    }

    fn says(why: &str, quote: &str) -> FakeRuntime {
        FakeRuntime::always(Reply::content(format!(
            r#"{{"why":"{why}","quote":"{quote}"}}"#
        )))
    }

    #[test]
    fn a_why_comes_with_the_span_of_the_sentence_it_quotes() {
        let got = answered(&says("Asks for the slides before Thursday", ASK))
            .expect("an answer")
            .expect("a why");
        let start = "Hi Ada,\n\n".chars().count();
        assert_eq!(got.why, "Asks for the slides before Thursday");
        assert_eq!(got.quote, start..start + ASK.chars().count());
    }

    #[test]
    fn a_quote_that_is_not_in_the_message_drops_the_why() {
        for quote in [
            "Could you send the slides before Thursday?",
            "could you send me the slides before thursday?",
            "Send the slides.",
        ] {
            let got = answered(&says("Asks for the slides", quote));
            assert_eq!(got.expect("an answer"), None, "{quote:?}");
        }
    }

    #[test]
    fn an_empty_why_is_no_why() {
        assert_eq!(answered(&says("", ASK)).expect("an answer"), None);
    }

    #[test]
    fn the_model_is_sent_the_message_text_fenced_as_data() {
        let runtime = says("Asks for the slides", ASK);
        answered(&runtime).expect("an answer");
        let sent = runtime.requests();
        assert_eq!(sent.len(), 1);
        assert!(sent[0].data().contains(&text()));
    }
}
