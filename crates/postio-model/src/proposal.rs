use crate::address::EmailAddress;
use crate::ids::{AccountId, MessageId, ProposalId};

pub const WAITING_CAP: u32 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProposalState {
    Waiting,
    Accepted,
    Dismissed,
}

impl ProposalState {
    pub fn as_str(self) -> &'static str {
        match self {
            ProposalState::Waiting => "waiting",
            ProposalState::Accepted => "accepted",
            ProposalState::Dismissed => "dismissed",
        }
    }

    pub fn parse(text: &str) -> Option<ProposalState> {
        match text {
            "waiting" => Some(ProposalState::Waiting),
            "accepted" => Some(ProposalState::Accepted),
            "dismissed" => Some(ProposalState::Dismissed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    pub id: ProposalId,
    pub account: AccountId,
    pub query: String,
    pub proposed: u64,
    pub created_at: jiff::Timestamp,
    pub state: ProposalState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposalSample {
    pub message: MessageId,
    pub from: Option<EmailAddress>,
    pub subject: Option<String>,
    pub received_at: jiff::Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposalReview {
    pub proposal: Proposal,
    pub count: u64,
    pub range: Option<(jiff::Timestamp, jiff::Timestamp)>,
    pub senders: Vec<(String, u32)>,
    pub samples: Vec<ProposalSample>,
    pub flagged: u64,
    pub replied: u64,
    pub attachments: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProposalRefusal {
    Full,
    NotShared,
    Gone,
    Moved { now: u64 },
    Store(String),
}
