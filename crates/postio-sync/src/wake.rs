use std::time::Duration;

use jiff::Timestamp;

#[derive(Debug, Clone)]
pub struct WakeSettle {
    quiet: Duration,
    due: Option<Timestamp>,
}

impl WakeSettle {
    pub fn new(quiet: Duration) -> Self {
        Self { quiet, due: None }
    }

    pub fn woke(&mut self, now: Timestamp) {
        self.due = Some(now + self.quiet_span());
    }
    pub fn network_changed(&mut self, now: Timestamp) {
        if self.due.is_some() {
            self.woke(now);
        }
    }
    pub fn due(&self) -> Option<Timestamp> {
        self.due
    }
    pub fn take(&mut self, now: Timestamp) -> bool {
        match self.due {
            Some(due) if due <= now => {
                self.due = None;
                true
            }
            _ => false,
        }
    }

    fn quiet_span(&self) -> jiff::SignedDuration {
        jiff::SignedDuration::try_from(self.quiet).unwrap_or(jiff::SignedDuration::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: i64) -> Timestamp {
        Timestamp::from_second(1_800_000_000 + seconds).unwrap()
    }

    fn settle() -> WakeSettle {
        WakeSettle::new(Duration::from_secs(2))
    }

    #[test]
    fn a_wake_is_checked_once_after_the_quiet() {
        let mut wake = settle();
        wake.woke(at(0));
        assert!(!wake.take(at(1)), "not before the burst has settled");
        assert!(wake.take(at(2)));
        assert!(!wake.take(at(3)), "one check, not one per look");
    }

    #[test]
    fn a_burst_of_wakes_and_network_changes_is_one_check_after_the_last() {
        let mut wake = settle();
        wake.woke(at(0));
        wake.network_changed(at(1));
        wake.woke(at(2));
        wake.network_changed(at(3));
        assert!(!wake.take(at(4)), "the burst ended at 3");
        assert_eq!(wake.due(), Some(at(5)));
        assert!(wake.take(at(5)));
        assert!(!wake.take(at(9)));
    }

    #[test]
    fn a_network_change_with_no_wake_owes_no_check() {
        let mut wake = settle();
        wake.network_changed(at(0));
        assert_eq!(wake.due(), None);
        assert!(!wake.take(at(10)));
    }
}
