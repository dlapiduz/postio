use std::ops::Range;

use crate::{AccountId, MessageId, OrderId, ThreadId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OrderStatus {
    Ordered,
    Shipped,
    OutForDelivery,
    Delivered,
    Cancelled,
    Returned,
}

impl OrderStatus {
    pub const ALL: [OrderStatus; 6] = [
        OrderStatus::Ordered,
        OrderStatus::Shipped,
        OrderStatus::OutForDelivery,
        OrderStatus::Delivered,
        OrderStatus::Cancelled,
        OrderStatus::Returned,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            OrderStatus::Ordered => "ordered",
            OrderStatus::Shipped => "shipped",
            OrderStatus::OutForDelivery => "out-for-delivery",
            OrderStatus::Delivered => "delivered",
            OrderStatus::Cancelled => "cancelled",
            OrderStatus::Returned => "returned",
        }
    }

    pub fn from_name(name: &str) -> Option<OrderStatus> {
        OrderStatus::ALL.into_iter().find(|s| s.as_str() == name)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Subject,
    Text,
}

impl Part {
    pub const fn as_str(self) -> &'static str {
        match self {
            Part::Subject => "subject",
            Part::Text => "text",
        }
    }

    pub fn from_name(name: &str) -> Option<Part> {
        [Part::Subject, Part::Text]
            .into_iter()
            .find(|part| part.as_str() == name)
    }
}

/// Characters of a message's subject or first lines, so what was read can be quoted byte for byte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub part: Part,
    pub span: Range<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderNumber {
    /// Lowercased, so two spellings of one number gather together.
    pub key: String,
    pub at: Found,
}

/// One message's word on an order, with the spans it was read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderEvent {
    pub account: AccountId,
    pub message: MessageId,
    /// `None` while threading has not placed it; a message with no number then starts an order of
    /// its own.
    pub thread: Option<ThreadId>,
    /// The sender's domain, lowercased: with the number it says whose order this is.
    pub domain: String,
    pub sent_at: jiff::Timestamp,
    pub status: OrderStatus,
    pub status_at: Found,
    pub number: Option<OrderNumber>,
    pub arrival: Option<String>,
}

/// What its latest message says it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Order {
    pub id: OrderId,
    pub account: AccountId,
    pub domain: String,
    pub merchant: Option<String>,
    pub number: Option<String>,
    pub status: OrderStatus,
    pub status_at: jiff::Timestamp,
    pub arrival: Option<String>,
    pub latest: MessageId,
    pub dismissed_at: Option<jiff::Timestamp>,
    /// The subject of its latest mail: what an order with no number is told apart by.
    pub subject: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_status_reads_back_from_its_name() {
        for status in OrderStatus::ALL {
            assert_eq!(OrderStatus::from_name(status.as_str()), Some(status));
        }
        assert_eq!(OrderStatus::from_name("lost"), None);
    }
}

/// What the model read in an order's latest mail; empty when the mail does not say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderWords {
    pub arrival: String,
    pub items: String,
}
