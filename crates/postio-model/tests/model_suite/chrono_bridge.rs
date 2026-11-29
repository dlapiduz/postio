use chrono::{Datelike, Local, NaiveDate, TimeDelta, TimeZone, Utc};
use jiff::{SignedDuration, Timestamp, civil};
use postio_model::chrono_bridge as bridge;

#[test]
fn an_instant_crosses_both_ways_to_the_nanosecond() {
    let at = Utc.timestamp_opt(1_780_390_800, 123_456_789).unwrap();
    let ts = bridge::to_timestamp(at);
    assert_eq!(ts, Timestamp::new(1_780_390_800, 123_456_789).unwrap());
    assert_eq!(bridge::from_timestamp(ts), at);
}

#[test]
fn an_instant_before_the_epoch_keeps_its_sign() {
    let at = Utc.timestamp_opt(-86_401, 500_000_000).unwrap();
    assert_eq!(bridge::from_timestamp(bridge::to_timestamp(at)), at);
}

#[test]
fn an_instant_past_jiffs_range_clamps_instead_of_panicking() {
    let far = NaiveDate::from_ymd_opt(20_000, 1, 1)
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc();
    assert_eq!(bridge::to_timestamp(far), Timestamp::MAX);
    let early = NaiveDate::from_ymd_opt(-20_000, 1, 1)
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc();
    assert_eq!(bridge::to_timestamp(early), Timestamp::MIN);
}

#[test]
fn civil_dates_times_and_datetimes_cross_both_ways() {
    let date = NaiveDate::from_ymd_opt(2026, 2, 28).unwrap();
    assert_eq!(bridge::to_date(date), civil::date(2026, 2, 28));
    assert_eq!(bridge::from_date(civil::date(2026, 2, 28)), date);

    let time = chrono::NaiveTime::from_hms_nano_opt(23, 59, 58, 7).unwrap();
    assert_eq!(bridge::to_time(time), civil::time(23, 59, 58, 7));
    assert_eq!(bridge::from_time(civil::time(23, 59, 58, 7)), time);

    let both = date.and_time(time);
    assert_eq!(
        bridge::to_datetime(both),
        civil::date(2026, 2, 28).at(23, 59, 58, 7)
    );
    assert_eq!(bridge::from_datetime(bridge::to_datetime(both)), both);
}

#[test]
fn a_date_past_jiffs_range_clamps() {
    let far = NaiveDate::from_ymd_opt(20_000, 6, 1).unwrap();
    assert_eq!(bridge::to_date(far), civil::Date::MAX);
}

#[test]
fn durations_cross_both_ways_and_clamp_at_chronos_edge() {
    let gap = TimeDelta::days(30) + TimeDelta::nanoseconds(-3);
    assert_eq!(
        bridge::to_duration(gap),
        SignedDuration::from_hours(720) - SignedDuration::from_nanos(3)
    );
    assert_eq!(bridge::from_duration(bridge::to_duration(gap)), gap);
    assert_eq!(
        bridge::to_duration(TimeDelta::seconds(-90)),
        SignedDuration::from_secs(-90)
    );
    assert_eq!(bridge::from_duration(SignedDuration::MAX), TimeDelta::MAX);
    assert_eq!(bridge::from_duration(SignedDuration::MIN), TimeDelta::MIN);
}

#[test]
fn a_local_time_keeps_its_instant_and_reads_in_the_system_zone() {
    let local = Local.timestamp_opt(1_780_390_800, 0).unwrap();
    let zoned = bridge::to_system_zoned(local);
    assert_eq!(
        zoned.timestamp(),
        Timestamp::from_second(1_780_390_800).unwrap()
    );
    assert_eq!(zoned.time_zone(), &jiff::tz::TimeZone::system());
    assert_eq!(bridge::from_zoned(&zoned), local);
}

#[test]
fn every_weekday_maps_to_its_namesake() {
    let monday = NaiveDate::from_ymd_opt(2026, 11, 30).unwrap();
    for offset in 0..7 {
        let day = monday + TimeDelta::days(offset);
        let jiff_day = bridge::to_weekday(day.weekday());
        assert_eq!(jiff_day, bridge::to_date(day).weekday(), "{day}");
        assert_eq!(bridge::from_weekday(jiff_day), day.weekday());
    }
}

#[test]
fn a_leap_second_folds_into_the_59th_since_jiff_has_none() {
    let leap = chrono::NaiveTime::from_hms_nano_opt(23, 59, 59, 1_500_000_000).unwrap();
    assert_eq!(bridge::to_time(leap), civil::time(23, 59, 59, 999_999_999));
}
