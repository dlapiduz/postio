use std::sync::Arc;

use postio_classify::OwnText;
use postio_model::AccountId;
use serde_json::{Map, Value};

use crate::client::{AiError, Model, Question};
use crate::needs_action::span_of;
use crate::schema::{Field, Kind, Schema};

const SUBJECT: Schema = Schema {
    name: "subject",
    fields: &[Field {
        name: "subject",
        kind: Kind::Text { max: 120 },
    }],
};

const CHECK: Schema = Schema {
    name: "compose_check",
    fields: &[
        Field {
            name: "attachment",
            kind: Kind::Text { max: 600 },
        },
        Field {
            name: "unanswered",
            kind: Kind::Text { max: 600 },
        },
    ],
};

const SUBJECT_ASKED: &str = "You help one person write an email. Read the email below, which \
    is theirs, and write its subject line: at most eight words, plain, saying what the email \
    is about, with no quotation marks and no \"Re:\" or \"Fwd:\".";

const CHECK_ASKED: &str = "You check one person's unsent email before they send it.\n\
    - attachment: if the email says a file is attached or enclosed, the one sentence that says \
    so, copied exactly as written, character for character. Empty when it does not.\n\
    - unanswered: when the message they are answering asks a question the email does not \
    answer, that question's sentence, copied exactly from the message they are answering. \
    Empty when every question is answered, or there is no such message.";

/// What the person has written, and nothing of the rest of their mail (spec 018 D6).
#[derive(Debug, Clone, Copy)]
pub struct Written<'a> {
    pub text: &'a str,
    pub account: Option<AccountId>,
}

/// What a check found, each time with the sentence it rests on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Check {
    MissingAttachment { sentence: String },
    Unanswered { question: String },
}

#[derive(Debug, Clone)]
pub struct Composing {
    client: Arc<dyn Model>,
}

impl Composing {
    pub fn new(client: Arc<dyn Model>) -> Self {
        Self { client }
    }

    /// `Ok(None)` when the body is empty or the answer is not one line of plain words.
    pub fn subject(&self, written: &Written<'_>) -> Result<Option<String>, AiError> {
        if written.text.trim().is_empty() {
            return Ok(None);
        }
        let text: String = written.text.chars().take(4_000).collect();
        let answer = self.client.ask(&Question {
            schema: &SUBJECT,
            instructions: SUBJECT_ASKED,
            data: &text,
            account: written.account,
            image: None,
        })?;
        Ok(one_line(&answer))
    }

    /// `answering` is the own text of the message being replied to; `attached` says whether the
    /// draft already carries a file, in which case its mention is not asked about.
    pub fn check(
        &self,
        written: &Written<'_>,
        answering: Option<&str>,
        attached: bool,
    ) -> Result<Option<Check>, AiError> {
        if written.text.trim().is_empty() {
            return Ok(None);
        }
        let mut data: String = written.text.chars().take(3_000).collect();
        if let Some(answering) = answering {
            data.push_str("\n\n---- the message they are answering ----\n");
            data.extend(answering.chars().take(3_000));
        }
        let answer = self.client.ask(&Question {
            schema: &CHECK,
            instructions: CHECK_ASKED,
            data: &data,
            account: written.account,
            image: None,
        })?;
        Ok(found(&answer, written.text, answering, attached))
    }
}

fn one_line(answer: &Map<String, Value>) -> Option<String> {
    let subject = answer.get("subject")?.as_str()?.trim();
    let alphanumeric = subject.chars().filter(|c| c.is_alphanumeric()).count();
    (alphanumeric >= 3 && !subject.contains('\n')).then(|| subject.to_owned())
}

fn found(
    answer: &Map<String, Value>,
    own: &str,
    answering: Option<&str>,
    attached: bool,
) -> Option<Check> {
    let said = |field: &str| answer.get(field).and_then(Value::as_str).map(str::trim);
    if !attached
        && let Some(sentence) = said("attachment")
        && span_of(sentence, &OwnText::new(own)).is_some()
    {
        return Some(Check::MissingAttachment {
            sentence: sentence.to_owned(),
        });
    }
    let (question, answering) = (said("unanswered")?, answering?);
    span_of(question, &OwnText::new(answering))?;
    Some(Check::Unanswered {
        question: question.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use postio_config::ModelEndpoint;

    use super::*;
    use crate::Client;
    use crate::fake::{FakeRuntime, Reply};

    const DRAFT: &str = "Hi Quinn,\n\nThe slides are attached. I will be late on Friday.\n\nAda";
    const ASKED_OF_ME: &str = "Can you send the slides? And are you free on Friday?";

    fn composing(answer: &str) -> Composing {
        let runtime = FakeRuntime::always(Reply::content(answer));
        Composing::new(Arc::new(
            Client::new(
                ModelEndpoint::parse("http://127.0.0.1:11434/v1").expect("loopback"),
                "a-small-model",
            )
            .with_transport(Arc::new(runtime)),
        ))
    }

    fn written(text: &str) -> Written<'_> {
        Written {
            text,
            account: None,
        }
    }

    #[test]
    fn a_subject_is_one_line_of_words() {
        let subject = composing(r#"{"subject":"Slides and Friday"}"#)
            .subject(&written(DRAFT))
            .expect("an answer");
        assert_eq!(subject.as_deref(), Some("Slides and Friday"));
        for bad in [
            r#"{"subject":""}"#,
            r#"{"subject":"two\nlines"}"#,
            r#"{"subject":"--"}"#,
        ] {
            assert_eq!(
                composing(bad).subject(&written(DRAFT)).expect("an answer"),
                None,
                "{bad}"
            );
        }
    }

    #[test]
    fn an_empty_body_asks_nothing() {
        let runtime = FakeRuntime::always(Reply::content(r#"{"subject":"x"}"#));
        let composing = Composing::new(Arc::new(
            Client::new(
                ModelEndpoint::parse("http://127.0.0.1:11434/v1").expect("loopback"),
                "a-small-model",
            )
            .with_transport(Arc::new(runtime.clone())),
        ));
        assert_eq!(composing.subject(&written("  \n")).expect("no error"), None);
        assert_eq!(
            composing
                .check(&written(""), None, false)
                .expect("no error"),
            None
        );
        assert!(runtime.requests().is_empty());
    }

    #[test]
    fn a_mentioned_attachment_that_is_not_attached_is_named_by_its_sentence() {
        let sentence = "The slides are attached.";
        let answer = format!(r#"{{"attachment":"{sentence}","unanswered":""}}"#);
        let check = composing(&answer)
            .check(&written(DRAFT), None, false)
            .expect("an answer");
        assert_eq!(
            check,
            Some(Check::MissingAttachment {
                sentence: sentence.to_owned()
            })
        );
        assert_eq!(
            composing(&answer)
                .check(&written(DRAFT), None, true)
                .expect("an answer"),
            None,
            "a file is attached"
        );
    }

    #[test]
    fn a_sentence_the_draft_does_not_hold_is_no_finding() {
        let answer = r#"{"attachment":"The deck is enclosed.","unanswered":""}"#;
        assert_eq!(
            composing(answer)
                .check(&written(DRAFT), None, false)
                .expect("an answer"),
            None
        );
    }

    #[test]
    fn an_unanswered_question_is_one_the_other_message_asks() {
        let question = "are you free on Friday?";
        let answer = format!(r#"{{"attachment":"","unanswered":"{question}"}}"#);
        let check = composing(&answer)
            .check(&written(DRAFT), Some(ASKED_OF_ME), true)
            .expect("an answer");
        assert_eq!(
            check,
            Some(Check::Unanswered {
                question: question.to_owned()
            })
        );

        let invented = r#"{"attachment":"","unanswered":"Will you come on Monday?"}"#;
        assert_eq!(
            composing(invented)
                .check(&written(DRAFT), Some(ASKED_OF_ME), true)
                .expect("an answer"),
            None,
            "a question the message never asked"
        );
        assert_eq!(
            composing(&answer)
                .check(&written(DRAFT), None, true)
                .expect("an answer"),
            None,
            "nothing is being answered"
        );
    }
}
