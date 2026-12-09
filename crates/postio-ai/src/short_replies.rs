use std::sync::Arc;

use postio_model::AccountId;
use serde_json::{Map, Value};

use crate::client::{AiError, Model, Question};
use crate::schema::{Field, Kind, Schema};

pub const MAX_CHARS: usize = 160;
const MESSAGE_CHARS: usize = 3_000;

#[derive(Debug, Clone, Copy)]
pub struct Message<'a> {
    pub account: AccountId,
    pub writer: &'a str,
    pub text: &'a str,
}

#[derive(Debug, Clone)]
pub struct ShortReplies {
    client: Arc<dyn Model>,
}

impl ShortReplies {
    pub fn new(client: Arc<dyn Model>) -> Self {
        Self { client }
    }

    /// Up to three one-line answers, or `None` when the message asks more than one simple thing.
    /// An answer with a link, an address or a second line is an error, never trimmed into shape.
    pub fn offer(&self, message: &Message<'_>) -> Result<Option<Vec<String>>, AiError> {
        if message.text.trim().is_empty() {
            return Ok(None);
        }
        let text: String = message.text.chars().take(MESSAGE_CHARS).collect();
        let data = format!("Written by: {}\n\nThe message:\n{text}", message.writer);
        let answer = self.client.ask(&Question {
            schema: &SCHEMA,
            instructions: ASKED,
            data: &data,
            account: Some(message.account),
            image: None,
        })?;
        read(&answer)
    }
}

const REPLY: Kind = Kind::Text { max: 400 };

const SCHEMA: Schema = Schema {
    name: "short_replies",
    fields: &[
        Field {
            name: "simple",
            kind: Kind::Choice(&["yes", "no"]),
        },
        Field {
            name: "one",
            kind: REPLY,
        },
        Field {
            name: "two",
            kind: REPLY,
        },
        Field {
            name: "three",
            kind: REPLY,
        },
    ],
};

const ASKED: &str = "You help one person answer an email in a few words. You are given the \
    message and their name. Say simple as yes only when the message asks one simple thing a \
    short answer settles, otherwise no. Then give up to three different short answers, each \
    one plain sentence on one line with no link and no address, as one, two and three, \
    leaving any you do not need empty.";

fn read(answer: &Map<String, Value>) -> Result<Option<Vec<String>>, AiError> {
    let said = |name: &str| {
        answer
            .get(name)
            .and_then(Value::as_str)
            .ok_or_else(|| AiError::Malformed(format!("no {name}")))
    };
    if said("simple")? != "yes" {
        return Ok(None);
    }
    let mut replies: Vec<String> = Vec::new();
    for name in ["one", "two", "three"] {
        let reply = said(name)?.trim();
        if reply.is_empty() {
            continue;
        }
        let lower = reply.to_lowercase();
        if reply.contains('\n')
            || lower.contains("://")
            || lower.contains("www.")
            || lower.contains('@')
            || reply.chars().count() > MAX_CHARS
        {
            return Err(AiError::Malformed("not a short plain answer".to_owned()));
        }
        let reply = reply.split_whitespace().collect::<Vec<_>>().join(" ");
        if !replies
            .iter()
            .any(|kept| kept.to_lowercase() == reply.to_lowercase())
        {
            replies.push(reply);
        }
    }
    Ok((!replies.is_empty()).then_some(replies))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use postio_config::ModelEndpoint;
    use postio_model::AccountId;

    use super::*;
    use crate::Client;
    use crate::client::AiError;
    use crate::fake::{FakeRuntime, Reply};

    const ASK: Message<'static> = Message {
        account: AccountId::new(1),
        writer: "Ada Norwood",
        text: "Tove: Are you coming on Thursday?",
    };

    fn asked(answer: serde_json::Value) -> (Result<Option<Vec<String>>, AiError>, FakeRuntime) {
        let runtime = FakeRuntime::always(Reply::content(answer.to_string()));
        let client = Client::new(
            ModelEndpoint::parse("http://127.0.0.1:11434/v1").expect("loopback"),
            "a-small-model",
        )
        .with_transport(Arc::new(runtime.clone()));
        (ShortReplies::new(Arc::new(client)).offer(&ASK), runtime)
    }

    fn simple(one: &str, two: &str, three: &str) -> serde_json::Value {
        serde_json::json!({ "simple": "yes", "one": one, "two": two, "three": three })
    }

    #[test]
    fn a_simple_ask_gets_up_to_three_one_line_answers() {
        let (found, runtime) = asked(simple(
            "Yes, I'll be there.",
            "  Sorry,  I can't. ",
            "Maybe.",
        ));

        assert_eq!(
            found.expect("an answer"),
            Some(vec![
                "Yes, I'll be there.".to_owned(),
                "Sorry, I can't.".to_owned(),
                "Maybe.".to_owned()
            ])
        );
        let data = runtime.requests()[0].data().to_owned();
        assert!(data.contains("Ada Norwood") && data.contains("coming on Thursday"));
    }

    #[test]
    fn a_message_that_is_not_one_simple_ask_gets_none_whatever_was_written() {
        let mut answer = simple("Yes.", "No.", "Maybe.");
        answer["simple"] = "no".into();
        assert_eq!(asked(answer).0.expect("an answer"), None);
    }

    #[test]
    fn blanks_and_repeats_collapse_and_nothing_left_is_none() {
        let (found, _) = asked(simple("Yes.", " yes. ", ""));
        assert_eq!(found.expect("an answer"), Some(vec!["Yes.".to_owned()]));
        assert_eq!(asked(simple("", " ", "")).0.expect("an answer"), None);
    }

    #[test]
    fn a_link_an_address_or_a_second_line_discards_the_offer() {
        for bad in [
            "See https://example.com",
            "Write to tove@example.com",
            "Look at www.example.com",
            "Yes.\nSee you.",
        ] {
            assert!(asked(simple("Yes.", bad, "")).0.is_err(), "{bad}");
        }
    }

    #[test]
    fn a_hundred_and_sixty_characters_are_short_and_one_more_is_not() {
        let line = |n: usize| "a".repeat(n);
        assert!(
            asked(simple(&line(MAX_CHARS), "", ""))
                .0
                .expect("an answer")
                .is_some()
        );
        assert!(asked(simple(&line(MAX_CHARS + 1), "", "")).0.is_err());
        assert_eq!(MAX_CHARS, 160);
    }

    #[test]
    fn nothing_is_asked_of_an_empty_message() {
        let runtime = FakeRuntime::always(Reply::content("{}"));
        let client = Client::new(
            ModelEndpoint::parse("http://127.0.0.1:11434/v1").expect("loopback"),
            "a-small-model",
        )
        .with_transport(Arc::new(runtime.clone()));
        let found = ShortReplies::new(Arc::new(client)).offer(&Message { text: "  ", ..ASK });
        assert_eq!(found.expect("an answer"), None);
        assert_eq!(runtime.connections(), 0);
    }
}
