//! The wall clock Postio reads, which a harness can `freeze` so storyboard frames are identical.
//! Code that stamps or draws a time asks `now`, not the system clock. Process-wide, because readers
//! share no handle. Lives at the bottom of the graph so model stamps can read it;
//! `postio_ui::clock` re-exports it.

use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use jiff::ZonedDateTime;

fn slot() -> &'static Mutex<Option<ZonedDateTime>> {
    static SLOT: OnceLock<Mutex<Option<ZonedDateTime>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

pub fn now() -> ZonedDateTime {
    slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_else(ZonedDateTime::now)
}

pub fn freeze(at: ZonedDateTime) {
    *slot().lock().unwrap_or_else(|e| e.into_inner()) = Some(at);
    *monotonic().lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
}

/// Monotonic clock for on-screen ages, so they never jump with the wall clock; frozen with `now`.
pub fn instant() -> Instant {
    monotonic()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .unwrap_or_else(Instant::now)
}

fn monotonic() -> &'static Mutex<Option<Instant>> {
    static SLOT: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

/// The freeze is process-wide, so tests that use it take turns.
#[cfg(test)]
pub(crate) static TURN: Mutex<()> = Mutex::new(());

pub fn thaw() {
    *slot().lock().unwrap_or_else(|e| e.into_inner()) = None;
    *monotonic().lock().unwrap_or_else(|e| e.into_inner()) = None;
}

#[cfg(test)]
mod tests {
    use super::TURN;
    use super::*;
    use jiff::{SignedDuration, ZonedDateTime};

    fn at(text: &str) -> ZonedDateTime {
        text.parse::<jiff::civil::DateTime>()
            .unwrap()
            .to_zoned_datetime(jiff::tz::TimeZone::system())
            .unwrap()
    }

    fn skew() -> SignedDuration {
        now()
            .timestamp()
            .duration_since(jiff::Timestamp::now())
            .abs()
    }

    #[test]
    fn unfrozen_it_is_the_system_clock() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        thaw();
        assert!(skew() < SignedDuration::from_secs(1), "skew {:?}", skew());
    }

    #[test]
    fn unfrozen_it_reads_in_the_system_zone() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        thaw();
        assert_eq!(now().time_zone(), &jiff::tz::TimeZone::system());
    }

    #[test]
    fn frozen_it_is_exact_from_any_thread() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let t = at("2026-06-02T09:00:00");
        freeze(t.clone());
        assert_eq!(now(), t);
        assert_eq!(std::thread::spawn(now).join().unwrap(), t);
        thaw();
    }

    #[test]
    fn thawing_restores_the_system_clock() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let t = at("2001-01-01T00:00:00");
        freeze(t.clone());
        assert_eq!(now(), t, "frozen first, or thawing proves nothing");
        thaw();
        assert!(skew() < SignedDuration::from_secs(1));
    }

    #[test]
    fn the_monotonic_clock_stops_with_the_wall_clock() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        freeze(at("2026-06-02T09:00:00"));
        let first = instant();
        while Instant::now() <= first {
            std::hint::spin_loop();
        }
        assert_eq!(instant(), first, "an age on screen would grow while frozen");
        thaw();
        let thawed = instant();
        while Instant::now() <= thawed {
            std::hint::spin_loop();
        }
        assert!(instant() > thawed, "thawed, it runs");
    }
}
