use crate::{AccountId, Found, MessageId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BillKind {
    Due,
    Paid,
}

impl BillKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            BillKind::Due => "due",
            BillKind::Paid => "paid",
        }
    }

    pub fn from_name(name: &str) -> Option<BillKind> {
        [BillKind::Due, BillKind::Paid]
            .into_iter()
            .find(|kind| kind.as_str() == name)
    }
}

/// One message's word on a bill: what is owed by when, or that it was paid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BillEvent {
    pub account: AccountId,
    pub message: MessageId,
    /// The sender's domain, lowercased: a later paid notice from it settles its earlier bills.
    pub domain: String,
    pub sent_at: jiff::Timestamp,
    pub kind: BillKind,
    /// `None` on a paid notice.
    pub due: Option<jiff::civil::Date>,
    pub amount: Option<String>,
    /// The words the mail said it in, so the row can quote them byte for byte.
    pub at: Found,
}

/// A bill nobody has paid or dismissed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bill {
    pub account: AccountId,
    pub message: MessageId,
    pub domain: String,
    pub biller: Option<String>,
    pub amount: Option<String>,
    pub sent_at: jiff::Timestamp,
    pub due: jiff::civil::Date,
}
