use std::sync::Arc;

use postio_model::AccountId;
use serde_json::{Map, Value};

use crate::client::{AiError, Model, Question};
use crate::schema::{Field, Kind, Schema};

pub const MAX_CHARS: usize = 80;
const BODY_CHARS: usize = 4_000;

#[derive(Debug, Clone)]
pub struct SubjectWriter {
    client: Arc<dyn Model>,
}

impl SubjectWriter {
    pub fn new(client: Arc<dyn Model>) -> Self {
        Self { client }
    }

    /// One line, or `None` when the body gives nothing to name. A subject that is a reply or a
    /// forward, carries a link or an address, or runs over [`MAX_CHARS`] is an error.
    pub fn write(&self, account: AccountId, body: &str) -> Result<Option<String>, AiError> {
        if body.trim().is_empty() {
            return Ok(None);
        }
        let body: String = body.chars().take(BODY_CHARS).collect();
        let answer = self.client.ask(&Question {
            schema: &SCHEMA,
            instructions: ASKED,
            data: &body,
            account: Some(account),
        })?;
        read(&answer)
    }
}

const SCHEMA: Schema = Schema {
    name: "subject",
    fields: &[Field {
        name: "subject",
        kind: Kind::Text { max: 400 },
    }],
};

const ASKED: &str = "You name one person's own email before they send it. You are given the \
    body. Answer with a subject line as subject: a few plain words that say what the email \
    is about or asks, on one line, with no prefix such as Re: or Fwd:, no link and no address. \
    Answer with an empty subject when the body says nothing to name.";

fn read(answer: &Map<String, Value>) -> Result<Option<String>, AiError> {
    let subject = answer
        .get("subject")
        .and_then(Value::as_str)
        .ok_or_else(|| AiError::Malformed("no subject".to_owned()))?
        .trim();
    if subject.is_empty() {
        return Ok(None);
    }
    let lower = subject.to_lowercase();
    let prefixed = ["re:", "fwd:", "fw:"]
        .iter()
        .any(|prefix| lower.starts_with(prefix));
    if subject.contains('\n')
        || prefixed
        || lower.contains("://")
        || lower.contains("www.")
        || lower.contains('@')
        || subject.chars().count() > MAX_CHARS
    {
        return Err(AiError::Malformed("not a plain subject line".to_owned()));
    }
    Ok(Some(
        subject.split_whitespace().collect::<Vec<_>>().join(" "),
    ))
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

    const BODY: &str = "Hi Tove,\n\nThe Q3 budget is ready. Can you approve it by Friday?\n\nAda";

    fn asked(body: &str, reply: &str) -> (Result<Option<String>, AiError>, FakeRuntime) {
        let runtime = FakeRuntime::always(Reply::content(
            serde_json::json!({ "subject": reply }).to_string(),
        ));
        let client = Client::new(
            ModelEndpoint::parse("http://127.0.0.1:11434/v1").expect("loopback"),
            "a-small-model",
        )
        .with_transport(Arc::new(runtime.clone()));
        (
            SubjectWriter::new(Arc::new(client)).write(AccountId::new(1), body),
            runtime,
        )
    }

    #[test]
    fn a_subject_is_one_trimmed_line_and_the_body_goes_in() {
        let (found, runtime) = asked(BODY, "  Q3 budget:   approval by Friday \n");

        assert_eq!(
            found.expect("an answer"),
            Some("Q3 budget: approval by Friday".to_owned())
        );
        assert!(
            runtime.requests()[0]
                .data()
                .contains("approve it by Friday")
        );
    }

    #[test]
    fn an_empty_answer_is_no_subject_and_an_empty_body_asks_nothing() {
        assert_eq!(asked(BODY, " ").0.expect("an answer"), None);
        let (found, runtime) = asked(" \n", "x");
        assert_eq!(found.expect("an answer"), None);
        assert_eq!(runtime.connections(), 0);
    }

    #[test]
    fn a_reply_prefix_a_link_an_address_or_a_second_line_discards_the_subject() {
        for reply in [
            "Re: Q3 budget",
            "Fwd: Q3 budget",
            "FW: Q3 budget",
            "Q3 budget at www.example.com",
            "Q3 budget https://example.com",
            "Q3 budget tove@example.com",
            "Q3 budget\nand more",
        ] {
            assert!(asked(BODY, reply).0.is_err(), "{reply}");
        }
    }

    #[test]
    fn eighty_characters_are_a_subject_and_eighty_one_are_not() {
        let subject = |n: usize| "a".repeat(n);
        assert!(
            asked(BODY, &subject(MAX_CHARS))
                .0
                .expect("an answer")
                .is_some()
        );
        assert!(asked(BODY, &subject(MAX_CHARS + 1)).0.is_err());
        assert_eq!(MAX_CHARS, 80);
    }
}
