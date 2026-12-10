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

/// A message the person sent and still waits on an answer to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FollowUp {
    pub message: crate::ids::MessageId,
    pub thread: crate::ids::ThreadId,
    pub subject: Option<String>,
    /// Who it went to: the first recipient's name, else their address.
    pub to: String,
    pub sent_at: jiff::Timestamp,
}

/// What the model said about one message: one line, and the characters of its own text it quotes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhyLine {
    pub why: String,
    /// Found byte for byte in the message when the model answered.
    pub quote: String,
}

/// Due date first, soonest first; then questions before to-dos; then the people the person writes
/// to most; then the oldest. The message id ends ties, so the same mail is in the same order
/// tomorrow.
pub fn rule_order(rows: &mut [NeedsYou]) {
    rows.sort_by_key(|row| {
        (
            row.due_at.is_none(),
            row.due_at,
            kind_rank(row.kind),
            std::cmp::Reverse(row.sender_sent_count),
            row.received_at,
            row.message,
        )
    });
}

fn kind_rank(kind: MarkerKind) -> u8 {
    match kind {
        MarkerKind::Question => 0,
        MarkerKind::Invite | MarkerKind::NoReply => 1,
        MarkerKind::Todo => 2,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ComingKind {
    Flight,
    Hotel,
    Travel,
    Appointment,
    #[default]
    Event,
}

impl ComingKind {
    pub const ALL: [ComingKind; 5] = [
        ComingKind::Flight,
        ComingKind::Hotel,
        ComingKind::Travel,
        ComingKind::Appointment,
        ComingKind::Event,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            ComingKind::Flight => "flight",
            ComingKind::Hotel => "hotel",
            ComingKind::Travel => "travel",
            ComingKind::Appointment => "appointment",
            ComingKind::Event => "event",
        }
    }

    pub fn from_name(name: &str) -> Option<ComingKind> {
        ComingKind::ALL
            .into_iter()
            .find(|kind| kind.as_str() == name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComingUp {
    pub message: MessageId,
    pub kind: ComingKind,
    pub title: String,
    pub start: jiff::Timestamp,
    pub place: String,
    /// Structured extra detail when present (e.g. flight code/route `"AA 142 · JFK → SFO"`).
    pub detail: String,
}
