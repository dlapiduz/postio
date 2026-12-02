use postio_config::paths::Platform;
use postio_focus::{Effect, FocusController, Input, Intent, Policy};

fn at(hour: i8, minute: i8, zone: jiff::tz::TimeZone) -> jiff::ZonedDateTime {
    jiff::civil::datetime(2026, 9, 29, hour, minute, 0, 0)
        .to_zoned_datetime(zone)
        .unwrap()
}

fn plus(hours: i8) -> jiff::tz::TimeZone {
    jiff::tz::TimeZone::fixed(jiff::tz::offset(hours))
}

fn times_changed(effects: &[Effect]) -> usize {
    effects
        .iter()
        .filter(|effect| matches!(effect, Effect::Show(Intent::TimesChanged)))
        .count()
}

fn ticked() -> FocusController {
    let mut focus = FocusController::new(Policy::for_platform(Platform::Apple));
    let first = focus.handle(Input::ClockTick(at(23, 59, plus(2))));
    assert_eq!(
        times_changed(&first),
        0,
        "the first tick only records what was drawn"
    );
    focus
}

#[test]
fn a_zone_change_redraws_the_times_once() {
    let mut focus = ticked();
    let moved = at(23, 59, plus(2)).with_time_zone(plus(-5));
    assert_eq!(
        times_changed(&focus.handle(Input::ClockTick(moved.clone()))),
        1
    );
    assert_eq!(
        times_changed(&focus.handle(Input::ClockTick(moved))),
        0,
        "drawn in the new zone already"
    );
}

#[test]
fn the_local_day_rolling_over_redraws_the_times() {
    let mut focus = ticked();
    let midnight = at(23, 59, plus(2))
        .checked_add(jiff::SignedDuration::from_mins(2))
        .unwrap();
    assert_eq!(times_changed(&focus.handle(Input::ClockTick(midnight))), 1);
}

#[test]
fn a_tick_inside_the_same_day_and_zone_does_nothing() {
    let mut focus = FocusController::new(Policy::for_platform(Platform::Apple));
    let effects: Vec<Effect> = (0..60)
        .flat_map(|minute| focus.handle(Input::ClockTick(at(9, minute, plus(2)))))
        .collect();
    assert!(effects.is_empty(), "{effects:?}");
}

#[test]
fn the_platform_clock_changing_redraws_the_times_in_it_once() {
    use postio_ui::times::HourCycle;
    let mut focus = FocusController::new(Policy::for_platform(Platform::Apple));
    let now = at(23, 0, plus(0));
    let sent = at(21, 41, plus(0)).timestamp();
    assert_eq!(postio_ui::row::timestamp(sent, now.clone()), "21:41");

    let effects = focus.handle(Input::HourCycle(HourCycle::Twelve));
    assert_eq!(times_changed(&effects), 1);
    assert_eq!(postio_ui::row::timestamp(sent, now.clone()), "9:41 PM");
    assert_eq!(
        times_changed(&focus.handle(Input::HourCycle(HourCycle::Twelve))),
        0,
        "drawn in that clock already"
    );

    assert_eq!(
        times_changed(&focus.handle(Input::HourCycle(HourCycle::TwentyFour))),
        1
    );
    assert_eq!(postio_ui::row::timestamp(sent, now), "21:41");
}

#[test]
fn a_reminder_says_its_time_on_the_platform_s_clock() {
    use postio_ui::times::HourCycle;
    let mut focus = FocusController::new(Policy::for_platform(Platform::Apple));
    let starts = at(21, 30, plus(0)).timestamp();
    let said = || postio_ui::notify::reminder(7, "Standup", starts, starts, true, &plus(0)).body;
    assert!(said().ends_with("at 21:30"), "{}", said());
    let _ = focus.handle(Input::HourCycle(HourCycle::Twelve));
    assert!(said().ends_with("at 9:30 PM"), "{}", said());
    let _ = focus.handle(Input::HourCycle(HourCycle::TwentyFour));
}
