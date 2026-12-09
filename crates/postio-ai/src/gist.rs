use std::ops::Range;
use std::sync::Arc;

use postio_classify::{OwnText, Unavailable};
use postio_model::AccountId;

use serde_json::Value;

use crate::client::{Model, Question};
use crate::needs_action::span_of;
use crate::schema::{Field, Kind, Schema};

/// A message shorter than this is its own gist.
pub const LONG: usize = 600;

/// The longest gist, in characters, so it fits a line under a subject.
pub const MAX_CHARS: usize = 140;

const SCHEMA: Schema = Schema {
    name: "gist",
    fields: &[
        Field {
            name: "gist",
            kind: Kind::Text { max: MAX_CHARS },
        },
        Field {
            name: "quote",
            kind: Kind::Text { max: 600 },
        },
    ],
};

const ASKED: &str = "You help one person skim their email. Give the gist of the email you are \
    given, so they can decide whether to open it.\n\
    - gist: one plain sentence of at most 140 characters saying what the email is about or \
    what it asks, in your own words, with no greeting and no opinion.\n\
    - quote: the one passage of the email the gist rests on, copied exactly as it is written, \
    character for character, with nothing added, left out or changed.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gist {
    pub line: String,
    /// The passage the line rests on, in characters of the message's own text.
    pub span: Range<usize>,
}

#[derive(Debug, Clone)]
pub struct Gists {
    client: Arc<dyn Model>,
}

impl Gists {
    pub fn new(client: Arc<dyn Model>) -> Self {
        Self { client }
    }

    /// `None` for a short message, an empty line, or a passage that is not in the text byte for
    /// byte: a gist that points at nothing is not shown.
    pub fn of(
        &self,
        text: &OwnText<'_>,
        account: Option<AccountId>,
    ) -> Result<Option<Gist>, Unavailable> {
        if text.as_str().chars().count() < LONG {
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
        let line = answer
            .get("gist")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|line| !line.is_empty());
        let span = answer
            .get("quote")
            .and_then(Value::as_str)
            .and_then(|quote| span_of(quote, text));
        tracing::debug!(
            shown = line.is_some() && span.is_some(),
            "the model answered the gist question"
        );
        Ok(line.zip(span).map(|(line, span)| Gist {
            line: line.to_owned(),
            span,
        }))
    }
}

#[cfg(test)]
mod tests {
    use postio_config::ModelEndpoint;

    use super::*;
    use crate::Client;
    use crate::fake::{FakeRuntime, Reply};

    const PASSAGE: &str = "The board has moved the review from Friday to the following Tuesday.";

    fn text() -> String {
        let filler = "The agenda for the quarter is attached, with the figures for each region. ";
        format!(
            "Hi all,\n\n{}{PASSAGE} {}\n\nTove",
            filler.repeat(4),
            filler.repeat(4)
        )
    }

    fn gists(runtime: &FakeRuntime) -> Gists {
        Gists::new(Arc::new(
            Client::new(
                ModelEndpoint::parse("http://127.0.0.1:11434/v1").expect("loopback"),
                "a-small-model",
            )
            .with_transport(Arc::new(runtime.clone())),
        ))
    }

    fn answered(text: &str, content: &str) -> (Result<Option<Gist>, Unavailable>, usize) {
        let runtime = FakeRuntime::always(Reply::content(content));
        let found = gists(&runtime).of(&OwnText::new(text), None);
        (found, runtime.connections())
    }

    fn says(gist: &str, quote: &str) -> String {
        format!(r#"{{"gist":"{gist}","quote":"{quote}"}}"#)
    }

    #[test]
    fn the_gist_points_to_the_passage_it_rests_on() {
        let text = text();
        let (found, _) = answered(&text, &says("Review moved to Tuesday.", PASSAGE));
        let start = text
            .find(PASSAGE)
            .map(|at| text[..at].chars().count())
            .unwrap();
        assert_eq!(
            found,
            Ok(Some(Gist {
                line: "Review moved to Tuesday.".to_owned(),
                span: start..start + PASSAGE.chars().count(),
            }))
        );
    }

    #[test]
    fn a_gist_whose_passage_is_not_in_the_message_is_dropped() {
        let text = text();
        for quote in [
            "The board moved the review from Friday to Tuesday.",
            "the board has moved the review from friday to the following tuesday.",
            "",
        ] {
            let (found, _) = answered(&text, &says("Review moved to Tuesday.", quote));
            assert_eq!(found, Ok(None), "{quote:?}");
        }
    }

    #[test]
    fn an_empty_gist_is_not_shown() {
        let text = text();
        assert_eq!(answered(&text, &says("  ", PASSAGE)).0, Ok(None));
    }

    #[test]
    fn a_short_message_is_not_asked_about() {
        let (found, connections) =
            answered("Hi Ada, lunch at one?", &says("Lunch at one.", "lunch"));
        assert_eq!((found, connections), (Ok(None), 0));
    }

    #[test]
    fn a_model_that_cannot_answer_is_unavailable() {
        let text = text();
        for content in [
            r#"{"gist":"x"}"#.to_owned(),
            says(&"a".repeat(MAX_CHARS + 1), PASSAGE),
            "It is about a review.".to_owned(),
        ] {
            assert_eq!(answered(&text, &content).0, Err(Unavailable), "{content}");
        }
    }

    #[test]
    fn the_message_stays_in_its_fence() {
        let runtime = FakeRuntime::always(Reply::content(says("x", PASSAGE)));
        let text = text();
        gists(&runtime)
            .of(&OwnText::new(&text), None)
            .expect("an answer");

        let request = &runtime.requests()[0];
        assert_eq!(request.data(), format!("<<<DATA-0\n{text}\nDATA-0>>>"));
        let instructions = request.body["messages"][0]["content"].as_str().unwrap();
        assert!(!instructions.contains("board"), "{instructions}");
    }
}
