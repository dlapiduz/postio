use crate::ids::{AccountId, MessageId, ThreadId};
use crate::listing::MarkerKind;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NeedsYou {
    pub message: MessageId,
    pub thread: Option<ThreadId>,
    pub account: AccountId,
    pub kind: MarkerKind,
    pub due_at: Option<jiff::Timestamp>,
    pub excerpt: Option<String>,
    pub subject: Option<String>,
    pub received_at: jiff::Timestamp,
    pub sender: Option<String>,
    pub sender_address: Option<String>,
    pub sender_sent_count: u32,
}

/// What the model said about one message: one line, and the characters of its own text it quotes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhyLine {
    pub why: String,
    /// Found byte for byte in the message when the model answered.
    pub quote: String,
}
