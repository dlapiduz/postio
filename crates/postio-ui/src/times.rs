use std::sync::atomic::{AtomicBool, Ordering};

use jiff::civil::{DateTime, Time};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum HourCycle {
    #[default]
    TwentyFour,
    Twelve,
}

static PLATFORM_CLOCK_IS_TWELVE_HOUR: AtomicBool = AtomicBool::new(false);

pub fn set_hour_cycle(cycle: HourCycle) {
    PLATFORM_CLOCK_IS_TWELVE_HOUR.store(cycle == HourCycle::Twelve, Ordering::Relaxed);
}

pub fn hour_cycle() -> HourCycle {
    if PLATFORM_CLOCK_IS_TWELVE_HOUR.load(Ordering::Relaxed) {
        HourCycle::Twelve
    } else {
        HourCycle::TwentyFour
    }
}

pub fn time(at: Time) -> String {
    time_in(at, hour_cycle())
}

pub fn weekday_time(at: DateTime) -> String {
    format!("{} {}", at.strftime("%a"), time(at.time()))
}

pub fn long_weekday_time(at: DateTime) -> String {
    format!("{} {}", at.strftime("%A"), time(at.time()))
}

pub fn day_time(at: DateTime) -> String {
    format!("{}, {}", at.strftime("%a %-d %b"), time(at.time()))
}

pub fn day_time_year(at: DateTime) -> String {
    format!("{}, {}", at.strftime("%a %-d %b %Y"), time(at.time()))
}

pub fn span(start: Time, end: Time) -> String {
    span_in(start, end, hour_cycle())
}

fn span_in(start: Time, end: Time, cycle: HourCycle) -> String {
    match cycle {
        HourCycle::TwentyFour => {
            format!("{}\u{2013}{}", time_in(start, cycle), time_in(end, cycle))
        }
        HourCycle::Twelve if (start.hour() < 12) == (end.hour() < 12) => {
            format!(
                "{}\u{2013}{}",
                start.strftime("%-I:%M"),
                time_in(end, cycle)
            )
        }
        HourCycle::Twelve => format!("{}\u{2013}{}", time_in(start, cycle), time_in(end, cycle)),
    }
}

pub fn typed_hh_mm(at: Time) -> String {
    at.strftime("%H:%M").to_string()
}

pub fn parse_typed_hh_mm(text: &str) -> Option<Time> {
    Time::strptime("%H:%M", text.trim()).ok()
}

fn time_in(at: Time, cycle: HourCycle) -> String {
    match cycle {
        HourCycle::TwentyFour => at.strftime("%H:%M").to_string(),
        HourCycle::Twelve => at.strftime("%-I:%M %p").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::time;

    #[test]
    fn a_twenty_four_hour_clock_pads_the_hour() {
        assert_eq!(time_in(time(9, 5, 0, 0), HourCycle::TwentyFour), "09:05");
        assert_eq!(time_in(time(21, 41, 0, 0), HourCycle::TwentyFour), "21:41");
    }

    #[test]
    fn a_twelve_hour_clock_says_am_or_pm() {
        assert_eq!(time_in(time(21, 41, 0, 0), HourCycle::Twelve), "9:41 PM");
        assert_eq!(time_in(time(9, 5, 0, 0), HourCycle::Twelve), "9:05 AM");
    }

    #[test]
    fn midnight_and_noon_are_twelve_on_a_twelve_hour_clock() {
        assert_eq!(time_in(time(0, 0, 0, 0), HourCycle::Twelve), "12:00 AM");
        assert_eq!(time_in(time(12, 30, 0, 0), HourCycle::Twelve), "12:30 PM");
    }

    #[test]
    fn a_twelve_hour_span_names_its_half_of_the_day_once_when_it_can() {
        let span = |a, b| span_in(time(a, 0, 0, 0), time(b, 30, 0, 0), HourCycle::Twelve);
        assert_eq!(span(14, 15), "2:00\u{2013}3:30 PM");
        assert_eq!(span(11, 13), "11:00 AM\u{2013}1:30 PM");
    }
}
