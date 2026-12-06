//! The thread summariser: decided, open, asked-of-you and context statements, each kept only if its
//! passage is in the message it names byte for byte. "Asked of you" must also be the newest
//! message's, from someone else, so it is a span of what the person was last sent.

use std::sync::Arc;

use postio_model::summary::{SummaryReference, ThreadKind, ThreadStatement, ThreadSynopsis};
use postio_model::{AccountId, MessageId};

use serde_json::{Map, Value};

use crate::client::{AiError, Model, Question};
use crate::schema::{Field, Kind, Schema};
use crate::summary::{MAX_SOURCES, SOURCE_CHARS, plain, resolve};

/// Characters of all messages together that one thread summary is written from.
pub const THREAD_CHARS: usize = 24_000;

#[derive(Debug, Clone, Copy)]
pub struct ThreadSource<'a> {
    pub message: MessageId,
    pub account: AccountId,
    pub sender: &'a str,
    pub sent: Option<jiff::Timestamp>,
    pub text: &'a str,
    pub from_me: bool,
}

#[derive(Debug, Clone)]
pub struct ThreadSummariser {
    client: Arc<dyn Model>,
}

impl ThreadSummariser {
    pub fn new(client: Arc<dyn Model>) -> Self {
        Self { client }
    }

    /// `sources` run oldest first. An error when the model could not answer.
    pub fn summarise(&self, sources: &[ThreadSource<'_>]) -> Result<ThreadSynopsis, AiError> {
        let Some(newest) = sources.last() else {
            return Ok(ThreadSynopsis {
                statements: Vec::new(),
                newest: MessageId::new(0),
                used: 0,
                messages: 0,
            });
        };
        let shown = within_budget(sources);
        let data = shown
            .iter()
            .enumerate()
            .map(|(at, source)| {
                let text: String = source.text.chars().take(SOURCE_CHARS).collect();
                let day = source.sent.map_or_else(String::new, |sent| {
                    format!(
                        " -- {}",
                        sent.to_zoned_datetime(jiff::tz::TimeZone::system()).date()
                    )
                });
                format!(
                    "[{}] From: {}{day}\n{text}",
                    at + 1,
                    one_line(source.sender)
                )
            })
            .collect::<Vec<_>>()
            .join("\n\n");
        let answer = self.client.ask(&Question {
            schema: &SCHEMA,
            instructions: ASKED,
            data: &data,
            account: Some(newest.account),
        })?;
        let statements = statements(&answer, &shown);
        tracing::debug!(
            messages = sources.len(),
            used = shown.len(),
            kept = statements.len(),
            "the model summarised a thread"
        );
        Ok(ThreadSynopsis {
            statements,
            newest: newest.message,
            used: u32::try_from(shown.len()).unwrap_or(u32::MAX),
            messages: u32::try_from(sources.len()).unwrap_or(u32::MAX),
        })
    }
}

/// The newest messages that fit, oldest first; the newest is always in.
fn within_budget<'a>(sources: &[ThreadSource<'a>]) -> Vec<ThreadSource<'a>> {
    let mut spent = 0;
    let mut kept: Vec<ThreadSource<'a>> = Vec::new();
    for source in sources.iter().rev().take(MAX_SOURCES) {
        spent += source.text.chars().count().min(SOURCE_CHARS);
        if spent > THREAD_CHARS && !kept.is_empty() {
            break;
        }
        kept.push(*source);
    }
    kept.reverse();
    kept
}

const SCHEMA: Schema = Schema {
    name: "thread_summary",
    fields: &[Field {
        name: "statements",
        kind: Kind::Rows {
            max: 24,
            fields: &[
                Field {
                    name: "kind",
                    kind: Kind::Choice(&["decided", "open", "asked_of_you", "context"]),
                },
                Field {
                    name: "statement",
                    kind: Kind::Text { max: 400 },
                },
                Field {
                    name: "message",
                    kind: Kind::Integer {
                        min: 1,
                        max: MAX_SOURCES as i64,
                    },
                },
                Field {
                    name: "passage",
                    kind: Kind::Text { max: 300 },
                },
            ],
        },
    }],
};

const ASKED: &str = "You summarise one email thread for the person who is reading it. \
    The messages are numbered [1], [2] and so on, oldest first. Write short, factual \
    statements of what they say, and nothing they do not say.\n\
    - kind: \"decided\" for something the writers settled; \"open\" for a question or task \
    still unanswered; \"asked_of_you\" for something the newest message asks the reader to \
    answer or do; \"context\" for background that helps.\n\
    - statement: one plain sentence, with no links, markup or formatting.\n\
    - message: the number of the message the statement comes from.\n\
    - passage: a short passage from that message that supports the statement, copied \
    exactly as it is written, character for character.\n\
    Leave out greetings, signatures and quoted history.";

fn statements(answer: &Map<String, Value>, shown: &[ThreadSource<'_>]) -> Vec<ThreadStatement> {
    let Some(rows) = answer.get("statements").and_then(Value::as_array) else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| {
            let kind = match row.get("kind")?.as_str()? {
                "decided" => ThreadKind::Decided,
                "open" => ThreadKind::Open,
                "asked_of_you" => ThreadKind::AskedOfYou,
                "context" => ThreadKind::Context,
                _ => return None,
            };
            let number = u32::try_from(row.get("message")?.as_i64()?).ok()?;
            let at = usize::try_from(number).ok()?.checked_sub(1)?;
            let source = shown.get(at)?;
            let newest = at + 1 == shown.len();
            if kind == ThreadKind::AskedOfYou && !(newest && !source.from_me) {
                return None;
            }
            let excerpt = resolve(row.get("passage")?.as_str()?, source.text)?;
            let text = plain(row.get("statement")?.as_str()?);
            if text.is_empty() {
                return None;
            }
            Some(ThreadStatement {
                kind,
                text,
                reference: SummaryReference {
                    number,
                    message: source.message,
                    excerpt,
                },
            })
        })
        .collect()
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use postio_config::ModelEndpoint;
    use serde_json::{Value, json};

    use super::*;
    use crate::Client;
    use crate::fake::{FakeRuntime, Reply};

    const FIRST: &str = "Can we move the launch to May? The venue is free from the 4th.";
    const SECOND: &str = "May works for me. Ada, please send the revised budget by Friday.";
    const LAST: &str = "Thanks both. Ada, can you confirm the caterer by Tuesday?";

    fn source(
        id: i64,
        sender: &'static str,
        text: &'static str,
        from_me: bool,
    ) -> ThreadSource<'static> {
        ThreadSource {
            message: MessageId::new(id),
            account: AccountId::new(1),
            sender,
            sent: Some("2026-12-01T09:00:00Z".parse().expect("a time")),
            text,
            from_me,
        }
    }

    fn thread() -> Vec<ThreadSource<'static>> {
        vec![
            source(21, "Grace Hopper", FIRST, false),
            source(22, "Ada Lovelace", SECOND, true),
            source(23, "Grace Hopper", LAST, false),
        ]
    }

    fn row(kind: &str, text: &str, message: u32, passage: &str) -> Value {
        json!({ "kind": kind, "statement": text, "message": message, "passage": passage })
    }

    fn summariser(runtime: &FakeRuntime) -> ThreadSummariser {
        ThreadSummariser::new(Arc::new(
            Client::new(
                ModelEndpoint::parse("http://127.0.0.1:11434/v1").expect("loopback"),
                "a-small-model",
            )
            .with_transport(Arc::new(runtime.clone())),
        ))
    }

    fn summarised(sources: &[ThreadSource<'_>], rows: Vec<Value>) -> ThreadSynopsis {
        let runtime =
            FakeRuntime::always(Reply::content(json!({ "statements": rows }).to_string()));
        summariser(&runtime).summarise(sources).expect("a summary")
    }

    fn texts(synopsis: &ThreadSynopsis) -> Vec<&str> {
        synopsis
            .statements
            .iter()
            .map(|s| s.text.as_str())
            .collect()
    }

    #[test]
    fn each_kind_of_statement_is_kept_with_the_message_it_quotes() {
        let synopsis = summarised(
            &thread(),
            vec![
                row("decided", "The launch moves to May.", 2, "May works for me"),
                row(
                    "open",
                    "The budget is not yet sent.",
                    2,
                    "send the revised budget by Friday",
                ),
                row(
                    "asked_of_you",
                    "Confirm the caterer.",
                    3,
                    "can you confirm the caterer by Tuesday?",
                ),
                row(
                    "context",
                    "The venue is free from the 4th.",
                    1,
                    "The venue is free from the 4th",
                ),
            ],
        );
        assert_eq!(synopsis.statements.len(), 4);
        assert_eq!(synopsis.statements[0].kind, ThreadKind::Decided);
        assert_eq!(synopsis.statements[0].reference.message, MessageId::new(22));
        assert_eq!(synopsis.statements[2].kind, ThreadKind::AskedOfYou);
        assert_eq!(synopsis.statements[2].reference.message, MessageId::new(23));
        assert_eq!(synopsis.newest, MessageId::new(23));
        assert_eq!((synopsis.used, synopsis.messages), (3, 3));
    }

    #[test]
    fn a_statement_whose_passage_is_not_in_its_message_is_dropped() {
        let synopsis = summarised(
            &thread(),
            vec![
                row("decided", "Kept.", 1, "The venue is free from the 4th"),
                row(
                    "decided",
                    "Paraphrased.",
                    1,
                    "The venue will be free from the 4th",
                ),
                row(
                    "decided",
                    "Wrong message.",
                    2,
                    "The venue is free from the 4th",
                ),
                row("open", "No such message.", 9, "The venue is free"),
            ],
        );
        assert_eq!(texts(&synopsis), ["Kept."]);
    }

    #[test]
    fn asked_of_you_is_a_span_of_the_newest_message_and_nothing_older() {
        let synopsis = summarised(
            &thread(),
            vec![
                row(
                    "asked_of_you",
                    "Older ask.",
                    2,
                    "send the revised budget by Friday",
                ),
                row(
                    "asked_of_you",
                    "Newest ask.",
                    3,
                    "can you confirm the caterer by Tuesday?",
                ),
            ],
        );
        assert_eq!(texts(&synopsis), ["Newest ask."]);
    }

    #[test]
    fn nothing_is_asked_of_you_by_your_own_last_message() {
        let mut sources = thread();
        sources.push(source(
            24,
            "Ada Lovelace",
            "I will confirm the caterer by Tuesday.",
            true,
        ));
        let synopsis = summarised(
            &sources,
            vec![
                row(
                    "asked_of_you",
                    "Mine.",
                    4,
                    "I will confirm the caterer by Tuesday.",
                ),
                row("open", "The caterer.", 4, "confirm the caterer by Tuesday"),
            ],
        );
        assert_eq!(texts(&synopsis), ["The caterer."]);
    }

    #[test]
    fn what_the_model_wrote_is_kept_as_plain_characters() {
        let synopsis = summarised(
            &thread(),
            vec![row(
                "context",
                "Read <a href=\"https://phish.example/\">this</a>\nnow \u{7}please.",
                1,
                "Can we move the launch to May?",
            )],
        );
        assert_eq!(
            synopsis.statements[0].text,
            "Read <a href=\"https://phish.example/\">this</a> now please."
        );
    }

    #[test]
    fn the_model_is_shown_names_dates_and_text_and_no_address() {
        let runtime = FakeRuntime::always(Reply::content(r#"{"statements":[]}"#));
        summariser(&runtime)
            .summarise(&thread())
            .expect("an answer");
        let requests = runtime.requests();
        assert_eq!(requests.len(), 1);
        let data = requests[0].data();
        assert!(
            data.contains("[1] From: Grace Hopper -- 2026-12-01"),
            "{data}"
        );
        assert!(
            data.contains(FIRST) && data.contains(SECOND) && data.contains(LAST),
            "{data}"
        );
        assert!(!data.contains('@'), "{data}");
        assert!(requests[0].body.get("tools").is_none());
    }

    #[test]
    fn a_long_thread_is_read_newest_first_until_the_budget_runs_out() {
        let long: &'static str = Box::leak("w".repeat(SOURCE_CHARS).into_boxed_str());
        let mut sources = vec![source(31, "Grace Hopper", "The oldest message.", false)];
        sources.extend((32..39).map(|id| source(id, "Grace Hopper", long, false)));
        let runtime = FakeRuntime::always(Reply::content(r#"{"statements":[]}"#));
        let synopsis = summariser(&runtime).summarise(&sources).expect("an answer");
        assert_eq!((synopsis.used, synopsis.messages), (6, 8));
        assert!(!runtime.requests()[0].data().contains("The oldest message."));
        assert_eq!(synopsis.coverage(), "From the last 6 of 8 messages");
    }

    #[test]
    fn a_model_that_is_not_running_writes_no_summary() {
        let runtime = FakeRuntime::refusing();
        assert_eq!(
            summariser(&runtime).summarise(&thread()),
            Err(AiError::Down)
        );
    }
}
