use std::sync::Arc;

use postio_model::AccountId;
use serde_json::{Map, Value};

use crate::client::{AiError, Model, Question};
use crate::schema::{Field, Kind, Schema};

const TEXT_CHARS: usize = 4_000;

#[derive(Debug, Clone, Copy)]
pub struct Draft<'a> {
    pub account: AccountId,
    pub asker: &'a str,
    pub asked: &'a str,
    pub text: &'a str,
    pub attached: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finding {
    MissingAttachment,
    Unanswered { asked: u8, answered: u8 },
}

impl Finding {
    /// Postio's words, from counts: nothing the model wrote reaches the line.
    pub fn says(&self, asker: &str) -> String {
        match *self {
            Finding::MissingAttachment => {
                "You mention an attachment, but none is attached".to_owned()
            }
            Finding::Unanswered { asked, answered } => {
                let asked = if asked == 1 {
                    "a question".to_owned()
                } else {
                    format!("{asked} questions")
                };
                let answered = if answered == 0 {
                    "none".to_owned()
                } else {
                    answered.to_string()
                };
                format!("{asker} asked {asked}, and this answers {answered}")
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct SendChecks {
    client: Arc<dyn Model>,
}

impl SendChecks {
    pub fn new(client: Arc<dyn Model>) -> Self {
        Self { client }
    }

    pub fn check(&self, draft: &Draft<'_>) -> Result<Vec<Finding>, AiError> {
        if draft.text.trim().is_empty() {
            return Ok(Vec::new());
        }
        let asked: String = draft.asked.chars().take(TEXT_CHARS).collect();
        let text: String = draft.text.chars().take(TEXT_CHARS).collect();
        let data = format!(
            "{} wrote to the person:\n{asked}\n\nThe person's draft reply:\n{text}",
            draft.asker
        );
        let answer = self.client.ask(&Question {
            schema: &SCHEMA,
            instructions: ASKED,
            data: &data,
            account: Some(draft.account),
        })?;
        read(&answer, draft.attached)
    }
}

const SCHEMA: Schema = Schema {
    name: "send_checks",
    fields: &[
        Field {
            name: "mentions_attachment",
            kind: Kind::Choice(&["yes", "no"]),
        },
        Field {
            name: "questions_asked",
            kind: Kind::Integer { min: 0, max: 20 },
        },
        Field {
            name: "questions_answered",
            kind: Kind::Integer { min: 0, max: 20 },
        },
    ],
};

const ASKED: &str = "You check one person's email draft before they send it. You are given \
    what the other person wrote and the draft reply. Say mentions_attachment as yes only when \
    the draft says a file is attached or enclosed. Count the questions the other person asked \
    as questions_asked and how many of them the draft answers as questions_answered.";

fn read(answer: &Map<String, Value>, attached: usize) -> Result<Vec<Finding>, AiError> {
    let number = |name: &str| {
        answer
            .get(name)
            .and_then(Value::as_u64)
            .and_then(|n| u8::try_from(n).ok())
            .ok_or_else(|| AiError::Malformed(format!("no {name}")))
    };
    let mentions = answer
        .get("mentions_attachment")
        .and_then(Value::as_str)
        .ok_or_else(|| AiError::Malformed("no mentions_attachment".to_owned()))?;
    let (asked, answered) = (number("questions_asked")?, number("questions_answered")?);
    let mut found = Vec::new();
    if mentions == "yes" && attached == 0 {
        found.push(Finding::MissingAttachment);
    }
    if asked > answered {
        found.push(Finding::Unanswered { asked, answered });
    }
    Ok(found)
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

    fn draft(attached: usize) -> Draft<'static> {
        Draft {
            account: AccountId::new(1),
            asker: "Tove",
            asked: "Can you approve the budget? And when can you send the slides?",
            text: "Yes, I approve it. The file is attached.",
            attached,
        }
    }

    fn checked(
        draft: &Draft<'_>,
        mentions: &str,
        asked: i64,
        answered: i64,
    ) -> (Result<Vec<Finding>, AiError>, FakeRuntime) {
        let runtime = FakeRuntime::always(Reply::content(
            serde_json::json!({
                "mentions_attachment": mentions,
                "questions_asked": asked,
                "questions_answered": answered,
            })
            .to_string(),
        ));
        let client = Client::new(
            ModelEndpoint::parse("http://127.0.0.1:11434/v1").expect("loopback"),
            "a-small-model",
        )
        .with_transport(Arc::new(runtime.clone()));
        (SendChecks::new(Arc::new(client)).check(draft), runtime)
    }

    #[test]
    fn a_mentioned_attachment_with_none_attached_is_a_line_in_postios_words() {
        let (found, runtime) = checked(&draft(0), "yes", 0, 0);

        assert_eq!(found.expect("an answer"), vec![Finding::MissingAttachment]);
        assert_eq!(
            Finding::MissingAttachment.says("Tove"),
            "You mention an attachment, but none is attached"
        );
        let data = runtime.requests()[0].data().to_owned();
        assert!(data.contains("The file is attached.") && data.contains("approve the budget"));
    }

    #[test]
    fn an_attachment_that_is_attached_is_not_missing() {
        assert_eq!(checked(&draft(1), "yes", 0, 0).0.expect("an answer"), []);
    }

    #[test]
    fn fewer_answers_than_questions_names_the_asker_and_both_counts() {
        let (found, _) = checked(&draft(0), "no", 2, 1);
        let found = found.expect("an answer");

        assert_eq!(
            found,
            vec![Finding::Unanswered {
                asked: 2,
                answered: 1
            }]
        );
        assert_eq!(
            found[0].says("Tove"),
            "Tove asked 2 questions, and this answers 1"
        );
        assert_eq!(
            Finding::Unanswered {
                asked: 2,
                answered: 0
            }
            .says("Tove"),
            "Tove asked 2 questions, and this answers none"
        );
        assert_eq!(
            Finding::Unanswered {
                asked: 1,
                answered: 0
            }
            .says("Tove"),
            "Tove asked a question, and this answers none"
        );
    }

    #[test]
    fn all_answered_or_more_answers_than_questions_says_nothing() {
        assert_eq!(checked(&draft(0), "no", 2, 2).0.expect("an answer"), []);
        assert_eq!(checked(&draft(0), "no", 1, 3).0.expect("an answer"), []);
    }

    #[test]
    fn both_findings_come_attachment_first() {
        assert_eq!(
            checked(&draft(0), "yes", 3, 1).0.expect("an answer"),
            vec![
                Finding::MissingAttachment,
                Finding::Unanswered {
                    asked: 3,
                    answered: 1
                }
            ]
        );
    }

    #[test]
    fn an_empty_draft_asks_nothing_and_says_nothing() {
        let mut empty = draft(0);
        empty.text = "  ";
        let (found, runtime) = checked(&empty, "yes", 5, 0);
        assert_eq!(found.expect("an answer"), []);
        assert_eq!(runtime.connections(), 0);
    }
}
