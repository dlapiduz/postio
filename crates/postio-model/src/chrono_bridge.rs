use chrono::{
    DateTime, Datelike, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta, Timelike, Utc,
};
use jiff::{SignedDuration, Timestamp, ZonedDateTime, civil, tz::TimeZone};

pub fn to_timestamp(at: DateTime<Utc>) -> Timestamp {
    Timestamp::new(at.timestamp(), at.timestamp_subsec_nanos() as i32).unwrap_or(
        if at.timestamp() < 0 {
            Timestamp::MIN
        } else {
            Timestamp::MAX
        },
    )
}

pub fn from_timestamp(at: Timestamp) -> DateTime<Utc> {
    let nanos = at.as_nanosecond();
    DateTime::from_timestamp(
        nanos.div_euclid(1_000_000_000) as i64,
        nanos.rem_euclid(1_000_000_000) as u32,
    )
    .expect("every jiff instant is inside chrono's range")
}

pub fn to_date(date: NaiveDate) -> civil::Date {
    match i16::try_from(date.year()) {
        Ok(year) if (-9999..=9999).contains(&year) => {
            civil::date(year, date.month() as i8, date.day() as i8)
        }
        _ if date.year() < 0 => civil::Date::MIN,
        _ => civil::Date::MAX,
    }
}

pub fn from_date(date: civil::Date) -> NaiveDate {
    NaiveDate::from_ymd_opt(
        i32::from(date.year()),
        date.month() as u32,
        date.day() as u32,
    )
    .expect("every jiff date is inside chrono's range")
}

pub fn to_time(time: NaiveTime) -> civil::Time {
    let nanos = time.nanosecond().min(999_999_999);
    civil::time(
        time.hour() as i8,
        time.minute() as i8,
        time.second() as i8,
        nanos as i32,
    )
}

pub fn from_time(time: civil::Time) -> NaiveTime {
    NaiveTime::from_hms_nano_opt(
        time.hour() as u32,
        time.minute() as u32,
        time.second() as u32,
        time.subsec_nanosecond() as u32,
    )
    .expect("every jiff time is a valid chrono time")
}

pub fn to_datetime(at: NaiveDateTime) -> civil::DateTime {
    match to_date(at.date()) {
        civil::Date::MIN if at.date().year() < -9999 => civil::DateTime::MIN,
        civil::Date::MAX if at.date().year() > 9999 => civil::DateTime::MAX,
        date => date.to_datetime(to_time(at.time())),
    }
}

pub fn from_datetime(at: civil::DateTime) -> NaiveDateTime {
    from_date(at.date()).and_time(from_time(at.time()))
}

pub fn to_duration(gap: TimeDelta) -> SignedDuration {
    SignedDuration::new(gap.num_seconds(), gap.subsec_nanos())
}

pub fn from_duration(gap: SignedDuration) -> TimeDelta {
    TimeDelta::new(gap.as_secs(), 0)
        .and_then(|secs| secs.checked_add(&TimeDelta::nanoseconds(i64::from(gap.subsec_nanos()))))
        .unwrap_or(if gap.is_negative() {
            TimeDelta::MIN
        } else {
            TimeDelta::MAX
        })
}

pub fn to_system_zoned(at: DateTime<Local>) -> ZonedDateTime {
    to_timestamp(at.with_timezone(&Utc)).to_zoned_datetime(TimeZone::system())
}

pub fn from_zoned(at: &ZonedDateTime) -> DateTime<Local> {
    from_timestamp(at.timestamp()).with_timezone(&Local)
}

pub fn to_weekday(day: chrono::Weekday) -> civil::Weekday {
    civil::Weekday::from_monday_one_offset(day.number_from_monday() as i8)
        .expect("chrono numbers weekdays 1..=7 from Monday")
}

pub fn from_weekday(day: civil::Weekday) -> chrono::Weekday {
    chrono::Weekday::try_from(day.to_monday_zero_offset() as u8)
        .expect("jiff numbers weekdays 0..=6 from Monday")
}
