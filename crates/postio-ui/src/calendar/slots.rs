use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

const STEP: SignedDuration = SignedDuration::from_mins(30);
const DAYS_AHEAD: i64 = 14;

pub fn free_slots(
    busy: &[(Timestamp, Timestamp)],
    length: SignedDuration,
    after: Timestamp,
    work_hours: (i8, i8),
    zone: &TimeZone,
    count: usize,
) -> Vec<Timestamp> {
    let mut found = Vec::new();
    let first = after.to_zoned_datetime(zone.clone());
    for offset in 0..DAYS_AHEAD {
        let Ok(day) = first.date().checked_add(jiff::Span::new().days(offset)) else {
            break;
        };
        if matches!(
            day.weekday(),
            jiff::civil::Weekday::Saturday | jiff::civil::Weekday::Sunday
        ) {
            continue;
        }
        let (Ok(open), Ok(close)) = (
            day.at(work_hours.0, 0, 0, 0)
                .to_zoned_datetime(zone.clone()),
            day.at(work_hours.1, 0, 0, 0)
                .to_zoned_datetime(zone.clone()),
        ) else {
            continue;
        };
        let mut start = open.timestamp();
        while start < after {
            start += STEP;
        }
        while start + length <= close.timestamp() {
            let end = start + length;
            if busy.iter().all(|(from, to)| end <= *from || start >= *to) {
                found.push(start);
                if found.len() == count {
                    return found;
                }
                start = end;
                continue;
            }
            start += STEP;
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::free_slots;
    use jiff::SignedDuration;
    use jiff::tz::TimeZone;

    fn at(day: i8, hour: i8, minute: i8) -> jiff::Timestamp {
        jiff::civil::date(2026, 6, day)
            .at(hour, minute, 0, 0)
            .to_zoned_datetime(TimeZone::UTC)
            .unwrap()
            .timestamp()
    }

    #[test]
    fn the_next_free_half_hours_in_working_hours_skip_what_is_busy_and_the_weekend() {
        let busy = [(at(5, 9, 0), at(5, 12, 0)), (at(5, 12, 30), at(5, 18, 0))];
        let slots = free_slots(
            &busy,
            SignedDuration::from_mins(45),
            at(5, 8, 10),
            (9, 18),
            &TimeZone::UTC,
            2,
        );
        assert_eq!(
            slots,
            [at(8, 9, 0), at(8, 9, 45)],
            "Friday's half-hour gap is too short for 45 minutes, so Monday, back to back"
        );
    }

    #[test]
    fn a_slot_starts_no_earlier_than_now_on_a_half_hour() {
        let slots = free_slots(
            &[],
            SignedDuration::from_mins(30),
            at(2, 14, 10),
            (9, 18),
            &TimeZone::UTC,
            1,
        );
        assert_eq!(slots, [at(2, 14, 30)]);
    }
}
