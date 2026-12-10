//! Classification for Postio Focus: one fixed-schema answer per message, decided in layers with the
//! guards first. This crate cannot send mail: nothing that sends is in its dependency closure (ADR
//! 0009). [`at_filing`] and [`at_body`] are the two moments a message is classified; [`ModelLayer`]
//! is where the user's own model answers, with the built-in detector as fallback.

/// Raise it when a rule change should classify stored mail again: every record at an older version
/// is then due.
pub const VERSION: u32 = 1;

mod bills;
pub mod bounce;
mod coming;
mod digests;
pub mod duplicates;
mod facts;
mod filters;
mod guards;
mod input;
pub mod kind;
mod needs_action;
mod orders;
mod outcome;
mod pipeline;
mod rules;
mod senders;
pub mod signature;
pub mod tally;

pub use bills::{Bills, BillsError, Reading as BillReading};
pub use coming::{Coming, ComingError, ComingReading};
pub use digests::Digests;
pub use facts::Facts;
pub use input::{BodyMessage, EXCERPT_CHARS, FiledMessage, OwnText};
pub use needs_action::{Asked, asked, considered, noticed};
pub use orders::{Mention, Orders, OrdersError, first_lines};
pub use outcome::{
    InviteIdentity, InviteUid, Layer, MarkedBy, MarkerCandidate, MarkerKind, Outcome, Reason,
    ReasonKind, RuleName, SourceName, Span,
};
pub use pipeline::{
    ModelLayer, NeedsAction, Unavailable, at_body, at_body_with, at_filing, at_filing_with,
};
pub use rules::Rules;
pub use senders::{Kept, Sender, Senders, SendersError};
pub use tally::Tally;
