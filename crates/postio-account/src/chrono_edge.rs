//! imap-types carries its dates as chrono values, and mail dates keep chrono's lenient RFC 2822
//! reading, so this crate meets chrono here and nowhere else (#2145).

use chrono::{DateTime, FixedOffset, Utc};
use jiff::Timestamp;

pub(crate) fn from_chrono<Tz: chrono::TimeZone>(at: &DateTime<Tz>) -> Timestamp {
    let nanos =
        i128::from(at.timestamp()) * 1_000_000_000 + i128::from(at.timestamp_subsec_nanos());
    Timestamp::from_nanosecond(nanos).unwrap_or(if nanos < 0 {
        Timestamp::MIN
    } else {
        Timestamp::MAX
    })
}

/// Whole seconds in UTC: IMAP carries no fraction.
pub(crate) fn to_wire(at: Timestamp) -> DateTime<FixedOffset> {
    DateTime::<Utc>::from_timestamp(at.as_second(), 0)
        .expect("every jiff instant is inside chrono's range")
        .fixed_offset()
}

pub fn parse_rfc2822(text: &str) -> Option<Timestamp> {
    DateTime::parse_from_rfc2822(text.trim())
        .ok()
        .map(|at| from_chrono(&at))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_date_header_reads_as_its_instant() {
        let at = parse_rfc2822(" Tue, 1 Jul 2003 10:52:37 +0200 ").expect("a date");
        assert_eq!(at, "2003-07-01T08:52:37Z".parse::<Timestamp>().unwrap());
    }

    #[test]
    fn the_wire_drops_the_fraction_and_keeps_the_instant() {
        let at: Timestamp = "2026-08-23T12:00:00.750Z".parse().unwrap();
        assert_eq!(to_wire(at).to_rfc3339(), "2026-08-23T12:00:00+00:00");
        assert_eq!(
            from_chrono(&to_wire(at)),
            at - jiff::SignedDuration::from_millis(750)
        );
    }

    #[test]
    fn an_instant_before_the_epoch_keeps_its_fraction() {
        let at = DateTime::<Utc>::from_timestamp(-1, 250_000_000).unwrap();
        assert_eq!(from_chrono(&at), Timestamp::new(-1, 250_000_000).unwrap());
    }
}
