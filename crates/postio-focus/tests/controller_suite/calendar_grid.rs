use std::time::Duration as Wait;

use crate::search_support::{asks, shown};
use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp};
use postio_config::paths::Platform;
use postio_core::CommandId;
use postio_focus::{
    Effect, FocusController, Input, Intent, NoRows, Policy, Reply, Request, Section, SurfaceKind,
    Ticket,
};
use postio_model::calendar::{
    AgendaEntry, CalendarDefault, CalendarMark, EventStatus, RangeOccurrence,
};
use postio_model::ids::{CalendarId, EventId};
use postio_ui::calendar::screen::{CalendarScreen, GridView, day_number};
use postio_ui::keymap::KeyContext;

fn date(m: u32, d: u32) -> Date {
    jiff::civil::date(2026, m as i8, d as i8)
}

fn local(m: u32, d: u32, h: u32, min: u32) -> Timestamp {
    date(m, d)
        .at(h as i8, min as i8, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .expect("a local time")
        .timestamp()
}

fn set_clock(focus: &mut FocusController, m: u32, d: u32, h: u32, min: u32, s: u32) {
    let at = date(m, d)
        .at(h as i8, min as i8, s as i8, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .expect("a local time");
    let _ = focus.handle(Input::Clock(Some(at)));
}

fn mac() -> FocusController {
    let mut focus = FocusController::new(Policy::for_platform(Platform::Apple));
    let _ = focus.handle(Input::Keymap(postio_core::Keymap::resolve_on(
        &postio_config::KeyBindings::default(),
        Platform::Apple,
    )));
    set_clock(&mut focus, 9, 28, 11, 20, 0);
    let _ = focus.handle(Input::CalendarWidth(1440.0));
    focus
}

fn event(id: i64, start: Timestamp, minutes: i64, title: &str) -> RangeOccurrence {
    RangeOccurrence {
        entry: AgendaEntry {
            event: EventId::new(id),
            calendar: CalendarId::new(1),
            calendar_name: "Work".to_owned(),
            colour: Some("#2f7d5b".to_owned()),
            title: title.to_owned(),
            location: String::new(),
            start,
            end: start + SignedDuration::from_mins(minutes),
            all_day: false,
            floating: false,
            recurrence_id: None,
            status: EventStatus::Confirmed,
            my_partstat: None,
            queued: false,
        },
        uid: format!("{id}@example.com"),
        calendars: vec![CalendarMark {
            calendar: CalendarId::new(1),
            name: "Work".to_owned(),
            colour: None,
            writable: true,
        }],
    }
}

fn store() -> Vec<RangeOccurrence> {
    vec![
        event(1, local(9, 28, 9, 0), 15, "Standup"),
        event(2, local(9, 28, 11, 0), 45, "1:1 Ada Moreno"),
        event(3, local(9, 28, 14, 0), 60, "Harbor API review"),
        event(4, local(9, 29, 15, 0), 60, "Vendor call"),
        event(5, local(10, 2, 13, 0), 120, "Quarter close"),
        event(6, local(10, 5, 9, 0), 15, "Standup"),
        event(7, local(10, 15, 19, 0), 150, "Concert"),
    ]
}

fn range_asked(effects: &[Effect]) -> Option<(Ticket, Timestamp, Timestamp, u64)> {
    asks(effects)
        .into_iter()
        .find_map(|(ticket, request)| match request {
            Request::CalendarRange { from, to, stamp } => Some((ticket, from, to, stamp)),
            _ => None,
        })
}

fn answer(focus: &mut FocusController, effects: &[Effect]) -> Vec<Effect> {
    let Some((ticket, from, to, stamp)) = range_asked(effects) else {
        return Vec::new();
    };
    let found = store()
        .into_iter()
        .filter(|found| found.entry.start < to && found.entry.end > from)
        .collect();
    focus.handle_on(
        Input::Reply(
            ticket,
            Reply::CalendarRange {
                stamp,
                answer: Ok(found),
            },
        ),
        &NoRows,
    )
}

fn run(focus: &mut FocusController, command: CommandId) -> Vec<Effect> {
    let asked = focus.handle_on(Input::Command(command), &NoRows);
    let answered = answer(focus, &asked);
    asked.into_iter().chain(answered).collect()
}

fn drawn(effects: &[Effect]) -> Option<CalendarScreen> {
    shown(effects)
        .into_iter()
        .rev()
        .find_map(|intent| match intent {
            Intent::CalendarScreen(screen) => Some(*screen),
            _ => None,
        })
}

fn ringed(screen: &CalendarScreen) -> Option<String> {
    screen
        .columns
        .iter()
        .flat_map(|column| column.cards.iter())
        .find(|card| card.cursor)
        .map(|card| match &card.lines[0] {
            postio_ui::calendar::card::CardLine::Title(title) => title.clone(),
            other => panic!("a card starts with its title, not {other:?}"),
        })
}

fn opened() -> (FocusController, CalendarScreen) {
    let mut focus = mac();
    let screen = drawn(&run(&mut focus, CommandId::GoToCalendar)).expect("drawn");
    (focus, screen)
}

fn sections(effects: &[Effect]) -> Vec<Section> {
    shown(effects)
        .into_iter()
        .filter_map(|intent| match intent {
            Intent::Section(section) => Some(section),
            _ => None,
        })
        .collect()
}

#[test]
fn mod_2_opens_plan_on_today_with_the_ring_on_the_next_event_not_over() {
    let mut focus = mac();
    let asked = focus.handle_on(Input::Command(CommandId::GoToCalendar), &NoRows);
    let (_, from, to, _) = range_asked(&asked).expect("the seven days are read");
    assert_eq!((from, to), (local(9, 28, 0, 0), local(10, 5, 0, 0)));
    assert_eq!(sections(&asked), [Section::Calendar]);
    assert_eq!(focus.key_context(), KeyContext::Calendar);

    let screen = drawn(&answer(&mut focus, &asked)).expect("drawn");
    assert_eq!(screen.view, GridView::Plan);
    assert_eq!(screen.anchor, day_number(date(9, 28)));
    assert_eq!(
        ringed(&screen).as_deref(),
        Some("1:1 Ada Moreno"),
        "Standup at 09:00 is over by 11:20; the 1:1 runs to 11:45"
    );
}

#[test]
fn j_and_k_walk_the_events_in_time_order_across_the_days() {
    let (mut focus, _) = opened();
    let screen = drawn(&run(&mut focus, CommandId::NextMessage)).expect("redrawn");
    assert_eq!(ringed(&screen).as_deref(), Some("Harbor API review"));
    let screen = drawn(&run(&mut focus, CommandId::NextMessage)).expect("redrawn");
    assert_eq!(
        ringed(&screen).as_deref(),
        Some("Vendor call"),
        "on to Tuesday"
    );
    let screen = drawn(&run(&mut focus, CommandId::PrevMessage)).expect("redrawn");
    assert_eq!(ringed(&screen).as_deref(), Some("Harbor API review"));
}

#[test]
fn j_past_the_last_event_shown_moves_the_view_to_the_next_one() {
    let (mut focus, _) = opened();
    let _ = run(&mut focus, CommandId::LastMessage);
    let moved = run(&mut focus, CommandId::NextMessage);
    let screen = drawn(&moved).expect("redrawn");
    assert_eq!(
        screen.anchor,
        day_number(date(9, 29)),
        "Plan moves a day so the next event is in view"
    );
    assert_eq!(ringed(&screen).as_deref(), Some("Standup"));
    assert_eq!(screen.columns[6].day, day_number(date(10, 5)));
}

#[test]
fn h_and_l_move_the_wide_day_and_the_ring_with_it() {
    let (mut focus, _) = opened();
    let screen = drawn(&run(&mut focus, CommandId::CalendarNextDay)).expect("redrawn");
    assert_eq!(screen.anchor, day_number(date(9, 29)));
    assert!(screen.columns[0].wide);
    assert_eq!(screen.subtitle, "Tue 29 Sep and the next 6 days");
    assert_eq!(ringed(&screen).as_deref(), Some("Vendor call"));

    let screen = drawn(&run(&mut focus, CommandId::CalendarPreviousDay)).expect("redrawn");
    assert_eq!(screen.anchor, day_number(date(9, 28)));
}

#[test]
fn brackets_move_a_week_and_dot_comes_back_to_today() {
    let (mut focus, _) = opened();
    let screen = drawn(&run(&mut focus, CommandId::CalendarNext)).expect("redrawn");
    assert_eq!(screen.anchor, day_number(date(10, 5)));
    assert_eq!(ringed(&screen).as_deref(), Some("Standup"));

    let screen = drawn(&run(&mut focus, CommandId::CalendarToday)).expect("redrawn");
    assert_eq!(screen.anchor, day_number(date(9, 28)));
    assert_eq!(ringed(&screen).as_deref(), Some("1:1 Ada Moreno"));
}

#[test]
fn the_digits_switch_views_and_keep_the_date() {
    let (mut focus, _) = opened();
    let _ = run(&mut focus, CommandId::CalendarNextDay);
    let asked = focus.handle_on(Input::Command(CommandId::CalendarWeek), &NoRows);
    let (_, from, to, _) = range_asked(&asked).expect("the week is read");
    assert_eq!((from, to), (local(9, 28, 0, 0), local(10, 5, 0, 0)));
    let screen = drawn(&answer(&mut focus, &asked)).expect("redrawn");
    assert_eq!(screen.view, GridView::Week);
    assert_eq!(screen.title, "Week 40");
    assert_eq!(
        ringed(&screen).as_deref(),
        Some("Vendor call"),
        "the ring stays on what it was on"
    );

    let screen = drawn(&run(&mut focus, CommandId::CalendarDay)).expect("redrawn");
    assert_eq!(screen.view, GridView::Day);
    assert_eq!(screen.columns[0].day, day_number(date(9, 29)));
}

#[test]
fn return_on_an_event_opens_day_on_it_and_escape_goes_back() {
    let (mut focus, _) = opened();
    let _ = run(&mut focus, CommandId::NextMessage);
    let _ = run(&mut focus, CommandId::NextMessage);
    let screen = drawn(&run(&mut focus, CommandId::OpenMessage)).expect("Day");
    assert_eq!(screen.view, GridView::Day);
    assert_eq!(screen.anchor, day_number(date(9, 29)));
    assert_eq!(ringed(&screen).as_deref(), Some("Vendor call"));

    let screen = drawn(&run(&mut focus, CommandId::Back)).expect("back");
    assert_eq!(screen.view, GridView::Plan);
    assert_eq!(screen.anchor, day_number(date(9, 28)));
    assert_eq!(ringed(&screen).as_deref(), Some("Vendor call"));
    assert_eq!(focus.key_context(), KeyContext::Calendar, "still Calendar");
}

#[test]
fn month_s_cursor_is_a_day_that_j_moves_a_week() {
    let (mut focus, _) = opened();
    let asked = focus.handle_on(Input::Command(CommandId::CalendarMonth), &NoRows);
    let (_, from, to, _) = range_asked(&asked).expect("the month's weeks are read");
    assert_eq!((from, to), (local(8, 31, 0, 0), local(10, 5, 0, 0)));
    let screen = drawn(&answer(&mut focus, &asked)).expect("Month");
    assert_eq!(screen.title, "September 2026");

    let screen = drawn(&run(&mut focus, CommandId::NextMessage)).expect("a week on");
    assert_eq!(screen.anchor, day_number(date(10, 5)));
    assert_eq!(screen.title, "October 2026", "the month follows the day");
    let ringed: Vec<i32> = screen
        .month
        .expect("Month")
        .weeks
        .iter()
        .flatten()
        .filter(|cell| cell.cursor)
        .map(|cell| cell.day)
        .collect();
    assert_eq!(ringed, [day_number(date(10, 5))]);

    let screen = drawn(&run(&mut focus, CommandId::CalendarPreviousDay)).expect("a day back");
    assert_eq!(screen.anchor, day_number(date(10, 4)));
    let screen = drawn(&run(&mut focus, CommandId::CalendarNext)).expect("a month on");
    assert_eq!(screen.anchor, day_number(date(11, 4)));
}

#[test]
fn return_in_month_opens_the_day_s_popover_then_the_day() {
    let (mut focus, _) = opened();
    let _ = run(&mut focus, CommandId::CalendarMonth);
    let screen = drawn(&run(&mut focus, CommandId::OpenMessage)).expect("popover");
    let popover = screen.day_popover.expect("the day's popover");
    assert_eq!(popover.title, "Monday 28 September");
    assert_eq!(popover.lines.len(), 3);

    let screen = drawn(&run(&mut focus, CommandId::Back)).expect("closed");
    assert!(screen.day_popover.is_none());
    assert_eq!(screen.view, GridView::Month);

    let _ = run(&mut focus, CommandId::OpenMessage);
    let screen = drawn(&run(&mut focus, CommandId::OpenMessage)).expect("Day");
    assert_eq!(screen.view, GridView::Day);
    assert!(screen.day_popover.is_none());
    let screen = drawn(&run(&mut focus, CommandId::Back)).expect("back to Month");
    assert_eq!(screen.view, GridView::Month);
}

#[test]
fn mod_1_shows_mail_and_mod_2_comes_back_where_calendar_was() {
    let (mut focus, _) = opened();
    let _ = run(&mut focus, CommandId::CalendarWeek);
    let _ = run(&mut focus, CommandId::CalendarNext);

    let mail = run(&mut focus, CommandId::GoToMail);
    assert!(shown(&mail).contains(&Intent::CloseSurface(SurfaceKind::Calendar)));
    assert_eq!(sections(&mail), [Section::Mail]);
    assert_eq!(focus.key_context(), KeyContext::List);

    let back = run(&mut focus, CommandId::GoToCalendar);
    let screen = drawn(&back).expect("drawn");
    assert_eq!(screen.view, GridView::Week);
    assert_eq!(screen.anchor, day_number(date(10, 5)));
    assert_eq!(ringed(&screen).as_deref(), Some("Standup"));
}

#[test]
fn escape_at_calendar_s_root_shows_mail_and_keeps_calendar_s_place() {
    let (mut focus, _) = opened();
    let _ = run(&mut focus, CommandId::CalendarNextDay);
    let mail = run(&mut focus, CommandId::Back);
    assert!(shown(&mail).contains(&Intent::CloseSurface(SurfaceKind::Calendar)));
    assert_eq!(sections(&mail), [Section::Mail]);
    let screen = drawn(&run(&mut focus, CommandId::GoToCalendar)).expect("drawn");
    assert_eq!(screen.anchor, day_number(date(9, 29)));
}

#[test]
fn mod_1_in_mail_changes_nothing() {
    let mut focus = mac();
    let effects = focus.handle_on(Input::Command(CommandId::GoToMail), &NoRows);
    assert!(shown(&effects).is_empty(), "{effects:?}");
}

#[test]
fn the_now_line_moves_on_a_minute_tick_from_the_controller_s_clock() {
    let mut focus = mac();
    set_clock(&mut focus, 9, 28, 11, 20, 30);
    let effects = run(&mut focus, CommandId::GoToCalendar);
    let ticks: Vec<(u64, Wait)> = effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Timer { token, after } => Some((*token, *after)),
            _ => None,
        })
        .collect();
    assert_eq!(ticks.len(), 1, "one tick armed: {ticks:?}");
    let (token, after) = ticks[0];
    assert_eq!(after, Wait::from_secs(30), "the next minute's start");
    assert_eq!(drawn(&effects).unwrap().now.unwrap().label, "11:20");

    set_clock(&mut focus, 9, 28, 11, 21, 0);
    let ticked = focus.handle_on(Input::Timer(token), &NoRows);
    assert_eq!(drawn(&ticked).expect("redrawn").now.unwrap().label, "11:21");
    assert!(
        ticked.iter().any(
            |effect| matches!(effect, Effect::Timer { after, .. } if *after == Wait::from_secs(60))
        ),
        "and armed again: {ticked:?}"
    );

    let _ = run(&mut focus, CommandId::GoToMail);
    let quiet = focus.handle_on(Input::Timer(token), &NoRows);
    assert!(drawn(&quiet).is_none(), "nothing to draw under Mail");
    assert!(
        !quiet
            .iter()
            .any(|effect| matches!(effect, Effect::Timer { .. })),
        "and nothing armed"
    );
}

#[test]
fn a_new_width_lays_the_grid_out_again() {
    let (mut focus, screen) = opened();
    assert_eq!(screen.columns[0].w, 380.0);
    let narrow = focus.handle_on(Input::CalendarWidth(900.0), &NoRows);
    let screen = drawn(&narrow).expect("relaid");
    assert!(screen.columns[0].w < 380.0);
    assert!(range_asked(&narrow).is_none(), "nothing is read again");
}

#[test]
fn a_change_in_the_store_reads_the_range_again_and_keeps_the_ring() {
    let (mut focus, _) = opened();
    let _ = run(&mut focus, CommandId::NextMessage);
    let asked = focus.handle_on(Input::Event(postio_core::Event::CalendarChanged), &NoRows);
    let (_, from, to, _) = range_asked(&asked).expect("read again");
    assert_eq!((from, to), (local(9, 28, 0, 0), local(10, 5, 0, 0)));
    let screen = drawn(&answer(&mut focus, &asked)).expect("redrawn");
    assert_eq!(ringed(&screen).as_deref(), Some("Harbor API review"));
}

#[test]
fn an_answer_for_a_range_left_behind_is_not_drawn() {
    let (mut focus, _) = opened();
    let first = focus.handle_on(Input::Command(CommandId::CalendarNext), &NoRows);
    let _ = run(&mut focus, CommandId::CalendarNext);
    let stale = answer(&mut focus, &first);
    assert!(drawn(&stale).is_none(), "{stale:?}");
}

#[test]
fn a_click_on_a_card_rings_it() {
    let (mut focus, screen) = opened();
    let vendor = screen.columns[1].cards[0].id.clone();
    let clicked = focus.handle_on(Input::CalendarPick(vendor), &NoRows);
    assert_eq!(
        ringed(&drawn(&clicked).expect("redrawn")).as_deref(),
        Some("Vendor call")
    );
}

#[test]
fn the_terminal_still_opens_agenda_on_g_e() {
    let mut policy = Policy::for_platform(Platform::Freedesktop);
    policy.caps.calendar_grids = false;
    let mut focus = FocusController::new(policy);
    let asked = focus.handle_on(Input::Command(CommandId::GoToCalendar), &NoRows);
    assert!(range_asked(&asked).is_none());
    assert!(
        asks(&asked)
            .iter()
            .any(|(_, request)| matches!(request, Request::AgendaPage { .. }))
    );
}

#[test]
fn popped_out_the_main_window_is_on_mail_until_calendar_comes_back() {
    let (mut focus, _) = opened();
    let out = run(&mut focus, CommandId::PopOut);
    assert_eq!(sections(&out), [Section::Mail]);
    assert_eq!(focus.section(), Section::Mail);
    assert_eq!(focus.key_context(), KeyContext::CalendarWindow);
    let back = run(&mut focus, CommandId::PopIn);
    assert_eq!(sections(&back), [Section::Calendar]);
    assert_eq!(focus.section(), Section::Calendar);
}

#[test]
fn gtk_opens_the_grids_on_g_e() {
    let mut focus = FocusController::new(Policy::for_platform(Platform::Freedesktop));
    let asked = focus.handle_on(Input::Command(CommandId::GoToCalendar), &NoRows);
    assert!(range_asked(&asked).is_some());
    assert_eq!(focus.section(), Section::Calendar);
}

fn gtk() -> FocusController {
    let mut focus = FocusController::new(Policy::for_platform(Platform::Freedesktop));
    let _ = focus.handle(Input::Keymap(postio_core::Keymap::resolve_on(
        &postio_config::KeyBindings::default(),
        Platform::Freedesktop,
    )));
    set_clock(&mut focus, 9, 28, 11, 20, 0);
    let _ = focus.handle(Input::CalendarWidth(1440.0));
    let opened = run(&mut focus, CommandId::GoToCalendar);
    assert_eq!(
        drawn(&opened).as_ref().and_then(ringed).as_deref(),
        Some("1:1 Ada Moreno")
    );
    focus
}

fn posted(effects: &[Effect]) -> Vec<postio_core::Command> {
    asks(effects)
        .into_iter()
        .filter_map(|(_, request)| match request {
            Request::Post(command) => Some(command),
            _ => None,
        })
        .collect()
}

fn editor_shown(effects: &[Effect]) -> Option<bool> {
    shown(effects)
        .into_iter()
        .rev()
        .find_map(|intent| match intent {
            Intent::Calendar(view) => Some(view.editor.is_some()),
            _ => None,
        })
}

#[test]
fn hash_on_gtk_s_grid_deletes_the_ringed_event() {
    let mut focus = gtk();
    let effects = focus.handle_on(Input::Command(CommandId::Delete), &NoRows);
    let [postio_core::Command::DeleteEvent { event, scope: None }] = &posted(&effects)[..] else {
        panic!("one delete of the ringed event, got {:?}", posted(&effects));
    };
    assert_eq!(event.occurrence.event, EventId::new(2));
}

#[test]
fn v_on_gtk_s_grid_moves_the_ringed_event() {
    let mut focus = gtk();
    let opened = focus.handle_on(Input::Command(CommandId::MoveEvent), &NoRows);
    assert_eq!(editor_shown(&opened), Some(true));
}

#[test]
fn a_deleted_ring_moves_to_the_next_event_when_the_range_is_read_again() {
    let mut focus = gtk();
    let _ = focus.handle_on(Input::Command(CommandId::Delete), &NoRows);
    let asked = focus.handle_on(Input::Event(postio_core::Event::CalendarChanged), &NoRows);
    let (ticket, _, _, stamp) = range_asked(&asked).expect("the range is read again");
    let found = store()
        .into_iter()
        .filter(|found| found.entry.event != EventId::new(2))
        .collect();
    let drawn_again = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::CalendarRange {
                stamp,
                answer: Ok(found),
            },
        ),
        &NoRows,
    );
    assert_eq!(
        drawn(&drawn_again).as_ref().and_then(ringed).as_deref(),
        Some("Harbor API review"),
        "the ring goes to the event after the deleted one"
    );
}

#[test]
fn a_week_on_rings_that_week_s_first_event_even_when_its_first_day_is_empty() {
    let mut focus = mac();
    set_clock(&mut focus, 9, 29, 16, 30, 0);
    let _ = run(&mut focus, CommandId::GoToCalendar);
    let _ = run(&mut focus, CommandId::CalendarWeek);
    let later = run(&mut focus, CommandId::CalendarNext);
    assert_eq!(
        drawn(&later).as_ref().and_then(ringed).as_deref(),
        Some("Standup"),
        "a week on from Tuesday is Tuesday 6 October, which is empty; the week's \
         first event, Monday's Standup, is rung"
    );
}

#[test]
fn a_week_back_rings_the_week_s_first_event_not_the_first_after_the_weekday() {
    let mut focus = mac();
    set_clock(&mut focus, 10, 7, 12, 0, 0);
    let _ = run(&mut focus, CommandId::GoToCalendar);
    let _ = run(&mut focus, CommandId::CalendarWeek);
    let earlier = run(&mut focus, CommandId::CalendarPrevious);
    assert_eq!(
        drawn(&earlier).as_ref().and_then(ringed).as_deref(),
        Some("Standup"),
        "the week of 28 September starts with Monday's Standup, before Wednesday"
    );
}

fn calendars_asked(effects: &[Effect]) -> Option<(Ticket, u64)> {
    asks(effects)
        .into_iter()
        .find_map(|(ticket, request)| match request {
            Request::Calendars { stamp } => Some((ticket, stamp)),
            _ => None,
        })
}

fn calendar_list() -> Vec<postio_model::calendar::Calendar> {
    [(1, "On this computer"), (2, "Work"), (3, "Personal")]
        .into_iter()
        .map(|(id, name)| postio_model::calendar::Calendar {
            id: CalendarId::new(id),
            account: None,
            href: None,
            name: name.to_owned(),
            colour: None,
            writable: true,
            shown: true,
            schedules: false,
            default_alarm_minutes: None,
            default_for: None,
        })
        .collect()
}

fn quick_shown(effects: &[Effect]) -> Option<Option<postio_ui::calendar::quick_add::QuickAddView>> {
    shown(effects)
        .into_iter()
        .rev()
        .find_map(|intent| match intent {
            Intent::Calendar(view) => Some(view.quick.clone()),
            _ => None,
        })
}

fn quick_opened(focus: &mut FocusController) -> Vec<Effect> {
    let opened = focus.handle_on(Input::Command(CommandId::NewEvent), &NoRows);
    let (ticket, stamp) = calendars_asked(&opened).expect("quick add reads the calendars");
    let answered = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Calendars {
                stamp,
                answer: Ok((calendar_list(), Vec::new())),
            },
        ),
        &NoRows,
    );
    opened.into_iter().chain(answered).collect()
}

fn calendar_row(view: &postio_ui::calendar::quick_add::QuickAddView) -> String {
    view.rows
        .iter()
        .find(|row| row.label == "Calendar")
        .map(|row| row.value.clone())
        .unwrap_or_default()
}

#[test]
fn c_on_gtk_s_grid_opens_quick_add_and_return_saves_what_was_typed_to_its_calendar() {
    let mut focus = gtk();
    let opened = quick_opened(&mut focus);
    assert!(
        quick_shown(&opened).flatten().is_some(),
        "c opens quick add, not the editor"
    );
    assert_eq!(editor_shown(&opened), Some(false));
    let typed = focus.handle_on(
        Input::QuickAddTyped("Dentist tomorrow 3pm".to_owned()),
        &NoRows,
    );
    let view = quick_shown(&typed).flatten().expect("still open");
    assert_eq!(calendar_row(&view), "On this computer");
    let tabbed = focus.handle_on(Input::QuickAddNextCalendar, &NoRows);
    assert_eq!(
        calendar_row(&quick_shown(&tabbed).flatten().unwrap()),
        "Work",
        "Tab moves to the next calendar"
    );
    let saved = focus.handle_on(Input::Command(CommandId::SaveEvent), &NoRows);
    let [
        postio_core::Command::SaveEvent {
            event: None,
            calendar: Some(calendar),
            fields: Some(fields),
            scope: None,
        },
    ] = &posted(&saved)[..]
    else {
        panic!("one new event, got {:?}", posted(&saved));
    };
    assert_eq!(*calendar, CalendarId::new(2));
    assert_eq!(fields.title, "Dentist");
    assert_eq!(quick_shown(&saved), Some(None), "the card closes");
}

#[test]
fn escape_closes_quick_add_and_writes_nothing() {
    let mut focus = gtk();
    let _ = quick_opened(&mut focus);
    let _ = focus.handle_on(Input::QuickAddTyped("Not kept".to_owned()), &NoRows);
    let closed = focus.handle_on(Input::Command(CommandId::Back), &NoRows);
    assert!(posted(&closed).is_empty());
    assert_eq!(quick_shown(&closed), Some(None));
    assert_eq!(
        focus.section(),
        Section::Calendar,
        "Escape closes the card, not Calendar"
    );
}

#[test]
fn return_on_an_empty_line_writes_nothing_and_keeps_the_card() {
    let mut focus = gtk();
    let _ = quick_opened(&mut focus);
    let saved = focus.handle_on(Input::Command(CommandId::SaveEvent), &NoRows);
    assert!(posted(&saved).is_empty());
    assert!(quick_shown(&saved).flatten().is_some());
}

fn shown_asked(effects: &[Effect]) -> Vec<(Ticket, CalendarId, bool)> {
    asks(effects)
        .into_iter()
        .filter_map(|(ticket, request)| match request {
            Request::SetCalendarShown { calendar, shown } => Some((ticket, calendar, shown)),
            _ => None,
        })
        .collect()
}

fn popover_opened(focus: &mut FocusController) -> Vec<Effect> {
    let opened = focus.handle_on(Input::Command(CommandId::CalendarsPopover), &NoRows);
    let (ticket, stamp) = calendars_asked(&opened).expect("the popover reads the calendars");
    let mut list = calendar_list();
    list[2].shown = false;
    let answered = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Calendars {
                stamp,
                answer: Ok((list, Vec::new())),
            },
        ),
        &NoRows,
    );
    opened.into_iter().chain(answered).collect()
}

#[test]
fn shift_c_opens_the_calendars_popover_and_its_digits_show_or_hide_a_calendar() {
    let mut focus = gtk();
    let opened = popover_opened(&mut focus);
    let screen = drawn(&opened).expect("the grid is drawn again");
    let popover = screen.popover.expect("C opens the popover");
    assert_eq!(popover.title, "Calendars 2 of 3");
    assert_eq!(screen.calendars.as_deref(), Some("Calendars 2 of 3"));
    assert_eq!(focus.key_context(), KeyContext::CalendarsPopover);

    let toggled = focus.handle_on(Input::Command(CommandId::ToggleCalendar2), &NoRows);
    let [(ticket, calendar, shown)] = shown_asked(&toggled)[..] else {
        panic!("one write, got {:?}", shown_asked(&toggled));
    };
    assert_eq!(
        (calendar, shown),
        (CalendarId::new(2), false),
        "2 hides Work"
    );
    let mut list = calendar_list();
    list[1].shown = false;
    list[2].shown = false;
    let answered = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Calendars {
                stamp: 0,
                answer: Ok((list, Vec::new())),
            },
        ),
        &NoRows,
    );
    assert!(
        range_asked(&answered).is_some(),
        "the grid reads its range again without that calendar"
    );
    assert_eq!(
        drawn(&answered)
            .and_then(|screen| screen.calendars)
            .as_deref(),
        Some("Calendars 1 of 3")
    );

    let closed = focus.handle_on(Input::Command(CommandId::Back), &NoRows);
    assert!(drawn(&closed).is_some_and(|screen| screen.popover.is_none()));
    assert_eq!(focus.key_context(), KeyContext::Calendar);
    assert_eq!(
        focus.section(),
        Section::Calendar,
        "Escape closes only the popover"
    );
}

#[test]
fn zero_in_the_popover_shows_every_hidden_calendar() {
    let mut focus = gtk();
    let _ = popover_opened(&mut focus);
    let all = focus.handle_on(Input::Command(CommandId::ShowAllCalendars), &NoRows);
    assert_eq!(
        shown_asked(&all)
            .into_iter()
            .map(|(_, calendar, shown)| (calendar, shown))
            .collect::<Vec<_>>(),
        [(CalendarId::new(3), true)]
    );
}

#[test]
fn capital_e_writes_to_the_ringed_event_s_people_once_each() {
    let mut focus = gtk();
    let asked = focus.handle_on(Input::Command(CommandId::EmailAttendees), &NoRows);
    let [(ticket, Request::EventDetail { cursor, stamp })] = asks(&asked)[..] else {
        panic!("the event is read first: {asked:?}");
    };
    assert_eq!(cursor.event, EventId::new(2));
    let address = |text: &str| postio_model::EmailAddress::new(None::<String>, text);
    let detail = postio_model::calendar::EventDetail {
        entry: event(2, local(9, 28, 11, 0), 45, "1:1 Ada Moreno").entry,
        notes: String::new(),
        organiser: Some(address("ada@example.com")),
        attendees: vec![
            (
                address("ADA@example.com"),
                postio_model::calendar::Participation::Accepted,
            ),
            (
                address("ben@example.com"),
                postio_model::calendar::Participation::NeedsAction,
            ),
        ],
        zone: None,
        repeat: None,
        minutes_before: Vec::new(),
        writable: true,
    };
    let written = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::EventDetail {
                stamp,
                answer: Ok(Some(Box::new(detail))),
            },
        ),
        &NoRows,
    );
    let mailto = shown(&written)
        .into_iter()
        .find_map(|intent| match intent {
            Intent::Mailto(mailto) => Some(*mailto),
            _ => None,
        })
        .expect("a message to them");
    assert_eq!(
        mailto
            .to
            .iter()
            .map(|to| to.to_string())
            .collect::<Vec<_>>(),
        ["ada@example.com", "ben@example.com"]
    );
    assert_eq!(mailto.subject.as_deref(), Some("1:1 Ada Moreno"));
}

fn settings_shown(effects: &[Effect]) -> Option<postio_ui::calendar::settings::CalendarsSettings> {
    shown(effects)
        .into_iter()
        .rev()
        .find_map(|intent| match intent {
            Intent::CalendarsSettings(view) => Some((*view).clone()),
            _ => None,
        })
}

#[test]
fn settings_draws_the_calendars_and_a_chosen_default_is_what_quick_add_proposes() {
    let mut focus = gtk();
    let opened = focus.handle_on(Input::CalendarsSettingsOpened, &NoRows);
    let (ticket, stamp) = calendars_asked(&opened).expect("the pane reads the calendars");
    let answered = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Calendars {
                stamp,
                answer: Ok((calendar_list(), Vec::new())),
            },
        ),
        &NoRows,
    );
    let pane = settings_shown(&answered).expect("the pane is drawn");
    assert_eq!(pane.groups[0].rows.len(), 3);

    let chose = focus.handle_on(
        Input::CalendarDefaultSet {
            calendar: CalendarId::new(3),
            default_for: Some(CalendarDefault::OutsideWorkHours),
        },
        &NoRows,
    );
    let [
        (
            ticket,
            Request::SetCalendarDefault {
                calendar,
                default_for,
            },
        ),
    ] = &asks(&chose)[..]
    else {
        panic!("one write, got {:?}", asks(&chose));
    };
    assert_eq!(
        (*calendar, *default_for),
        (CalendarId::new(3), Some(CalendarDefault::OutsideWorkHours))
    );
    let mut list = calendar_list();
    list[2].default_for = Some(CalendarDefault::OutsideWorkHours);
    let written = focus.handle_on(
        Input::Reply(
            *ticket,
            Reply::Calendars {
                stamp: 0,
                answer: Ok((list.clone(), Vec::new())),
            },
        ),
        &NoRows,
    );
    let pane = settings_shown(&written).expect("the pane is drawn again");
    assert_eq!(pane.groups[0].rows[2].note, "default outside work hours");

    let _ = focus.handle_on(Input::CalendarsSettingsClosed, &NoRows);
    let opened = focus.handle_on(Input::Command(CommandId::NewEvent), &NoRows);
    let (ticket, stamp) = calendars_asked(&opened).expect("quick add reads the calendars");
    let answered = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Calendars {
                stamp,
                answer: Ok((list, Vec::new())),
            },
        ),
        &NoRows,
    );
    assert!(
        settings_shown(&answered).is_none(),
        "a closed pane is not drawn"
    );
    let typed = focus.handle_on(
        Input::QuickAddTyped("Dinner sunday 8pm".to_owned()),
        &NoRows,
    );
    assert_eq!(
        calendar_row(&quick_shown(&typed).flatten().expect("open")),
        "Personal",
        "outside work hours goes to the calendar marked for them"
    );
}

#[test]
fn an_invitee_on_an_account_s_domain_puts_the_event_on_that_account_s_calendar() {
    let mut focus = gtk();
    let opened = focus.handle_on(Input::Command(CommandId::NewEvent), &NoRows);
    let (ticket, stamp) = calendars_asked(&opened).expect("quick add reads the calendars");
    let mut account = postio_model::Account::new(
        "Ada",
        postio_model::EmailAddress::new(Some("Ada Moreno"), "ada@example.com"),
    );
    account.id = postio_model::AccountId::new(7);
    let mut list = calendar_list();
    list[1].account = Some(account.id);
    let _ = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Calendars {
                stamp,
                answer: Ok((list, vec![account])),
            },
        ),
        &NoRows,
    );
    let typed = focus.handle_on(
        Input::QuickAddTyped("Review tomorrow 3pm with lena@example.com".to_owned()),
        &NoRows,
    );
    assert_eq!(
        calendar_row(&quick_shown(&typed).flatten().expect("open")),
        "Work",
        "the account is matched by its address, not by how its name is written"
    );
}

fn trouble_shown(effects: &[Effect]) -> Option<Option<String>> {
    shown(effects)
        .into_iter()
        .rev()
        .find_map(|intent| match intent {
            Intent::CalendarTrouble(line) => Some(line),
            _ => None,
        })
}

fn sync_asked(effects: &[Effect]) -> Option<Ticket> {
    asks(effects).into_iter().find_map(|(ticket, request)| {
        matches!(request, Request::CalendarSync | Request::SyncCalendarsNow).then_some(ticket)
    })
}

fn broken_sync(account: postio_model::AccountId) -> postio_model::calendar::CalendarSync {
    use postio_model::calendar::{
        CalendarSync, QueuedChange, QueuedKind, SyncTrouble, TroubleKind,
    };
    CalendarSync {
        account,
        synced_at: None,
        trouble: Some(SyncTrouble {
            kind: TroubleKind::Password,
            since: local(9, 28, 9, 2),
        }),
        queued: vec![QueuedChange {
            title: Some("Lunch with Ana".to_owned()),
            kind: QueuedKind::New,
        }],
    }
}

#[test]
fn settings_shows_each_account_s_sync_and_sync_now_asks_the_host() {
    use postio_ui::calendar::settings::{SyncAction, SyncState};
    let mut focus = gtk();
    let account = postio_model::AccountId::new(7);
    let opened = focus.handle_on(Input::CalendarsSettingsOpened, &NoRows);
    let ticket = sync_asked(&opened).expect("the pane reads each account's sync");
    let answered = focus.handle_on(
        Input::Reply(ticket, Reply::CalendarSync(Ok(vec![broken_sync(account)]))),
        &NoRows,
    );
    let pane = settings_shown(&answered).expect("the pane is drawn");
    assert_eq!(
        pane.accounts
            .iter()
            .map(|row| (row.state, row.action))
            .collect::<Vec<_>>(),
        [
            (SyncState::Broken, Some(SyncAction::UpdatePassword)),
            (SyncState::Waiting, Some(SyncAction::Show)),
        ]
    );

    let asked = focus.handle_on(Input::CalendarsSyncNow, &NoRows);
    assert!(
        matches!(&asks(&asked)[..], [(_, Request::SyncCalendarsNow)]),
        "Sync now is one request, never a wait: {:?}",
        asks(&asked)
    );
}

#[test]
fn a_broken_account_is_named_in_the_toolbar_until_a_round_fixes_it() {
    let mut focus = gtk();
    let account = postio_model::AccountId::new(7);
    let heard = focus.handle_on(Input::Event(postio_core::Event::CalendarChanged), &NoRows);
    let ticket = sync_asked(&heard).expect("a change reads the sync again");
    let read = focus.handle_on(
        Input::Reply(ticket, Reply::CalendarSync(Ok(vec![broken_sync(account)]))),
        &NoRows,
    );
    assert_eq!(
        trouble_shown(&read),
        None,
        "not before the account has a name"
    );
    let (asked, stamp) = calendars_asked(&read).expect("the accounts are read for the name");
    let mut ada = postio_model::Account::new(
        "Ada",
        postio_model::EmailAddress::new(Some("Ada Moreno"), "ada@example.net"),
    );
    ada.id = account;
    let told = focus.handle_on(
        Input::Reply(
            asked,
            Reply::Calendars {
                stamp,
                answer: Ok((calendar_list(), vec![ada])),
            },
        ),
        &NoRows,
    );
    assert_eq!(
        trouble_shown(&told),
        Some(Some("ada@example.net needs a new password".to_owned()))
    );

    let again = focus.handle_on(
        Input::Reply(ticket, Reply::CalendarSync(Ok(vec![broken_sync(account)]))),
        &NoRows,
    );
    assert_eq!(trouble_shown(&again), None, "said once, not every round");

    let fixed = postio_model::calendar::CalendarSync {
        trouble: None,
        ..broken_sync(account)
    };
    let told = focus.handle_on(
        Input::Reply(ticket, Reply::CalendarSync(Ok(vec![fixed]))),
        &NoRows,
    );
    assert_eq!(trouble_shown(&told), Some(None));
}

#[test]
fn the_first_list_opened_reads_the_calendars_sync_once() {
    let mut focus = gtk();
    let opened = |focus: &mut FocusController| {
        let inbox = postio_model::ListScope::Mailbox(postio_model::MailboxId::new(1));
        let asked = focus.open(inbox);
        let (ticket, _) = asks(&asked).into_iter().next().expect("the list opens");
        focus.handle_on(
            Input::Reply(
                ticket,
                Reply::Opened(postio_focus::Opened {
                    scope: inbox,
                    accounts: vec![postio_model::AccountId::new(1)],
                    folders: vec![(postio_model::MailboxId::new(1), true)],
                    total: Ok(0),
                    surfaced: None,
                }),
            ),
            &NoRows,
        )
    };
    let first = opened(&mut focus);
    assert!(
        sync_asked(&first).is_some(),
        "a round that failed before the window was there is heard of now"
    );
    assert!(sync_asked(&opened(&mut focus)).is_none(), "once");
}

fn adding_shown(
    effects: &[Effect],
) -> Option<Option<postio_ui::calendar::accounts::AddAccountView>> {
    shown(effects)
        .into_iter()
        .rev()
        .find_map(|intent| match intent {
            Intent::CalendarAccounts(view) => Some(view.map(|view| *view)),
            _ => None,
        })
}

fn offers_asked(effects: &[Effect]) -> Option<Ticket> {
    asks(effects)
        .into_iter()
        .find_map(|(ticket, request)| matches!(request, Request::CalendarOffers).then_some(ticket))
}

fn calendar_offers() -> Vec<postio_model::calendar::CalendarOffer> {
    use postio_model::calendar::{CalendarOffer, OfferKind};
    [
        (1, "you@example.com", Some("Gmail"), OfferKind::Google),
        (2, "you@example.net", Some("iCloud"), OfferKind::KnownServer),
        (3, "you@example.org", None, OfferKind::Discovered),
    ]
    .into_iter()
    .map(|(id, address, provider, kind)| CalendarOffer {
        account: postio_model::AccountId::new(id),
        address: address.to_owned(),
        username: address.to_owned(),
        provider: provider.map(str::to_owned),
        kind,
        password_help: None,
        mail_password_serves: true,
        on: false,
    })
    .collect()
}

fn adding_opened(focus: &mut FocusController) -> postio_ui::calendar::accounts::AddAccountView {
    let opened = run(focus, CommandId::AddAccount);
    let ticket = offers_asked(&opened).expect("it reads the mail accounts' calendars");
    let read = focus.handle_on(
        Input::Reply(ticket, Reply::CalendarOffers(Ok(calendar_offers()))),
        &NoRows,
    );
    adding_shown(&read).flatten().expect("the dialog is drawn")
}

#[test]
fn add_account_in_calendar_lists_the_mail_accounts_and_return_turns_one_on() {
    use postio_model::calendar::TurnOn;
    use postio_ui::calendar::accounts::OfferField;
    let mut focus = gtk();
    let view = adding_opened(&mut focus);
    assert_eq!(
        view.rows.len(),
        4,
        "three mail accounts and Add a mail account"
    );

    let picked = focus.handle_on(Input::CalendarAccountPicked(1), &NoRows);
    let view = adding_shown(&picked).flatten().expect("redrawn");
    assert_eq!(view.connect.as_deref(), Some("Connect iCloud"));
    let typed = focus.handle_on(
        Input::CalendarAccountTyped {
            field: OfferField::Password,
            text: "abcd-efgh".to_owned(),
        },
        &NoRows,
    );
    assert!(
        shown(&typed).is_empty(),
        "typing redraws nothing under the cursor"
    );

    let connecting = focus.handle_on(Input::CalendarAccountConnect, &NoRows);
    let (ticket, asked) = asks(&connecting)
        .into_iter()
        .find_map(|(ticket, request)| match request {
            Request::TurnOnCalendars(asked) => Some((ticket, asked)),
            _ => None,
        })
        .expect("Return asks the host to turn the calendars on");
    assert_eq!(
        asked,
        TurnOn {
            account: postio_model::AccountId::new(2),
            address: None,
            username: None,
            password: Some("abcd-efgh".to_owned()),
        }
    );
    assert!(adding_shown(&connecting).flatten().expect("busy").busy);
    let again = focus.handle_on(Input::CalendarAccountConnect, &NoRows);
    assert!(asks(&again).is_empty(), "one connect at a time");

    let done = focus.handle_on(Input::Reply(ticket, Reply::TurnedOn(Ok(Ok(2)))), &NoRows);
    assert_eq!(adding_shown(&done), Some(None), "the dialog closes");
    assert!(
        calendars_asked(&done).is_some(),
        "the new calendars are read"
    );
}

#[test]
fn a_refused_connect_says_why_and_keeps_the_dialog_open() {
    use postio_model::calendar::TurnOnRefusal;
    let mut focus = gtk();
    adding_opened(&mut focus);
    let _ = focus.handle_on(Input::CalendarAccountPicked(2), &NoRows);
    let connecting = focus.handle_on(Input::CalendarAccountConnect, &NoRows);
    let ticket = asks(&connecting)
        .into_iter()
        .find_map(|(ticket, request)| {
            matches!(request, Request::TurnOnCalendars(_)).then_some(ticket)
        })
        .expect("asked");

    let refused = focus.handle_on(
        Input::Reply(ticket, Reply::TurnedOn(Ok(Err(TurnOnRefusal::NoServer)))),
        &NoRows,
    );

    let view = adding_shown(&refused).flatten().expect("still open");
    assert!(!view.busy);
    assert_eq!(
        view.error.as_deref(),
        Some("Postio found no calendar server for example.org. Enter its address.")
    );
}

#[test]
fn google_connects_nothing_and_the_last_row_leads_to_adding_a_mail_account() {
    use postio_ui::calendar::accounts::RowAction;
    let mut focus = gtk();
    adding_opened(&mut focus);
    let on_google = focus.handle_on(Input::CalendarAccountConnect, &NoRows);
    assert!(asks(&on_google).is_empty(), "Google's client is held (Q11)");

    let _ = focus.handle_on(Input::CalendarAccountPicked(3), &NoRows);
    let adding_mail = focus.handle_on(Input::CalendarAccountConnect, &NoRows);
    let intents = shown(&adding_mail);
    assert!(
        intents
            .iter()
            .any(|intent| matches!(intent, Intent::AddMailAccount)),
        "{intents:?}"
    );
    assert_eq!(adding_shown(&adding_mail), Some(None));

    adding_opened(&mut focus);
    let manage = focus.handle_on(Input::CalendarAccountAction(RowAction::Manage), &NoRows);
    assert!(shown(&manage).iter().any(|intent| matches!(
        intent,
        Intent::OpenSettings(postio_ui::settings::Section::Calendars)
    )));
}

#[test]
fn settings_turn_on_opens_the_dialog_on_that_account_and_sets_a_reminder() {
    let mut focus = gtk();
    let opened = focus.handle_on(Input::CalendarsSettingsOpened, &NoRows);
    let ticket = offers_asked(&opened).expect("the pane lists accounts without calendars");
    let read = focus.handle_on(
        Input::Reply(ticket, Reply::CalendarOffers(Ok(calendar_offers()))),
        &NoRows,
    );
    let pane = settings_shown(&read).expect("drawn");
    assert_eq!(
        pane.off
            .iter()
            .map(|row| row.title.as_str())
            .collect::<Vec<_>>(),
        ["you@example.net", "you@example.org"]
    );

    let turning = focus.handle_on(
        Input::CalendarAccountsOpened(Some(postio_model::AccountId::new(3))),
        &NoRows,
    );
    let view = adding_shown(&turning).flatten().expect("the dialog");
    assert_eq!(view.selected, 2, "on the account whose Turn on was pressed");

    let set = focus.handle_on(
        Input::CalendarReminderSet {
            calendar: CalendarId::new(2),
            minutes: Some(10),
        },
        &NoRows,
    );
    assert!(matches!(
        &asks(&set)[..],
        [(
            _,
            Request::SetCalendarReminder {
                minutes: Some(10),
                ..
            }
        )]
    ));
}

#[test]
fn the_dialog_s_keys_move_between_accounts_and_escape_closes_it() {
    let mut focus = gtk();
    adding_opened(&mut focus);
    let down = run(&mut focus, CommandId::NextMessage);
    assert_eq!(adding_shown(&down).flatten().expect("drawn").selected, 1);
    let up = run(&mut focus, CommandId::PrevMessage);
    assert_eq!(adding_shown(&up).flatten().expect("drawn").selected, 0);
    let closed = run(&mut focus, CommandId::Back);
    assert_eq!(adding_shown(&closed), Some(None));
    let after = run(&mut focus, CommandId::NextMessage);
    assert_eq!(adding_shown(&after), None, "j walks the grid again");
}

#[test]
fn a_sync_round_reads_the_calendar_list_again_once_it_was_read() {
    let mut focus = gtk();
    let opened = focus.handle_on(Input::CalendarsSettingsOpened, &NoRows);
    let (ticket, stamp) = calendars_asked(&opened).expect("the list is read");
    let _ = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Calendars {
                stamp,
                answer: Ok((calendar_list(), Vec::new())),
            },
        ),
        &NoRows,
    );
    let heard = focus.handle_on(Input::Event(postio_core::Event::CalendarChanged), &NoRows);
    assert!(
        calendars_asked(&heard).is_some(),
        "a newly turned-on account's calendars arrive with a round"
    );
}
