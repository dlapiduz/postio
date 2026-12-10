use std::sync::Arc;

use postio_model::AccountId;
use postio_model::summary::{AttachmentStatement, AttachmentSummary};
use serde_json::{Map, Value};

use crate::client::{AiError, Model, Question};
use crate::schema::{Field, Kind, Schema};
use crate::summary::{one_line, plain, resolve};

/// The most passages one summary is written from.
pub const MAX_PASSAGES: usize = 60;

/// Characters of each passage the model is shown.
pub const PASSAGE_CHARS: usize = 2_000;

#[derive(Debug, Clone, Copy)]
pub struct Passage<'a> {
    pub place: &'a str,
    pub text: &'a str,
}

#[derive(Debug, Clone)]
pub struct AttachmentSummariser {
    client: Arc<dyn Model>,
}

impl AttachmentSummariser {
    pub fn new(client: Arc<dyn Model>) -> Self {
        Self { client }
    }

    /// An error when the model could not answer; the attachment then opens as it is.
    pub fn summarise(
        &self,
        passages: &[Passage<'_>],
        account: Option<AccountId>,
    ) -> Result<AttachmentSummary, AiError> {
        let passages = &passages[..passages.len().min(MAX_PASSAGES)];
        let data = passages
            .iter()
            .enumerate()
            .map(|(at, passage)| {
                let text: String = passage.text.chars().take(PASSAGE_CHARS).collect();
                format!("[{}] {}\n{text}", at + 1, one_line(passage.place))
            })
            .collect::<Vec<_>>()
            .join("\n\n");
        let answer = self.client.ask(&Question {
            schema: &SCHEMA,
            instructions: ASKED,
            data: &data,
            account,
            image: None,
        })?;
        let statements = statements(&answer, passages);
        tracing::debug!(
            passages = passages.len(),
            kept = statements.len(),
            "the model summarised an attachment"
        );
        Ok(AttachmentSummary { statements })
    }
}

const SCHEMA: Schema = Schema {
    name: "attachment_summary",
    fields: &[Field {
        name: "statements",
        kind: Kind::Rows {
            max: 12,
            fields: &[
                Field {
                    name: "text",
                    kind: Kind::Text { max: 400 },
                },
                Field {
                    name: "passage",
                    kind: Kind::Integer {
                        min: 1,
                        max: MAX_PASSAGES as i64,
                    },
                },
                Field {
                    name: "excerpt",
                    kind: Kind::Text { max: 300 },
                },
            ],
        },
    }],
};

const ASKED: &str = "You say what is in one document for one person. The document's \
    passages are numbered [1], [2] and so on, each named by its page or place. Write short, \
    factual statements of what it says, and nothing it does not say.\n\
    - text: one plain sentence, with no links, markup or formatting.\n\
    - passage: the number of the passage the statement comes from.\n\
    - excerpt: a short piece of that passage that supports the statement, copied exactly as \
    it is written, character for character.\n\
    Put the statements in the order of the document.";

fn statements(answer: &Map<String, Value>, passages: &[Passage<'_>]) -> Vec<AttachmentStatement> {
    let Some(rows) = answer.get("statements").and_then(Value::as_array) else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| {
            let number = u32::try_from(row.get("passage")?.as_i64()?).ok()?;
            let passage = passages.get(usize::try_from(number).ok()?.checked_sub(1)?)?;
            let excerpt = resolve(row.get("excerpt")?.as_str()?, passage.text)?;
            let text = plain(row.get("text")?.as_str()?);
            if text.is_empty() {
                return None;
            }
            Some(AttachmentStatement {
                text,
                place: passage.place.to_owned(),
                passage: number,
                excerpt,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use postio_config::ModelEndpoint;

    use super::*;
    use crate::Client;
    use crate::fake::{FakeRuntime, Reply};

    const COVER: &str = "Lease agreement between Ada Norwood and Harbor Court Ltd.";
    const TERMS: &str = "The term is twelve months from 1 March. Rent is due on the first.";

    fn passages() -> Vec<Passage<'static>> {
        vec![
            Passage {
                place: "Page 1",
                text: COVER,
            },
            Passage {
                place: "Page 3",
                text: TERMS,
            },
        ]
    }

    fn row(text: &str, passage: u32, excerpt: &str) -> Value {
        serde_json::json!({ "text": text, "passage": passage, "excerpt": excerpt })
    }

    fn summarised(rows: Vec<Value>) -> Result<AttachmentSummary, AiError> {
        let runtime = FakeRuntime::always(Reply::content(
            serde_json::json!({ "statements": rows }).to_string(),
        ));
        let client = Client::new(
            ModelEndpoint::parse("http://127.0.0.1:11434/v1").expect("loopback"),
            "a-small-model",
        )
        .with_transport(Arc::new(runtime));
        AttachmentSummariser::new(Arc::new(client)).summarise(&passages(), None)
    }

    #[test]
    fn every_statement_points_to_its_passage_and_quotes_it() {
        let summary = summarised(vec![
            row("It is a lease.", 1, "Lease agreement between Ada Norwood"),
            row("It runs for a year.", 2, "twelve months from 1 March"),
        ])
        .expect("a summary");

        assert_eq!(summary.statements.len(), 2);
        assert_eq!(summary.statements[1].passage, 2);
        assert_eq!(summary.statements[0].place, "Page 1");
        assert_eq!(summary.statements[1].place, "Page 3");
        for statement in &summary.statements {
            let text = [COVER, TERMS][statement.passage as usize - 1];
            assert!(text.contains(&statement.excerpt), "{statement:?}");
        }
    }

    #[test]
    fn a_statement_that_does_not_resolve_is_not_kept() {
        let summary = summarised(vec![
            row("Kept.", 2, "Rent is due on the first"),
            row("Paraphrased.", 2, "Rent falls due on the first"),
            row("Wrong passage.", 1, "Rent is due on the first"),
            row("No such passage.", 3, "Lease agreement"),
            row("Too little.", 1, "of"),
        ])
        .expect("a summary");
        let kept: Vec<&str> = summary.statements.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(kept, ["Kept."]);
    }

    #[test]
    fn what_the_model_wrote_is_kept_as_plain_characters() {
        let summary = summarised(vec![row(
            "Pay at <a href=\"https://phish.example/\">this link</a>\n\u{7}now.",
            2,
            "Rent is due on the first",
        )])
        .expect("a summary");
        assert_eq!(
            summary.statements[0].text,
            "Pay at <a href=\"https://phish.example/\">this link</a> now."
        );
    }

    #[test]
    fn the_passages_are_fenced_as_data_numbered_and_named_by_their_place() {
        let runtime = FakeRuntime::always(Reply::content(r#"{"statements":[]}"#));
        let client = Client::new(
            ModelEndpoint::parse("http://127.0.0.1:11434/v1").expect("loopback"),
            "a-small-model",
        )
        .with_transport(Arc::new(runtime.clone()));
        let summary = AttachmentSummariser::new(Arc::new(client))
            .summarise(&passages(), None)
            .expect("an answer");
        assert!(summary.is_empty());

        let requests = runtime.requests();
        let data = requests[0].data();
        assert!(data.starts_with("<<<DATA-0\n"), "{data}");
        assert!(data.contains("[1] Page 1\n"), "{data}");
        assert!(data.contains("[2] Page 3\n"), "{data}");
        assert!(data.contains(COVER) && data.contains(TERMS));
    }

    #[test]
    fn a_model_that_is_not_running_writes_no_summary() {
        let client = Client::new(
            ModelEndpoint::parse("http://127.0.0.1:11434/v1").expect("loopback"),
            "a-small-model",
        )
        .with_transport(Arc::new(FakeRuntime::refusing()));
        assert_eq!(
            AttachmentSummariser::new(Arc::new(client)).summarise(&passages(), None),
            Err(AiError::Down)
        );
    }
}
