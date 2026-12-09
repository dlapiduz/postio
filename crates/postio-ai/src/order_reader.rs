use postio_model::{AccountId, Found, Part};
use serde_json::{Map, Value};
use std::sync::Arc;

use crate::client::{AiError, Model, Question};
use crate::schema::{Field, Kind, Schema};

const SCHEMA: Schema = Schema {
    name: "order_reader",
    fields: &[
        Field {
            name: "arrival",
            kind: Kind::Text { max: 200 },
        },
        Field {
            name: "items",
            kind: Kind::Text { max: 200 },
        },
    ],
};

const ASKED: &str = "You read one email about an order the reader placed. Say what it says \
    and nothing else.\n\
    - arrival: the words that say when the order arrives or is expected, copied exactly as \
    written, character for character. Empty when the email does not say.\n\
    - items: the words that name what was ordered, copied exactly as written. Empty when \
    the email does not name it.";

/// What the model is given about one order's mail: its subject and its first lines.
#[derive(Debug, Clone, Copy)]
pub struct OrderMail<'a> {
    pub subject: Option<&'a str>,
    pub text: &'a str,
    pub account: Option<AccountId>,
}

/// Words found byte for byte in the mail, with where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    pub words: String,
    pub at: Found,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OrderReading {
    pub arrival: Option<Said>,
    pub items: Option<Said>,
}

#[derive(Debug, Clone)]
pub struct OrderReader {
    client: Arc<dyn Model>,
}

impl OrderReader {
    pub fn new(client: Arc<dyn Model>) -> Self {
        Self { client }
    }

    /// `Ok(None)` when nothing the model said is in the mail verbatim.
    pub fn read(&self, mail: &OrderMail<'_>) -> Result<Option<OrderReading>, AiError> {
        if mail.text.trim().is_empty()
            && mail.subject.is_none_or(|subject| subject.trim().is_empty())
        {
            return Ok(None);
        }
        let data = format!("Subject: {}\n\n{}", mail.subject.unwrap_or(""), mail.text);
        let answer = self.client.ask(&Question {
            schema: &SCHEMA,
            instructions: ASKED,
            data: &data,
            account: mail.account,
            image: None,
        })?;
        let reading = OrderReading {
            arrival: said(&answer, "arrival", mail),
            items: said(&answer, "items", mail),
        };
        Ok((reading != OrderReading::default()).then_some(reading))
    }
}

fn said(answer: &Map<String, Value>, field: &str, mail: &OrderMail<'_>) -> Option<Said> {
    let words = answer.get(field)?.as_str()?.trim();
    if words.chars().filter(|c| c.is_alphanumeric()).count() < 3 {
        return None;
    }
    let at = [
        (Part::Subject, mail.subject.unwrap_or("")),
        (Part::Text, mail.text),
    ]
    .into_iter()
    .find_map(|(part, whole)| {
        let byte = whole.find(words)?;
        let start = whole[..byte].chars().count();
        Some(Found {
            part,
            span: start..start + words.chars().count(),
        })
    })?;
    Some(Said {
        words: words.to_owned(),
        at,
    })
}

#[cfg(test)]
mod tests {
    use postio_config::ModelEndpoint;

    use super::*;
    use crate::Client;
    use crate::fake::{FakeRuntime, Reply};

    const TEXT: &str =
        "Hi Ada,\n\nYour lamp ships today and should arrive on Friday 12 June.\n\nLamp Shop";

    fn read(answer: &str) -> Result<Option<OrderReading>, AiError> {
        let runtime = FakeRuntime::always(Reply::content(answer));
        OrderReader::new(Arc::new(
            Client::new(
                ModelEndpoint::parse("http://127.0.0.1:11434/v1").expect("loopback"),
                "a-small-model",
            )
            .with_transport(Arc::new(runtime)),
        ))
        .read(&OrderMail {
            subject: Some("Your lamp has shipped"),
            text: TEXT,
            account: None,
        })
    }

    #[test]
    fn what_the_model_quotes_comes_back_with_where_it_stands_in_the_mail() {
        let got = read(r#"{"arrival":"arrive on Friday 12 June","items":"Your lamp ships today"}"#)
            .expect("an answer")
            .expect("a reading");
        let arrival = got.arrival.expect("an arrival");
        assert_eq!(arrival.words, "arrive on Friday 12 June");
        assert_eq!(arrival.at.part, Part::Text);
        let start = "Hi Ada,\n\nYour lamp ships today and should "
            .chars()
            .count();
        assert_eq!(
            arrival.at.span,
            start..start + arrival.words.chars().count()
        );
        assert_eq!(got.items.expect("items").at.part, Part::Text);
    }

    #[test]
    fn words_not_in_the_mail_are_dropped_one_by_one() {
        let got = read(r#"{"arrival":"arriving Friday the twelfth","items":"lamp"}"#)
            .expect("an answer")
            .expect("the items stand");
        assert_eq!(got.arrival, None);
        assert!(got.items.is_some());
        assert_eq!(
            read(r#"{"arrival":"tomorrow","items":"a desk"}"#).expect("an answer"),
            None
        );
    }

    #[test]
    fn words_may_stand_in_the_subject() {
        let got = read(r#"{"arrival":"","items":"Your lamp has shipped"}"#)
            .expect("an answer")
            .expect("a reading");
        assert_eq!(got.items.expect("items").at.part, Part::Subject);
    }
}
