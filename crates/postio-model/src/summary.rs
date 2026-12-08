//! A digest's summary: the one place Focus shows text a model wrote. Statements are plain
//! `String`s, so no markup, link or image can be live (ADR 0009 Q4); each carries a message
//! reference with a verbatim excerpt, found by byte search when written and when shown, and an
//! unresolved statement is not kept. A reference's number is its message's place among the
//! summary's source messages.

use serde::{Deserialize, Serialize};

use crate::ids::MessageId;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DigestSummary {
    pub statements: Vec<SummaryStatement>,
    pub messages: u32,
    pub senders: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SummaryStatement {
    pub topic: String,
    pub text: String,
    pub reference: SummaryReference,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SummaryReference {
    pub number: u32,
    pub message: MessageId,
    pub excerpt: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreadKind {
    Decided,
    Open,
    AskedOfYou,
    Context,
}

impl ThreadKind {
    pub fn heading(self) -> &'static str {
        match self {
            ThreadKind::Decided => "Decided",
            ThreadKind::Open => "Open",
            ThreadKind::AskedOfYou => "Asked of you",
            ThreadKind::Context => "Context",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadStatement {
    pub kind: ThreadKind,
    pub text: String,
    pub reference: SummaryReference,
}

/// What the model made of one thread, written for the thread's newest message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadSynopsis {
    pub statements: Vec<ThreadStatement>,
    pub newest: MessageId,
    /// The messages the model was shown, newest first until its budget ran out.
    pub used: u32,
    pub messages: u32,
}

impl ThreadSynopsis {
    pub fn is_empty(&self) -> bool {
        self.statements.is_empty()
    }

    pub fn of_kind(&self, kind: ThreadKind) -> impl Iterator<Item = &ThreadStatement> {
        self.statements
            .iter()
            .filter(move |statement| statement.kind == kind)
    }

    /// "From the last 3 of 23 messages", or "All 4 messages".
    pub fn coverage(&self) -> String {
        if self.messages == 1 {
            "The 1 message".to_owned()
        } else if self.used >= self.messages {
            format!("All {} messages", self.messages)
        } else {
            format!("From the last {} of {} messages", self.used, self.messages)
        }
    }
}

impl DigestSummary {
    /// A summary with no statement left is no summary, and the digest opens on its plain list.
    pub fn is_empty(&self) -> bool {
        self.statements.is_empty()
    }

    pub fn topics(&self) -> Vec<&str> {
        let mut topics: Vec<&str> = Vec::new();
        for statement in &self.statements {
            let topic = statement.topic.as_str();
            if !topic.is_empty() && !topics.contains(&topic) {
                topics.push(topic);
            }
        }
        topics
    }

    /// The digest row's first line: "Summary of 14 messages from 6 senders: rail funding vote, …".
    /// `None` when there is nothing to summarise.
    pub fn line(&self) -> Option<String> {
        if self.is_empty() {
            return None;
        }
        let plural = |count: u32, one: &str, many: &str| {
            if count == 1 {
                format!("1 {one}")
            } else {
                format!("{count} {many}")
            }
        };
        let topics = self
            .topics()
            .iter()
            .map(|topic| topic.to_lowercase())
            .collect::<Vec<_>>()
            .join(", ");
        Some(format!(
            "Summary of {} from {}: {topics}",
            plural(self.messages, "message", "messages"),
            plural(self.senders, "sender", "senders"),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn statement(topic: &str, number: u32) -> SummaryStatement {
        SummaryStatement {
            topic: topic.to_owned(),
            text: format!("Something about {topic}."),
            reference: SummaryReference {
                number,
                message: MessageId::new(i64::from(number)),
                excerpt: "a passage".to_owned(),
            },
        }
    }

    #[test]
    fn the_row_s_line_is_the_counts_and_the_topics_in_order() {
        let summary = DigestSummary {
            statements: vec![
                statement("Rail funding vote", 1),
                statement("Library hours", 2),
                statement("Rail funding vote", 3),
            ],
            messages: 14,
            senders: 6,
        };
        assert_eq!(
            summary.line().as_deref(),
            Some("Summary of 14 messages from 6 senders: rail funding vote, library hours")
        );
        let one = DigestSummary {
            statements: vec![statement("Sync", 1)],
            messages: 1,
            senders: 1,
        };
        assert_eq!(
            one.line().as_deref(),
            Some("Summary of 1 message from 1 sender: sync")
        );
    }

    #[test]
    fn a_thread_summary_says_how_much_of_the_thread_it_read() {
        let read = |used, messages| {
            ThreadSynopsis {
                statements: Vec::new(),
                newest: MessageId::new(1),
                used,
                messages,
            }
            .coverage()
        };
        assert_eq!(read(3, 23), "From the last 3 of 23 messages");
        assert_eq!(read(4, 4), "All 4 messages");
        assert_eq!(read(1, 1), "The 1 message");
    }

    #[test]
    fn a_summary_with_nothing_left_is_no_summary() {
        let empty = DigestSummary {
            statements: Vec::new(),
            messages: 3,
            senders: 2,
        };
        assert!(empty.is_empty());
        assert_eq!(empty.line(), None);
    }

    #[test]
    fn it_round_trips_as_the_json_the_delivery_keeps() {
        let summary = DigestSummary {
            statements: vec![statement("<a href=\"https://example.com\">x</a>", 2)],
            messages: 2,
            senders: 1,
        };
        let json = serde_json::to_string(&summary).expect("json");
        assert_eq!(
            serde_json::from_str::<DigestSummary>(&json).expect("back"),
            summary
        );
    }
}

/// What is in one attachment. Each statement points to a passage of its text by number and carries
/// a verbatim excerpt of it, kept only if both resolve (D4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentSummary {
    pub statements: Vec<AttachmentStatement>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentStatement {
    pub text: String,
    /// "Page 3", as the passage is named in search results.
    pub place: String,
    pub passage: u32,
    pub excerpt: String,
}

impl AttachmentSummary {
    pub fn is_empty(&self) -> bool {
        self.statements.is_empty()
    }
}
