//! imap-types builds a date only from chrono, so `to_wire` hands it RFC 3339 text through
//! its serde impl, which parses and validates with chrono's own code.

use imap_types::datetime::DateTime as WireDateTime;
use jiff::Timestamp;
use serde::Deserialize;
use serde::de::IntoDeserializer;
use serde::de::value::Error as TextError;

use crate::backend::{BackendError, BackendResult};

pub(super) fn from_wire(date: &WireDateTime) -> Timestamp {
    Timestamp::from_second(date.as_ref().timestamp()).unwrap_or(Timestamp::MAX)
}

/// IMAP carries whole seconds, so a sub-second timestamp is truncated rather than refused.
pub(super) fn to_wire(at: Timestamp) -> BackendResult<WireDateTime> {
    let text = Timestamp::from_second(at.as_second())
        .expect("a valid instant's whole second is valid")
        .to_string();
    from_text(&text).map_err(|error| BackendError::Protocol {
        reason: format!("{text} is not a date IMAP can carry: {error}"),
    })
}

fn from_text(text: &str) -> Result<WireDateTime, TextError> {
    WireDateTime::deserialize(text.into_deserializer())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().expect("a valid timestamp")
    }

    #[test]
    fn a_sub_second_date_is_truncated_rather_than_refused() {
        let carried = to_wire(at("2026-08-23T12:00:00.750Z")).expect("a carryable date");

        assert_eq!(carried.as_ref().timestamp_subsec_nanos(), 0);
        assert_eq!(from_wire(&carried), at("2026-08-23T12:00:00Z"));
    }

    #[test]
    fn the_wire_carries_the_instant_in_utc() {
        let carried = to_wire(at("2026-08-23T12:00:00Z")).expect("a carryable date");

        assert_eq!(carried.as_ref().to_rfc3339(), "2026-08-23T12:00:00+00:00");
    }

    #[test]
    fn a_date_before_year_zero_is_refused_not_sent() {
        let error = to_wire(at("-000001-06-01T00:00:00Z")).expect_err("IMAP has no such year");

        assert!(
            matches!(&error, BackendError::Protocol { reason } if reason.contains("-000001")),
            "{error:?}"
        );
    }

    #[test]
    fn a_wire_date_past_jiffs_range_reads_as_its_last_instant() {
        let late = from_text("9999-12-31T23:59:59+00:00").expect("IMAP allows year 9999");

        assert_eq!(from_wire(&late), Timestamp::MAX);
    }

    #[test]
    fn a_wire_date_before_the_epoch_keeps_its_instant() {
        let early = from_text("1969-12-31T23:59:59-01:00").expect("a carryable date");

        assert_eq!(from_wire(&early), at("1970-01-01T00:59:59Z"));
    }
}
