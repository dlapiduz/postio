use std::ops::Range;
use std::sync::Arc;

use postio_model::contact_form::SignatureDetails;
use serde_json::{Map, Value};

use crate::client::{AiError, Model, Question};
use crate::schema::{Field, Kind, Schema};

const MAX_TEXT_CHARS: usize = 6000;

const MAX_DETAILS: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposedDetails {
    pub details: SignatureDetails,
    /// Bytes of the text asked about, one per detail, where each sits verbatim.
    pub spans: Vec<Range<usize>>,
}

#[derive(Debug, Clone)]
pub struct ContactFromSignature {
    client: Arc<dyn Model>,
}

impl ContactFromSignature {
    pub fn new(client: Arc<dyn Model>) -> Self {
        Self { client }
    }

    /// `None` when the text carries no signature details. One detail that is not in `text` byte
    /// for byte discards the whole answer: a card is never filled from a guess.
    pub fn propose(&self, text: &str) -> Result<Option<ProposedDetails>, AiError> {
        let end = text
            .char_indices()
            .nth(MAX_TEXT_CHARS)
            .map_or(text.len(), |(at, _)| at);
        let text = &text[..end];
        let answer = self.client.ask(&Question {
            schema: &SCHEMA,
            instructions: ASKED,
            data: text,
            account: None,
            image: None,
        })?;
        read(&answer, text)
    }
}

const ROW: &[Field] = &[
    Field {
        name: "kind",
        kind: Kind::Choice(&["name", "title", "company", "phone", "website"]),
    },
    Field {
        name: "value",
        kind: Kind::Text { max: 200 },
    },
];

const SCHEMA: Schema = Schema {
    name: "contact_from_signature",
    fields: &[Field {
        name: "details",
        kind: Kind::Rows {
            max: MAX_DETAILS,
            fields: ROW,
        },
    }],
};

const ASKED: &str = "You help one person keep an address book. The email you are given was \
    sent to them. Find the sender's signature and list what it says about the sender: their \
    name, job title, company, phone numbers and websites.\n\
    - Each detail is one row: its kind and its value, copied exactly as it is written in the \
    email, character for character, with nothing added, left out or changed.\n\
    - List only what the signature says about the sender, never about anyone else. When \
    there is no signature, list nothing.";

fn read(answer: &Map<String, Value>, text: &str) -> Result<Option<ProposedDetails>, AiError> {
    let refused = |what: &str| AiError::Malformed(what.to_owned());
    let rows = answer
        .get("details")
        .and_then(Value::as_array)
        .ok_or_else(|| refused("no details"))?;
    let mut details = SignatureDetails::default();
    let mut spans = Vec::new();
    for row in rows {
        let (Some(kind), Some(value)) = (
            row.get("kind").and_then(Value::as_str),
            row.get("value").and_then(Value::as_str).map(str::trim),
        ) else {
            return Err(refused("a detail that is not a row"));
        };
        if value.chars().filter(|c| c.is_alphanumeric()).count() < 3 {
            return Err(refused("a detail with no substance"));
        }
        let at = text
            .find(value)
            .ok_or_else(|| refused("a detail that is not in the message"))?;
        spans.push(at..at + value.len());
        let value = value.to_owned();
        match kind {
            "name" => details.name = Some(value),
            "title" => details.title = Some(value),
            "company" => details.company = Some(value),
            "phone" => details.phones.push(value),
            "website" => details.websites.push(value),
            _ => return Err(refused("a detail of no kind")),
        }
    }
    Ok((!spans.is_empty()).then_some(ProposedDetails { details, spans }))
}

#[cfg(test)]
mod tests {
    use postio_config::ModelEndpoint;

    use super::*;
    use crate::Client;
    use crate::fake::{FakeRuntime, Reply};

    const MAIL: &str = "Thanks!\n\n--\nTove Lindqvist\nHead of Harbour Works, Example Port\n\
                        +46 70 123 45 67\nport.example.org\n";

    fn asked(content: &str) -> (Result<Option<ProposedDetails>, AiError>, FakeRuntime) {
        let runtime = FakeRuntime::always(Reply::content(content));
        let client = Client::new(
            ModelEndpoint::parse("http://127.0.0.1:11434/v1").expect("loopback"),
            "a-small-model",
        )
        .with_transport(Arc::new(runtime.clone()));
        (
            ContactFromSignature::new(Arc::new(client)).propose(MAIL),
            runtime,
        )
    }

    const SIGNED: &str = r#"{"details":[
        {"kind":"name","value":"Tove Lindqvist"},
        {"kind":"title","value":"Head of Harbour Works"},
        {"kind":"company","value":"Example Port"},
        {"kind":"phone","value":"+46 70 123 45 67"},
        {"kind":"website","value":"port.example.org"}]}"#;

    #[test]
    fn a_signature_becomes_details_each_with_its_own_bytes() {
        let (found, _) = asked(SIGNED);
        let found = found.expect("an answer").expect("details");

        assert_eq!(found.details.name.as_deref(), Some("Tove Lindqvist"));
        assert_eq!(
            found.details.title.as_deref(),
            Some("Head of Harbour Works")
        );
        assert_eq!(found.details.company.as_deref(), Some("Example Port"));
        assert_eq!(found.details.phones, ["+46 70 123 45 67"]);
        assert_eq!(found.details.websites, ["port.example.org"]);
        let quoted: Vec<&str> = found.spans.iter().map(|span| &MAIL[span.clone()]).collect();
        assert_eq!(
            quoted,
            [
                "Tove Lindqvist",
                "Head of Harbour Works",
                "Example Port",
                "+46 70 123 45 67",
                "port.example.org"
            ]
        );
    }

    #[test]
    fn one_detail_the_message_never_said_discards_the_whole_answer() {
        for invented in [
            r#"{"kind":"phone","value":"+46 70 999 99 99"}"#,
            r#"{"kind":"title","value":"head of harbour works"}"#,
            r#"{"kind":"company","value":"ok"}"#,
        ] {
            let (found, _) = asked(&format!(
                r#"{{"details":[{{"kind":"name","value":"Tove Lindqvist"}},{invented}]}}"#
            ));

            assert!(matches!(found, Err(AiError::Malformed(_))), "{invented}");
        }
    }

    #[test]
    fn no_signature_is_no_details() {
        assert_eq!(asked(r#"{"details":[]}"#).0, Ok(None));
    }

    #[test]
    fn an_answer_off_the_schema_is_not_believed() {
        for content in [
            r#"{"details":[{"kind":"fax","value":"+46 70 123 45 67"}]}"#,
            r#"{"details":"Tove"}"#,
        ] {
            assert!(asked(content).0.is_err(), "{content}");
        }
    }

    #[test]
    fn the_request_holds_the_message_and_nothing_else() {
        let (_, runtime) = asked(r#"{"details":[]}"#);
        let request = &runtime.requests()[0];

        assert!(request.data().contains("Head of Harbour Works"));
        assert!(request.body.get("tools").is_none());
    }
}
