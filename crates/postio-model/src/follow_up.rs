use crate::ids::MessageId;

/// Sent mail with a standing reminder: no one else has written in its conversation since.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FollowUp {
    pub message: MessageId,
    pub subject: Option<String>,
    pub sent_at: jiff::Timestamp,
}
