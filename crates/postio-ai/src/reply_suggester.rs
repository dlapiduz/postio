use std::sync::Arc;

use postio_model::AccountId;
use serde_json::{Map, Value};

use crate::client::{AiError, Model, Question};
use crate::schema::{Field, Kind, Schema};

pub const MAX_PARAGRAPHS: usize = 6;
const THREAD_CHARS: usize = 6_000;

#[derive(Debug, Clone, Copy)]
pub struct Thread<'a> {
    pub account: AccountId,
    pub writer: &'a str,
    pub messages: &'a str,
    pub draft: &'a str,
}

#[derive(Debug, Clone)]
pub struct ReplySuggester {
    client: Arc<dyn Model>,
}

impl ReplySuggester {
    pub fn new(client: Arc<dyn Model>) -> Self {
        Self { client }
    }

    /// The paragraphs of a reply, or `None` when the model offers none. A reply that carries
    /// anything but plain words is an error, never trimmed into shape.
    pub fn suggest(&self, thread: &Thread<'_>) -> Result<Option<Vec<String>>, AiError> {
        let messages: String = thread.messages.chars().take(THREAD_CHARS).collect();
        let data = format!(
            "Written by: {}\n\nThe thread:\n{messages}\n\nThe draft so far:\n{}",
            thread.writer, thread.draft
        );
        let answer = self.client.ask(&Question {
            schema: &SCHEMA,
            instructions: ASKED,
            data: &data,
            account: Some(thread.account),
            image: None,
        })?;
        read(&answer)
    }
}

const SCHEMA: Schema = Schema {
    name: "reply_suggestion",
    fields: &[Field {
        name: "reply",
        kind: Kind::Text { max: 1_500 },
    }],
};

const ASKED: &str = "You help one person write a reply to an email thread. You are given the \
    thread, the draft they have so far and their name. Write the reply they would send, in \
    their voice, continuing the draft if there is one. Plain sentences only, in paragraphs \
    separated by a blank line: no links, no addresses, no quoted text, no list or heading \
    marks, no greeting or signature unless the draft has them. Answer with the reply as \
    reply, or an empty reply when the thread asks nothing of them.";

fn read(answer: &Map<String, Value>) -> Result<Option<Vec<String>>, AiError> {
    let reply = answer
        .get("reply")
        .and_then(Value::as_str)
        .ok_or_else(|| AiError::Malformed("no reply".to_owned()))?;
    let paragraphs: Vec<String> = reply
        .split("\n\n")
        .map(|paragraph| paragraph.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|paragraph| !paragraph.is_empty())
        .collect();
    if paragraphs.is_empty() {
        return Ok(None);
    }
    if paragraphs.len() > MAX_PARAGRAPHS {
        return Err(AiError::Malformed("too many paragraphs".to_owned()));
    }
    let said = reply.to_lowercase();
    let beyond_words = said.contains("://")
        || said.contains("www.")
        || said.contains('@')
        || reply.lines().any(|line| {
            let line = line.trim_start();
            line.starts_with('>') || line.starts_with('#') || line.starts_with("![")
        });
    if beyond_words {
        return Err(AiError::Malformed(
            "a reply with more than plain words".to_owned(),
        ));
    }
    Ok(Some(paragraphs))
}

#[cfg(test)]
mod tests {
    use postio_config::ModelEndpoint;

    use super::*;
    use crate::Client;
    use crate::fake::{FakeRuntime, Reply};

    const THREAD: Thread<'static> = Thread {
        account: AccountId::new(1),
        writer: "Ada Norwood",
        messages: "Tove: Can you approve the budget by Friday?",
        draft: "Hi Tove,",
    };

    fn asked(reply: &str) -> (Result<Option<Vec<String>>, AiError>, FakeRuntime) {
        let runtime = FakeRuntime::always(Reply::content(
            serde_json::json!({ "reply": reply }).to_string(),
        ));
        let client = Client::new(
            ModelEndpoint::parse("http://127.0.0.1:11434/v1").expect("loopback"),
            "a-small-model",
        )
        .with_transport(Arc::new(runtime.clone()));
        (
            ReplySuggester::new(Arc::new(client)).suggest(&THREAD),
            runtime,
        )
    }

    #[test]
    fn a_reply_is_its_paragraphs_in_plain_words() {
        let (found, runtime) = asked("Yes, I will approve it.\n\n  Expect it   on Friday.\n");

        assert_eq!(
            found.expect("an answer"),
            Some(vec![
                "Yes, I will approve it.".to_owned(),
                "Expect it on Friday.".to_owned()
            ])
        );
        let data = runtime.requests()[0].data().to_owned();
        assert!(data.contains("Ada Norwood") && data.contains("approve the budget"));
        assert!(
            data.contains("Hi Tove,"),
            "the draft so far goes in: {data}"
        );
    }

    #[test]
    fn an_empty_reply_is_no_suggestion() {
        assert_eq!(asked("  \n\n ").0.expect("an answer"), None);
    }

    #[test]
    fn a_link_an_address_a_quote_or_a_heading_discards_the_reply() {
        for reply in [
            "See https://example.com/budget for it.",
            "Write to tove@example.com instead.",
            "> Can you approve it?\n\nYes.",
            "# Budget\n\nYes.",
            "Look at www.example.com.",
        ] {
            assert!(asked(reply).0.is_err(), "{reply}");
        }
    }

    #[test]
    fn six_paragraphs_are_a_reply_and_a_seventh_is_not() {
        let reply = |n: usize| {
            (0..n)
                .map(|n| format!("Line {n}."))
                .collect::<Vec<_>>()
                .join("\n\n")
        };

        assert_eq!(
            asked(&reply(MAX_PARAGRAPHS))
                .0
                .expect("an answer")
                .map(|r| r.len()),
            Some(6)
        );
        assert!(asked(&reply(MAX_PARAGRAPHS + 1)).0.is_err());
    }

    #[test]
    fn a_wall_of_paragraphs_is_not_a_reply() {
        let reply = (0..7)
            .map(|n| format!("Line {n}."))
            .collect::<Vec<_>>()
            .join("\n\n");

        assert!(asked(&reply).0.is_err());
    }
}
