use std::ops::Range;
use std::sync::Arc;

use serde_json::{Map, Value};

use crate::client::{AiError, Model, Question};
use crate::schema::{Field, Kind, Schema};

const MAX_TEXT_CHARS: usize = 6000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposedEvent {
    pub title: String,
    pub day: jiff::civil::Date,
    pub start: jiff::civil::Time,
    pub end: Option<jiff::civil::Time>,
    pub location: String,
    /// Bytes of the text asked about, where the model's quote sits verbatim.
    pub span: Range<usize>,
}

#[derive(Debug, Clone)]
pub struct EventFromProse {
    client: Arc<dyn Model>,
}

impl EventFromProse {
    pub fn new(client: Arc<dyn Model>) -> Self {
        Self { client }
    }

    /// `None` when the text proposes no meeting. Anything the model wrote that a calendar would
    /// refuse, or a quote that is not in `text` byte for byte, is an error, never a guess.
    pub fn propose(
        &self,
        text: &str,
        sent: jiff::civil::Date,
    ) -> Result<Option<ProposedEvent>, AiError> {
        let end = text
            .char_indices()
            .nth(MAX_TEXT_CHARS)
            .map_or(text.len(), |(at, _)| at);
        let text = &text[..end];
        let instructions = format!(
            "{ASKED}\n\nThe email was sent on {}.",
            sent.strftime("%A %Y-%m-%d")
        );
        let answer = self.client.ask(&Question {
            schema: &SCHEMA,
            instructions: &instructions,
            data: text,
            account: None,
            image: None,
        })?;
        read(&answer, text, sent)
    }
}

const SCHEMA: Schema = Schema {
    name: "event_from_prose",
    fields: &[
        Field {
            name: "kind",
            kind: Kind::Choice(&["event", "none"]),
        },
        Field {
            name: "title",
            kind: Kind::Text { max: 80 },
        },
        Field {
            name: "day",
            kind: Kind::Date,
        },
        Field {
            name: "start",
            kind: Kind::Text { max: 5 },
        },
        Field {
            name: "end",
            kind: Kind::Text { max: 5 },
        },
        Field {
            name: "location",
            kind: Kind::Text { max: 100 },
        },
        Field {
            name: "quote",
            kind: Kind::Text { max: 300 },
        },
    ],
};

const ASKED: &str = "You help one person with their calendar. The email you are given was \
    sent to them. Decide whether its author proposes a meeting or event at a stated day.\n\
    - kind: \"event\" when it does; \"none\" otherwise, including a vague wish to meet \
    some time. When unsure, answer \"none\".\n\
    - title: a short name for the event. Empty when kind is \"none\".\n\
    - day: the day as YYYY-MM-DD, counted from the day the email was sent.\n\
    - start: 24-hour HH:MM. An event with no stated time is \"none\".\n\
    - end: 24-hour HH:MM, or empty when the email gives none.\n\
    - location: where, or empty.\n\
    - quote: the one sentence that proposes it, copied exactly as it is written in the \
    email, character for character, with nothing added, left out or changed.";

fn text<'a>(answer: &'a Map<String, Value>, field: &str) -> &'a str {
    answer
        .get(field)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
}

fn clock(answer: &Map<String, Value>, field: &str) -> Result<Option<jiff::civil::Time>, AiError> {
    match text(answer, field) {
        "" => Ok(None),
        said => jiff::civil::Time::strptime("%H:%M", said)
            .map(Some)
            .map_err(|_| AiError::Malformed(format!("a {field} that is not HH:MM"))),
    }
}

fn read(
    answer: &Map<String, Value>,
    text_asked: &str,
    sent: jiff::civil::Date,
) -> Result<Option<ProposedEvent>, AiError> {
    let refused = |what: &str| AiError::Malformed(what.to_owned());
    if text(answer, "kind") != "event" {
        return Ok(None);
    }
    let title = text(answer, "title");
    if title.is_empty() {
        return Err(refused("an event with no title"));
    }
    let day = jiff::civil::Date::strptime("%Y-%m-%d", text(answer, "day"))
        .map_err(|_| refused("a day that is not a date"))?;
    if day < sent {
        return Err(refused("an event before the email was sent"));
    }
    let start = clock(answer, "start")?.ok_or_else(|| refused("an event with no time"))?;
    let end = clock(answer, "end")?;
    if end.is_some_and(|end| end <= start) {
        return Err(refused("an end that is not after a start"));
    }
    let quote = text(answer, "quote");
    if quote.chars().filter(|c| c.is_alphanumeric()).count() < 3 {
        return Err(refused("no quote"));
    }
    let at = text_asked
        .find(quote)
        .ok_or_else(|| refused("a quote that is not in the message"))?;
    Ok(Some(ProposedEvent {
        title: title.to_owned(),
        day,
        start,
        end,
        location: text(answer, "location").to_owned(),
        span: at..at + quote.len(),
    }))
}

#[cfg(test)]
mod tests {
    use postio_config::ModelEndpoint;

    use super::*;
    use crate::Client;
    use crate::fake::{FakeRuntime, Reply};

    const MAIL: &str = "Hi,\n\nCan we meet Thursday at 3 at the harbour cafe?\n\nTove";
    const ASK: &str = "Can we meet Thursday at 3 at the harbour cafe?";
    const SENT: jiff::civil::Date = jiff::civil::date(2026, 6, 2);

    fn asked(content: &str) -> (Result<Option<ProposedEvent>, AiError>, FakeRuntime) {
        let runtime = FakeRuntime::always(Reply::content(content));
        let client = Client::new(
            ModelEndpoint::parse("http://127.0.0.1:11434/v1").expect("loopback"),
            "a-small-model",
        )
        .with_transport(Arc::new(runtime.clone()));
        (
            EventFromProse::new(Arc::new(client)).propose(MAIL, SENT),
            runtime,
        )
    }

    fn event(day: &str, start: &str, end: &str, quote: &str) -> String {
        format!(
            r#"{{"kind":"event","title":"Coffee with Tove","day":"{day}","start":"{start}","end":"{end}","location":"the harbour cafe","quote":"{quote}"}}"#
        )
    }

    #[test]
    fn a_proposal_in_the_prose_is_an_event_and_the_span_is_its_own_bytes() {
        let (found, _) = asked(&event("2026-06-04", "15:00", "", ASK));
        let found = found.expect("an answer").expect("an event");

        assert_eq!(found.title, "Coffee with Tove");
        assert_eq!(found.day, jiff::civil::date(2026, 6, 4));
        assert_eq!(found.start, jiff::civil::time(15, 0, 0, 0));
        assert_eq!(found.end, None);
        assert_eq!(found.location, "the harbour cafe");
        assert_eq!(&MAIL[found.span], ASK);
    }

    #[test]
    fn a_quote_that_is_not_the_message_s_own_words_is_no_event() {
        for quote in [
            "Can we meet on Thursday at 3 at the harbour cafe?",
            "can we meet thursday at 3 at the harbour cafe?",
            "ok",
            "",
        ] {
            let (found, _) = asked(&event("2026-06-04", "15:00", "", quote));

            assert!(matches!(found, Err(AiError::Malformed(_))), "{quote:?}");
        }
    }

    #[test]
    fn what_a_calendar_would_refuse_is_no_event() {
        for answer in [
            event("2026-06-01", "15:00", "", ASK),
            event("next thursday", "15:00", "", ASK),
            event("2026-06-04", "3pm", "", ASK),
            event("2026-06-04", "15:00", "14:00", ASK),
            event("2026-06-04", "", "16:00", ASK),
            event("2026-06-04", "", "", ASK),
        ] {
            let (found, _) = asked(&answer);

            assert!(matches!(found, Err(AiError::Malformed(_))), "{answer}");
        }
    }

    #[test]
    fn a_message_that_proposes_nothing_is_no_event() {
        let (found, _) = asked(
            r#"{"kind":"none","title":"","day":"","start":"","end":"","location":"","quote":""}"#,
        );

        assert_eq!(found, Ok(None));
    }

    #[test]
    fn the_request_holds_the_message_and_the_day_it_was_sent_and_nothing_else() {
        let (_, runtime) = asked(&event("2026-06-04", "15:00", "", ASK));
        let request = &runtime.requests()[0];

        assert!(request.data().contains(ASK), "{}", request.data());
        let instructions = request.body["messages"][0]["content"].as_str().unwrap();
        assert!(
            instructions.contains("Tuesday 2026-06-02"),
            "{instructions}"
        );
        assert!(request.body.get("tools").is_none());
    }
}
