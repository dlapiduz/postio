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
            conflict: false,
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
fn every_command_of_calendar_s_own_contexts_is_answered_by_the_controller_on_the_mac() {
    use postio_core::{ActionId, Context, registry};
    let (focus, _) = opened();
    let own = [
        Context::Calendar.as_set().with(Context::CalendarWindow),
        Context::CalendarsPopover.as_set(),
        Context::CalendarConflict.as_set(),
    ];
    let unanswered: Vec<String> = registry::all()
        .filter(|spec| own.contains(&spec.contexts))
        .filter(|spec| registry::offered_on(ActionId::Builtin(spec.id), Platform::Apple))
        .filter(|spec| spec.id != CommandId::PopIn)
        .filter(|spec| !focus.answers(spec.id))
        .map(|spec| spec.id.to_string())
        .collect();
    assert_eq!(
        unanswered,
        Vec::<String>::new(),
        "the Mac asks `answers` before it hands a key to the controller: these keys do nothing"
    );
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

fn detail_as(role: postio_model::calendar::EventRole) -> postio_model::calendar::EventDetail {
    postio_model::calendar::EventDetail {
        entry: event(2, local(9, 28, 11, 0), 45, "1:1 Ada Moreno").entry,
        notes: String::new(),
        organiser: None,
        attendees: Vec::new(),
        zone: None,
        repeat: None,
        minutes_before: Vec::new(),
        writable: true,
        role,
        invitation: None,
        related: Vec::new(),
        call: None,
        private_note: None,
    }
}

fn read_as(
    focus: &mut FocusController,
    asked: &[Effect],
    role: postio_model::calendar::EventRole,
) -> Vec<Effect> {
    let [(ticket, Request::EventDetail { cursor, stamp }), ..] = asks(asked)[..] else {
        panic!("the event is read first: {asked:?}");
    };
    assert_eq!(cursor.event, EventId::new(2));
    focus.handle_on(
        Input::Reply(
            ticket,
            Reply::EventDetail {
                stamp,
                answer: Ok(Some(Box::new(detail_as(role)))),
            },
        ),
        &NoRows,
    )
}

fn editor_of(effects: &[Effect]) -> Option<postio_ui::calendar::editor::EditorView> {
    shown(effects)
        .into_iter()
        .rev()
        .find_map(|intent| match intent {
            Intent::Calendar(view) => Some(view.editor.clone()),
            _ => None,
        })
        .flatten()
}

#[test]
fn a_related_mail_row_of_day_s_panel_opens_that_mail_and_nothing_else_does() {
    use postio_model::ids::MessageId;
    let mut focus = gtk();
    let asked = run(&mut focus, CommandId::CalendarDay);
    let [(ticket, Request::EventDetail { stamp, .. }), ..] = asks(&asked)
        .into_iter()
        .filter(|(_, request)| matches!(request, Request::EventDetail { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("Day reads the ringed event for its panel: {asked:?}");
    };
    let mut detail = detail_as(postio_model::calendar::EventRole::Alone);
    detail.related = vec![postio_model::calendar::RelatedMail {
        message: MessageId::new(41),
        subject: "Agenda for our 1:1".to_owned(),
        from: "Ada Moreno".to_owned(),
        at: local(9, 27, 16, 0),
    }];
    let shown = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::EventDetail {
                stamp,
                answer: Ok(Some(Box::new(detail))),
            },
        ),
        &NoRows,
    );
    assert!(
        drawn(&shown)
            .and_then(|screen| screen.detail)
            .is_some_and(|panel| panel.related.len() == 1)
    );

    let stray = focus.handle_on(Input::CalendarOpenMail(MessageId::new(7)), &NoRows);
    assert!(asks(&stray).is_empty(), "not a row of this panel");
    assert_eq!(focus.section(), Section::Calendar);

    let opened = focus.handle_on(Input::CalendarOpenMail(MessageId::new(41)), &NoRows);
    assert!(
        asks(&opened).iter().any(
            |(_, request)| matches!(request, Request::FindMessage(id) if *id == MessageId::new(41))
        ),
        "{opened:?}"
    );
    assert_eq!(focus.section(), Section::Mail, "the mail opens in Mail");
}

fn organises() -> postio_model::calendar::EventRole {
    postio_model::calendar::EventRole::Organiser { guests: 6 }
}

#[test]
fn hash_on_gtk_s_grid_deletes_the_ringed_event_the_person_keeps_alone() {
    let mut focus = gtk();
    let asked = focus.handle_on(Input::Command(CommandId::Delete), &NoRows);
    assert!(posted(&asked).is_empty(), "who is on it is read first");
    let effects = read_as(&mut focus, &asked, postio_model::calendar::EventRole::Alone);
    let [
        postio_core::Command::DeleteEvent {
            event,
            scope: None,
            tell_guests: false,
        },
    ] = &posted(&effects)[..]
    else {
        panic!("one delete of the ringed event, got {:?}", posted(&effects));
    };
    assert_eq!(event.occurrence.event, EventId::new(2));
}

#[test]
fn deleting_an_event_the_person_organises_asks_whether_to_tell_the_guests() {
    let mut focus = gtk();
    let asked = focus.handle_on(Input::Command(CommandId::Delete), &NoRows);
    let effects = read_as(&mut focus, &asked, organises());
    assert!(posted(&effects).is_empty(), "the picker asks first");
    let picker = editor_of(&effects).expect("the picker");
    assert_eq!(
        picker.guests,
        Some(postio_ui::calendar::editor::GuestSwitch {
            fixed: false,
            said: "You organise this event, so the 6 guests are told it is cancelled. \
                   Turn off to delete it without telling them."
                .to_owned(),
            on: true,
        }),
        "on unless turned off (screen 09)"
    );

    let off = focus.handle_on(Input::EventEditorTellGuests(false), &NoRows);
    assert_eq!(
        editor_of(&off)
            .and_then(|picker| picker.guests)
            .map(|g| g.on),
        Some(false)
    );
    let effects = focus.handle_on(Input::Command(CommandId::Delete), &NoRows);
    let [postio_core::Command::DeleteEvent { tell_guests, .. }] = &posted(&effects)[..] else {
        panic!("one delete: {:?}", posted(&effects));
    };
    assert!(!tell_guests, "the switch was turned off");
}

#[test]
fn a_calendar_whose_server_emails_the_guests_offers_no_way_to_keep_it_from_them() {
    let mut focus = gtk();
    let opened = focus.handle_on(Input::Command(CommandId::MoveEvent), &NoRows);
    let (ticket, stamp) =
        calendars_asked(&opened).expect("the card asks whether the calendar's server schedules");
    let mut calendars = calendar_list();
    calendars[0].schedules = true;
    focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Calendars {
                stamp,
                answer: Ok((calendars, Vec::new())),
            },
        ),
        &NoRows,
    );
    let known = read_as(&mut focus, &opened, organises());
    let switch = editor_of(&known)
        .and_then(|card| card.guests)
        .expect("the guests are named");
    assert!(switch.on && switch.fixed, "{switch:?}");
    assert_eq!(
        switch.said,
        "You organise this event on a calendar whose server emails the 6 guests an update \
         itself. Postio cannot change it without telling them."
    );

    let off = focus.handle_on(Input::EventEditorTellGuests(false), &NoRows);
    assert!(
        editor_of(&off)
            .and_then(|card| card.guests)
            .is_none_or(|switch| switch.on),
        "a switch that cannot be honoured does not turn"
    );
    let _ = focus.handle_on(
        Input::EventEditorTyped {
            field: postio_ui::calendar::editor::EditorField::Starts,
            text: "next week".to_owned(),
        },
        &NoRows,
    );
    let effects = focus.handle_on(Input::Command(CommandId::OpenMessage), &NoRows);
    let [postio_core::Command::MoveEventTo { tell_guests, .. }] = &posted(&effects)[..] else {
        panic!("one move: {:?}", posted(&effects));
    };
    assert!(tell_guests);
}

#[test]
fn v_on_gtk_s_grid_moves_the_ringed_event_and_tells_the_guests_unless_turned_off() {
    let mut focus = gtk();
    let opened = focus.handle_on(Input::Command(CommandId::MoveEvent), &NoRows);
    assert_eq!(
        editor_shown(&opened),
        Some(true),
        "the prompt opens at once"
    );
    assert_eq!(editor_of(&opened).and_then(|mover| mover.guests), None);
    let known = read_as(&mut focus, &opened, organises());
    let switch = editor_of(&known)
        .and_then(|mover| mover.guests)
        .expect("the switch once the guests are known");
    assert!(switch.on);
    assert!(
        switch.said.contains("the 6 guests get an update by email"),
        "{}",
        switch.said
    );

    let _ = focus.handle_on(
        Input::EventEditorTyped {
            field: postio_ui::calendar::editor::EditorField::Starts,
            text: "next week".to_owned(),
        },
        &NoRows,
    );
    let effects = focus.handle_on(Input::Command(CommandId::OpenMessage), &NoRows);
    let [postio_core::Command::MoveEventTo { tell_guests, .. }] = &posted(&effects)[..] else {
        panic!("one move: {:?}", posted(&effects));
    };
    assert!(tell_guests);
}

fn editing_a_series(focus: &mut FocusController) -> postio_ui::calendar::editor::EditorView {
    let asked = focus.handle_on(Input::Command(CommandId::EditEvent), &NoRows);
    let [(ticket, Request::EventDetail { stamp, .. }), ..] = asks(&asked)[..] else {
        panic!("the event is read first: {asked:?}");
    };
    let mut detail = detail_as(postio_model::calendar::EventRole::Alone);
    detail.entry.recurrence_id = Some("20260928T110000".to_owned());
    detail.repeat = Some(postio_model::calendar::Repeat {
        frequency: postio_model::calendar::Frequency::Weekly,
        interval: 1,
        weekdays: Vec::new(),
        until: None,
        count: None,
    });
    let effects = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::EventDetail {
                stamp,
                answer: Ok(Some(Box::new(detail))),
            },
        ),
        &NoRows,
    );
    editor_of(&effects).expect("the editor")
}

fn retitled(focus: &mut FocusController) -> Vec<Effect> {
    let _ = focus.handle_on(
        Input::EventEditorTyped {
            field: postio_ui::calendar::editor::EditorField::Title,
            text: "1:1 Ada (walking)".to_owned(),
        },
        &NoRows,
    );
    focus.handle_on(Input::Command(CommandId::SaveEvent), &NoRows)
}

#[test]
fn on_the_mac_a_changed_series_asks_which_ones_after_the_change_and_answers_to_1_2_3() {
    use postio_model::calendar::EditScope;
    let (mut focus, _) = opened();
    let card = editing_a_series(&mut focus);
    assert_eq!(card.scope, None, "the question waits for the change");
    assert_eq!(focus.key_context(), KeyContext::Calendar);

    let asked = retitled(&mut focus);
    assert!(posted(&asked).is_empty(), "{asked:?}");
    let picker = editor_of(&asked).expect("the picker");
    assert_eq!(picker.heading, "Change a repeating event");
    assert!(picker.fields.is_empty(), "{:?}", picker.fields);
    assert_eq!(picker.scope, Some(EditScope::This));
    assert_eq!(
        picker
            .scope_keys
            .iter()
            .map(|hint| (hint.key.as_str(), hint.label.as_str()))
            .collect::<Vec<_>>(),
        [
            ("1", "Only this one"),
            ("2", "This and the ones after"),
            ("3", "Every one"),
        ]
    );
    assert_eq!(
        picker.scope_sentences[1].1,
        "Monday 28 September and the ones after change. Earlier ones stay as they are."
    );
    assert_eq!(focus.key_context(), KeyContext::EventScope);

    for (key, command) in [
        ("1", CommandId::ScopeThis),
        ("2", CommandId::ScopeFollowing),
        ("3", CommandId::ScopeAll),
        ("Return", CommandId::ScopeApply),
        ("Escape", CommandId::Back),
    ] {
        let pressed = focus.press(
            &key.parse().expect("a chord"),
            focus.key_context(),
            false,
            std::time::Instant::now(),
        );
        assert_eq!(
            pressed,
            postio_ui::keymap::Outcome::Command(command.as_str().to_owned()),
            "{key} in the picker"
        );
    }

    let chosen = focus.handle_on(Input::Command(CommandId::ScopeFollowing), &NoRows);
    assert_eq!(
        editor_of(&chosen).and_then(|picker| picker.scope),
        Some(EditScope::ThisAndFollowing)
    );
    let applied = focus.handle_on(Input::Command(CommandId::ScopeApply), &NoRows);
    let [
        postio_core::Command::SaveEvent {
            fields: Some(fields),
            scope,
            ..
        },
    ] = &posted(&applied)[..]
    else {
        panic!("one save: {:?}", posted(&applied));
    };
    assert_eq!(fields.title, "1:1 Ada (walking)");
    assert_eq!(*scope, Some(EditScope::ThisAndFollowing));
    assert_eq!(editor_shown(&applied), Some(false));
    assert_eq!(focus.key_context(), KeyContext::Calendar);
}

#[test]
fn escape_in_the_picker_puts_the_change_back_to_be_typed_again() {
    let (mut focus, _) = opened();
    editing_a_series(&mut focus);
    let _ = retitled(&mut focus);

    let back = focus.handle_on(Input::Command(CommandId::Back), &NoRows);

    let card = editor_of(&back).expect("the editor again");
    assert_eq!(card.scope, None);
    assert!(
        card.fields
            .iter()
            .any(|(_, text)| text == "1:1 Ada (walking)"),
        "what was typed is still there: {:?}",
        card.fields
    );
    assert_eq!(focus.key_context(), KeyContext::Calendar);
    let closed = focus.handle_on(Input::Command(CommandId::Back), &NoRows);
    assert_eq!(editor_shown(&closed), Some(false));
}

#[test]
fn a_guest_s_mod_e_opens_their_own_note_and_reminders_beside_the_banner() {
    use postio_model::calendar::Change;
    use postio_ui::calendar::editor::EditorField;
    let mut focus = gtk();
    let asked = focus.handle_on(Input::Command(CommandId::EditEvent), &NoRows);
    let effects = read_as(
        &mut focus,
        &asked,
        postio_model::calendar::EventRole::Guest {
            organiser: postio_model::EmailAddress::new(Some("Lena Park"), "lena@example.org"),
        },
    );
    let card = editor_of(&effects).expect("a guest edits what is theirs");
    assert_eq!(card.heading, "Private note");
    assert_eq!(
        card.fields
            .iter()
            .map(|(field, _)| *field)
            .collect::<Vec<_>>(),
        [EditorField::Remind, EditorField::Notes],
        "the time, the place and the guests are the organiser's"
    );
    assert_eq!(
        card.when.as_deref(),
        Ok("Only you see this. It is kept in Postio and never sent.")
    );
    let open = shown(&effects)
        .into_iter()
        .rev()
        .find_map(|intent| match intent {
            Intent::Calendar(view) => view.open.clone(),
            _ => None,
        })
        .expect("the event");
    assert!(
        open.banner.as_deref().is_some_and(
            |said| said.starts_with("You\u{2019}re a guest; Lena Park organises this.")
        ),
        "{:?}",
        open.banner
    );

    let typed = |focus: &mut FocusController, field, text: &str| {
        focus.handle_on(
            Input::EventEditorTyped {
                field,
                text: text.to_owned(),
            },
            &NoRows,
        )
    };
    typed(&mut focus, EditorField::Remind, "soon");
    let refused = focus.handle_on(Input::Command(CommandId::SaveEvent), &NoRows);
    assert!(posted(&refused).is_empty(), "{refused:?}");
    assert_eq!(
        editor_of(&refused).and_then(|card| card.error).as_deref(),
        Some("Postio cannot read \u{201c}soon\u{201d} as a reminder")
    );

    typed(&mut focus, EditorField::Remind, "30m");
    typed(&mut focus, EditorField::Notes, "Ask about the rate limits");
    let saved = focus.handle_on(Input::Command(CommandId::SaveEvent), &NoRows);
    let [
        postio_core::Command::NoteEvent {
            event,
            note,
            reminders,
        },
    ] = &posted(&saved)[..]
    else {
        panic!("one note: {:?}", posted(&saved));
    };
    assert_eq!(event.occurrence.event, EventId::new(2));
    assert_eq!(
        (note.as_str(), reminders),
        ("Ask about the rate limits", &Change::To(vec![30]))
    );
    assert_eq!(editor_shown(&saved), Some(false));
}

#[test]
fn a_deleted_ring_moves_to_the_next_event_when_the_range_is_read_again() {
    let mut focus = gtk();
    let asked = focus.handle_on(Input::Command(CommandId::Delete), &NoRows);
    let _ = read_as(&mut focus, &asked, postio_model::calendar::EventRole::Alone);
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

pub(crate) fn calendars_asked(effects: &[Effect]) -> Option<(Ticket, u64)> {
    asks(effects)
        .into_iter()
        .find_map(|(ticket, request)| match request {
            Request::Calendars { stamp } => Some((ticket, stamp)),
            _ => None,
        })
}

pub(crate) fn calendar_list() -> Vec<postio_model::calendar::Calendar> {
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

fn invitees_asked(effects: &[Effect]) -> Option<(Ticket, Vec<String>, u64)> {
    asks(effects)
        .into_iter()
        .find_map(|(ticket, request)| match request {
            Request::Invitees { names, stamp } => Some((ticket, names, stamp)),
            _ => None,
        })
}

#[test]
fn a_name_after_with_is_asked_of_contacts_once_and_mod_return_creates_and_invites() {
    let mut focus = gtk();
    let _ = quick_opened(&mut focus);
    let empty = focus.handle_on(Input::Command(CommandId::SaveAndSendEvent), &NoRows);
    assert!(posted(&empty).is_empty(), "nobody to invite, nothing sent");

    let typed = focus.handle_on(
        Input::QuickAddTyped("Lunch with Ana tomorrow 12:30".to_owned()),
        &NoRows,
    );
    let (ticket, names, stamp) = invitees_asked(&typed).expect("Contacts is asked who Ana is");
    assert_eq!(names, ["ana"]);
    let more = focus.handle_on(
        Input::QuickAddTyped("Lunch with Ana tomorrow 12:30 at Harbor".to_owned()),
        &NoRows,
    );
    assert!(invitees_asked(&more).is_none(), "a name is asked for once");

    let found = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Invitees {
                stamp,
                answer: Ok(vec![postio_ui::calendar::quick_add::Invited {
                    typed: "ana".to_owned(),
                    name: "Ana Ruiz".to_owned(),
                    address: "ana@example.net".to_owned(),
                }]),
            },
        ),
        &NoRows,
    );
    let view = quick_shown(&found)
        .flatten()
        .expect("redrawn with who was found");
    assert!(
        view.rows
            .iter()
            .any(|row| row.label == "Invite" && row.value.contains("ana@example.net")),
        "{:?}",
        view.rows
    );

    let sent = focus.handle_on(Input::Command(CommandId::SaveAndSendEvent), &NoRows);
    let [
        postio_core::Command::SaveAndSendEvent {
            event: None,
            calendar: Some(_),
            fields: Some(fields),
            scope: None,
        },
    ] = &posted(&sent)[..]
    else {
        panic!("one new event, sent, got {:?}", posted(&sent));
    };
    assert_eq!(fields.attendees.len(), 1);
    assert_eq!(fields.attendees[0].address, "ana@example.net");
    assert_eq!(quick_shown(&sent), Some(None), "the card closes");
}

fn ringed_card(screen: &CalendarScreen) -> String {
    screen
        .columns
        .iter()
        .flat_map(|column| &column.cards)
        .find(|card| card.cursor)
        .map(|card| card.id.clone())
        .expect("a card under the cursor")
}

#[test]
fn a_dropped_event_is_a_move_with_its_time_written_that_still_waits_for_return() {
    use postio_ui::calendar::editor::EditorField;
    let (mut focus, screen) = opened();
    let vendor = screen.columns[1].cards[0].id.clone();
    assert_ne!(
        vendor,
        ringed_card(&screen),
        "not the event under the cursor"
    );

    let dropped = focus.handle_on(
        Input::CalendarEventDropped {
            event: vendor,
            day: day_number(date(9, 30)),
            minute: 14 * 60 + 30,
        },
        &NoRows,
    );

    assert!(
        posted(&dropped).is_empty(),
        "a drop moves nothing by itself"
    );
    let card = editor_of(&dropped).expect("the move card");
    assert_eq!(
        card.fields,
        [(EditorField::Starts, "30 Sep 2026 14:30".to_owned())]
    );
    assert_eq!(
        ringed(&drawn(&dropped).expect("redrawn")).as_deref(),
        Some("Vendor call"),
        "the ring is on what was dragged"
    );
    let moved = focus.handle_on(Input::Command(CommandId::OpenMessage), &NoRows);
    let [postio_core::Command::MoveEventTo { start, .. }] = &posted(&moved)[..] else {
        panic!("one move: {:?}", posted(&moved));
    };
    assert_eq!(*start, local(9, 30, 14, 30));
}

#[test]
fn an_event_dropped_where_it_was_or_on_nothing_asks_nothing() {
    let (mut focus, screen) = opened();
    let card = ringed_card(&screen);
    let back = focus.handle_on(
        Input::CalendarEventDropped {
            event: card,
            day: day_number(date(9, 28)),
            minute: 11 * 60,
        },
        &NoRows,
    );
    assert_eq!(editor_of(&back), None, "it is where it was");

    let nothing = focus.handle_on(
        Input::CalendarEventDropped {
            event: "9000@0".to_owned(),
            day: day_number(date(9, 28)),
            minute: 9 * 60,
        },
        &NoRows,
    );
    assert!(nothing.is_empty(), "{nothing:?}");
}

#[test]
fn a_stretched_event_opens_its_editor_with_the_new_length_written() {
    use postio_ui::calendar::editor::EditorField;
    let (mut focus, screen) = opened();
    let card = ringed_card(&screen);

    let asked = focus.handle_on(
        Input::CalendarEventStretched {
            event: card,
            minutes: 90,
        },
        &NoRows,
    );
    let effects = read_as(&mut focus, &asked, postio_model::calendar::EventRole::Alone);

    let editor = editor_of(&effects).expect("the editor");
    assert_eq!(editor.heading, "Edit event");
    let ends = editor
        .fields
        .iter()
        .find(|(field, _)| *field == EditorField::Ends)
        .map(|(_, text)| text.as_str());
    assert_eq!(ends, Some("1h30"));
    assert_eq!(
        editor.when.as_deref(),
        Ok("Mon 28 Sep, 11:00 \u{2013} 12:30")
    );
    assert!(posted(&effects).is_empty(), "nothing is saved until asked");
}

#[test]
fn a_double_click_on_empty_time_starts_quick_add_at_that_time() {
    let mut focus = gtk();
    let opened = focus.handle_on(
        Input::QuickAddAt {
            day: day_number(date(9, 30)),
            minute: 14 * 60 + 30,
        },
        &NoRows,
    );
    let (ticket, stamp) = calendars_asked(&opened).expect("quick add reads the calendars");
    let shown = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Calendars {
                stamp,
                answer: Ok((calendar_list(), Vec::new())),
            },
        ),
        &NoRows,
    );
    let view = quick_shown(&shown).flatten().expect("the card, open");
    let typed = focus.handle_on(
        Input::QuickAddTyped(format!("{}Dentist", view.text)),
        &NoRows,
    );
    let view = quick_shown(&typed).flatten().expect("still open");
    let said = |label: &str| {
        view.rows
            .iter()
            .find(|row| row.label == label)
            .map(|row| row.value.clone())
    };
    assert_eq!(said("What").as_deref(), Some("Dentist"));
    assert_eq!(
        said("When").as_deref(),
        Some("Wed 30 Sep, 14:30\u{2013}15:30"),
        "the line it opens with reads back as the slot that was clicked: {:?}",
        view.text
    );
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
        role: postio_model::calendar::EventRole::Alone,
        invitation: None,
        related: Vec::new(),
        call: None,
        private_note: None,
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

fn hours_asked(effects: &[Effect]) -> Option<Ticket> {
    asks(effects)
        .into_iter()
        .find_map(|(ticket, request)| matches!(request, Request::WorkHours).then_some(ticket))
}

#[test]
fn work_hours_typed_in_settings_are_kept_and_move_what_counts_as_work_time() {
    let mut focus = gtk();
    let opened = focus.handle_on(Input::CalendarsSettingsOpened, &NoRows);
    let (ticket, stamp) = calendars_asked(&opened).expect("the pane reads the calendars");
    let hours = hours_asked(&opened).expect("and the work hours");
    let mut list = calendar_list();
    list[1].default_for = Some(CalendarDefault::WorkHours);
    focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Calendars {
                stamp,
                answer: Ok((list, Vec::new())),
            },
        ),
        &NoRows,
    );
    let read = focus.handle_on(Input::Reply(hours, Reply::WorkHours(Ok((9, 18)))), &NoRows);
    let pane = settings_shown(&read).expect("the pane is drawn");
    assert_eq!(pane.work_hours.text, "9-18");
    assert_eq!(
        pane.groups[0].rows[1].note,
        "default 9:00\u{2013}18:00 on weekdays"
    );

    let unread = focus.handle_on(Input::CalendarWorkHoursSet("late".to_owned()), &NoRows);
    assert!(asks(&unread).is_empty(), "{unread:?}");
    let pane = settings_shown(&unread).expect("drawn with why");
    assert_eq!(
        (
            pane.work_hours.text.as_str(),
            pane.work_hours.error.as_deref()
        ),
        (
            "late",
            Some("Postio reads work hours as two whole hours, like 9-18, not \u{201c}late\u{201d}")
        )
    );

    let typed = focus.handle_on(Input::CalendarWorkHoursSet("7 to 15".to_owned()), &NoRows);
    let [(ticket, Request::SetWorkHours { from: 7, to: 15 })] = &asks(&typed)[..] else {
        panic!("one write, got {:?}", asks(&typed));
    };
    let kept = focus.handle_on(
        Input::Reply(*ticket, Reply::WorkHours(Ok((7, 15)))),
        &NoRows,
    );
    let pane = settings_shown(&kept).expect("drawn again");
    assert_eq!(
        (
            pane.work_hours.text.as_str(),
            pane.work_hours.error.as_deref()
        ),
        ("7-15", None)
    );
    assert_eq!(
        pane.groups[0].rows[1].note,
        "default 7:00\u{2013}15:00 on weekdays"
    );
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

fn lunch_conflict() -> postio_model::calendar::EventConflict {
    use postio_model::calendar::{ConflictField, ConflictRow, ConflictSide, FieldValue};
    let row = |field, mine: &str, theirs: &str, both_changed| ConflictRow {
        field,
        mine: FieldValue::Text(mine.to_owned()),
        theirs: FieldValue::Text(theirs.to_owned()),
        both_changed,
        merged: ConflictSide::Mine,
    };
    postio_model::calendar::EventConflict {
        event: EventId::new(2),
        title: "1:1 Ada Moreno".to_owned(),
        server: "Work".to_owned(),
        changed_at: None,
        rows: vec![
            row(ConflictField::Title, "1:1 Ada Moreno", "1:1 Ada", true),
            row(ConflictField::Where, "Room 2", "Room 2", false),
            row(ConflictField::Notes, "Agenda", "Slides", true),
        ],
    }
}

fn conflict_opened() -> (FocusController, Vec<Effect>) {
    let mut focus = FocusController::new(Policy::for_platform(Platform::Freedesktop));
    let _ = focus.handle(Input::Keymap(postio_core::Keymap::resolve_on(
        &postio_config::KeyBindings::default(),
        Platform::Freedesktop,
    )));
    set_clock(&mut focus, 9, 28, 11, 20, 0);
    let _ = focus.handle(Input::CalendarWidth(1440.0));
    let asked = focus.handle_on(Input::Command(CommandId::GoToCalendar), &NoRows);
    let (ticket, _, _, stamp) = range_asked(&asked).expect("the grid reads its range");
    let mut found = store();
    found[1].entry.conflict = true;
    let answered = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::CalendarRange {
                stamp,
                answer: Ok(found),
            },
        ),
        &NoRows,
    );
    let card = drawn(&answered)
        .and_then(|screen| {
            screen
                .columns
                .into_iter()
                .flat_map(|column| column.cards)
                .find(|card| card.cursor)
        })
        .expect("a ringed card");
    assert!(
        format!("{:?}", card.lines).contains("Changed elsewhere too"),
        "{:?}",
        card.lines
    );
    let opened = focus.handle_on(Input::Command(CommandId::OpenMessage), &NoRows);
    let ticket = asks(&opened)
        .into_iter()
        .find_map(|(ticket, request)| {
            matches!(request, Request::EventConflict(event) if event == EventId::new(2))
                .then_some(ticket)
        })
        .expect("Return on a conflicted event reads its conflict");
    let shown = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::EventConflict(Ok(Some(Box::new(lunch_conflict())))),
        ),
        &NoRows,
    );
    (focus, shown)
}

fn resolution(effects: &[Effect]) -> Option<postio_model::calendar::ConflictResolution> {
    asks(effects)
        .into_iter()
        .find_map(|(_, request)| match request {
            Request::ResolveConflict { event, resolution } if event == EventId::new(2) => {
                Some(resolution)
            }
            _ => None,
        })
}

#[test]
fn return_in_month_opens_the_day_even_when_the_last_ringed_event_is_in_conflict() {
    let mut focus = mac();
    let asked = focus.handle_on(Input::Command(CommandId::GoToCalendar), &NoRows);
    let (ticket, _, _, stamp) = range_asked(&asked).expect("the grid reads its range");
    let conflicted = || {
        let mut found = store();
        found[1].entry.conflict = true;
        found
    };
    let plan = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::CalendarRange {
                stamp,
                answer: Ok(conflicted()),
            },
        ),
        &NoRows,
    );
    assert_eq!(
        drawn(&plan).and_then(|screen| ringed(&screen)).as_deref(),
        Some("1:1 Ada Moreno")
    );
    let asked = focus.handle_on(Input::Command(CommandId::CalendarMonth), &NoRows);
    let (ticket, _, _, stamp) = range_asked(&asked).expect("the month is read");
    let _ = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::CalendarRange {
                stamp,
                answer: Ok(conflicted()),
            },
        ),
        &NoRows,
    );

    let opened = focus.handle_on(Input::Command(CommandId::OpenMessage), &NoRows);

    assert!(
        asks(&opened).is_empty(),
        "Month's cursor is a day: nothing of the event is read"
    );
    assert!(drawn(&opened).is_some_and(|screen| screen.day_popover.is_some()));
}

#[test]
fn return_on_a_conflicted_event_opens_the_table_and_its_keys_choose_and_save() {
    use postio_model::calendar::{ConflictField, ConflictResolution, ConflictSide};
    let (mut focus, shown) = conflict_opened();
    let table = drawn(&shown)
        .and_then(|screen| screen.conflict)
        .expect("the table opens over the calendar");
    assert_eq!(table.title, "1:1 Ada Moreno changed in two places");
    assert_eq!(focus.key_context(), KeyContext::CalendarConflict);

    for command in [
        CommandId::ConflictNextField,
        CommandId::ConflictChooseTheirs,
    ] {
        let _ = focus.handle_on(Input::Command(command), &NoRows);
    }
    let saved = focus.handle_on(Input::Command(CommandId::SaveMix), &NoRows);

    assert_eq!(
        resolution(&saved),
        Some(ConflictResolution::Mix(vec![
            (ConflictField::Title, ConflictSide::Mine),
            (ConflictField::Notes, ConflictSide::Theirs),
        ]))
    );
    assert!(drawn(&saved).is_some_and(|screen| screen.conflict.is_none()));
    assert_eq!(focus.key_context(), KeyContext::Calendar);
}

#[test]
fn one_and_two_keep_a_whole_side_and_escape_leaves_the_conflict_standing() {
    use postio_model::calendar::ConflictResolution;
    let (mut focus, _) = conflict_opened();
    let kept = focus.handle_on(Input::Command(CommandId::KeepTheirs), &NoRows);
    assert_eq!(resolution(&kept), Some(ConflictResolution::KeepTheirs));

    let (mut focus, _) = conflict_opened();
    let kept = focus.handle_on(Input::Command(CommandId::KeepMine), &NoRows);
    assert_eq!(resolution(&kept), Some(ConflictResolution::KeepMine));

    let (mut focus, _) = conflict_opened();
    let left = focus.handle_on(Input::Command(CommandId::Back), &NoRows);
    assert_eq!(resolution(&left), None);
    assert!(drawn(&left).is_some_and(|screen| screen.conflict.is_none()));
    assert_eq!(
        focus.section(),
        Section::Calendar,
        "Escape closes only the table"
    );
}

#[test]
fn a_choice_made_before_escape_is_still_there_when_the_table_opens_again() {
    use postio_model::calendar::{ConflictField, ConflictResolution, ConflictSide};
    let (mut focus, _) = conflict_opened();
    let _ = focus.handle_on(Input::Command(CommandId::ConflictChooseTheirs), &NoRows);
    let _ = focus.handle_on(Input::Command(CommandId::Back), &NoRows);
    let opened = focus.handle_on(Input::Command(CommandId::OpenMessage), &NoRows);
    let ticket = asks(&opened)
        .into_iter()
        .find_map(|(ticket, request)| {
            matches!(request, Request::EventConflict(_)).then_some(ticket)
        })
        .expect("the conflict is read again");
    let shown = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::EventConflict(Ok(Some(Box::new(lunch_conflict())))),
        ),
        &NoRows,
    );
    assert!(
        drawn(&shown)
            .and_then(|screen| screen.conflict)
            .is_some_and(|table| table.keys.iter().any(|hint| hint.label == "decide later")),
        "the bar under the table teaches its own keys"
    );
    let saved = focus.handle_on(Input::Command(CommandId::SaveMix), &NoRows);
    assert_eq!(
        resolution(&saved),
        Some(ConflictResolution::Mix(vec![
            (ConflictField::Title, ConflictSide::Theirs),
            (ConflictField::Notes, ConflictSide::Mine),
        ]))
    );
}

fn invited_store() -> Vec<RangeOccurrence> {
    let mut found = store();
    found[2].entry.my_partstat = Some("NEEDS-ACTION".to_owned());
    found.push(event(8, local(9, 28, 14, 30), 30, "Platform sync"));
    found
}

fn gtk_invited() -> FocusController {
    let mut focus = FocusController::new(Policy::for_platform(Platform::Freedesktop));
    let _ = focus.handle(Input::Keymap(postio_core::Keymap::resolve_on(
        &postio_config::KeyBindings::default(),
        Platform::Freedesktop,
    )));
    set_clock(&mut focus, 9, 28, 11, 20, 0);
    let _ = focus.handle(Input::CalendarWidth(1440.0));
    let asked = focus.handle_on(Input::Command(CommandId::GoToCalendar), &NoRows);
    let (ticket, _, _, stamp) = range_asked(&asked).expect("the range is read");
    let _ = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::CalendarRange {
                stamp,
                answer: Ok(invited_store()),
            },
        ),
        &NoRows,
    );
    let walked = focus.handle_on(Input::Command(CommandId::NextMessage), &NoRows);
    assert_eq!(
        drawn(&walked).as_ref().and_then(ringed).as_deref(),
        Some("Harbor API review ?"),
        "an invitation's card says it is one"
    );
    focus
}

fn detail_asked(effects: &[Effect]) -> Option<(Ticket, EventId, u64)> {
    asks(effects)
        .into_iter()
        .find_map(|(ticket, request)| match request {
            Request::EventDetail { cursor, stamp } => Some((ticket, cursor.event, stamp)),
            _ => None,
        })
}

fn detail_of(
    found: &RangeOccurrence,
    invitation: Option<i64>,
) -> postio_model::calendar::EventDetail {
    let address = |name: &str, text: &str| postio_model::EmailAddress::new(Some(name), text);
    postio_model::calendar::EventDetail {
        entry: found.entry.clone(),
        notes: String::new(),
        organiser: Some(address("Lena Park", "lena@example.com")),
        attendees: vec![(
            address("Ben Adeyemi", "ben@example.com"),
            postio_model::calendar::Participation::Accepted,
        )],
        zone: None,
        repeat: None,
        minutes_before: Vec::new(),
        writable: true,
        role: postio_model::calendar::EventRole::Alone,
        invitation: invitation.map(postio_model::ids::MessageId::new),
        related: Vec::new(),
        call: None,
        private_note: None,
    }
}

fn read_detail(
    focus: &mut FocusController,
    effects: &[Effect],
    invitation: Option<i64>,
) -> Vec<Effect> {
    let (ticket, event, stamp) = detail_asked(effects).expect("the ringed event is read");
    let found = invited_store()
        .into_iter()
        .find(|found| found.entry.event == event)
        .expect("in the store");
    focus.handle_on(
        Input::Reply(
            ticket,
            Reply::EventDetail {
                stamp,
                answer: Ok(Some(Box::new(detail_of(&found, invitation)))),
            },
        ),
        &NoRows,
    )
}

#[test]
fn day_s_panel_describes_the_ringed_event_and_follows_the_ring() {
    let mut focus = gtk();
    let day = run(&mut focus, CommandId::CalendarDay);
    let (_, event, _) = detail_asked(&day).expect("Day reads the ringed event");
    assert_eq!(event, EventId::new(2));
    assert_eq!(
        drawn(&day).expect("Day").detail,
        None,
        "nothing stale meanwhile"
    );
    let panel = drawn(&read_detail(&mut focus, &day, None))
        .and_then(|screen| screen.detail)
        .expect("the panel");
    assert_eq!(panel.title, "1:1 Ada Moreno");
    assert_eq!(panel.countdown.as_deref(), Some("ends in 25m"));

    let walked = focus.handle_on(Input::Command(CommandId::NextMessage), &NoRows);
    let (_, event, _) = detail_asked(&walked).expect("the next event is read");
    assert_eq!(event, EventId::new(3));
    let panel = drawn(&read_detail(&mut focus, &walked, None))
        .and_then(|screen| screen.detail)
        .expect("the panel");
    assert_eq!(panel.title, "Harbor API review");
    assert_eq!(panel.countdown.as_deref(), Some("starts in 2h 40m"));
}

#[test]
fn plan_reads_no_detail_until_it_is_wanted() {
    let mut focus = gtk();
    let walked = focus.handle_on(Input::Command(CommandId::NextMessage), &NoRows);
    assert_eq!(detail_asked(&walked), None);
}

#[test]
fn return_on_an_unanswered_invitation_opens_its_popover_and_escape_closes_only_it() {
    let mut focus = gtk_invited();
    let opened = focus.handle_on(Input::Command(CommandId::OpenMessage), &NoRows);
    let screen = drawn(&read_detail(&mut focus, &opened, Some(42))).expect("drawn");
    assert_eq!(screen.view, GridView::Plan, "an invitation opens no Day");
    let popover = screen.invitation.expect("the popover");
    assert_eq!(popover.title, "Harbor API review");
    assert_eq!(
        popover
            .overlaps
            .iter()
            .map(|overlap| (overlap.title.as_str(), overlap.mine))
            .collect::<Vec<_>>(),
        [("Platform sync", true)]
    );
    assert_eq!(
        screen.footer[0].label, "accept",
        "the footer is the popover's"
    );

    let closed = drawn(&focus.handle_on(Input::Command(CommandId::Back), &NoRows)).expect("drawn");
    assert_eq!(closed.invitation, None);
    assert_eq!(closed.view, GridView::Plan);
    assert_eq!(
        focus.section(),
        Section::Calendar,
        "Escape closed only the popover"
    );
}

#[test]
fn y_alt_y_and_shift_y_answer_through_the_invitation_s_message() {
    for id in [
        CommandId::AcceptInvite,
        CommandId::TentativeInvite,
        CommandId::DeclineInvite,
    ] {
        let mut focus = gtk_invited();
        let opened = focus.handle_on(Input::Command(CommandId::OpenMessage), &NoRows);
        let _ = read_detail(&mut focus, &opened, Some(42));
        let effects = focus.handle_on(Input::Command(id), &NoRows);
        assert_eq!(
            posted(&effects),
            [
                postio_core::command::answer_invite(
                    id,
                    Some(postio_model::ids::MessageId::new(42))
                )
                .expect("an answer")
            ],
            "{id:?}"
        );
        assert_eq!(
            drawn(&effects).expect("drawn").invitation,
            None,
            "{id:?} closes it"
        );
    }
}

#[test]
fn y_on_a_ringed_invitation_in_plan_reads_it_then_answers() {
    let mut focus = gtk_invited();
    let asked = focus.handle_on(Input::Command(CommandId::AcceptInvite), &NoRows);
    assert!(
        posted(&asked).is_empty(),
        "nothing is answered before it is read"
    );
    let answered = read_detail(&mut focus, &asked, Some(42));
    assert_eq!(
        posted(&answered),
        [postio_core::Command::AcceptInvite {
            message: Some(postio_model::ids::MessageId::new(42))
        }]
    );
}

fn toasts(effects: &[Effect]) -> Vec<String> {
    shown(effects)
        .into_iter()
        .filter_map(|intent| match intent {
            Intent::Toast { text, .. } => Some(text),
            _ => None,
        })
        .collect()
}

#[test]
fn an_invitation_that_came_without_mail_is_answered_through_its_event() {
    let mut focus = gtk_invited();
    let asked = focus.handle_on(Input::Command(CommandId::AcceptInvite), &NoRows);
    let answered = read_detail(&mut focus, &asked, None);
    let [postio_core::Command::AcceptEvent { event }] = &posted(&answered)[..] else {
        panic!("one answer, through the event: {:?}", posted(&answered));
    };
    assert_eq!(event.occurrence.event, EventId::new(3));
    assert!(toasts(&answered).is_empty(), "{:?}", toasts(&answered));
}

#[test]
fn y_on_one_s_own_event_says_there_is_nothing_to_answer() {
    let mut focus = gtk();
    let effects = focus.handle_on(Input::Command(CommandId::AcceptInvite), &NoRows);
    assert!(posted(&effects).is_empty());
    assert_eq!(
        toasts(&effects),
        ["1:1 Ada Moreno is not an invitation, so there is nothing to answer"]
    );
}

#[test]
fn v_in_the_popover_moves_the_overlapping_event_the_person_organises() {
    let mut focus = gtk_invited();
    let opened = focus.handle_on(Input::Command(CommandId::OpenMessage), &NoRows);
    let _ = read_detail(&mut focus, &opened, Some(42));
    let _ = focus.handle_on(Input::Command(CommandId::MoveEvent), &NoRows);
    let _ = focus.handle(Input::EventEditorTyped {
        field: postio_ui::calendar::editor::EditorField::Starts,
        text: "tomorrow".to_owned(),
    });
    let moved = focus.handle_on(Input::Command(CommandId::OpenMessage), &NoRows);
    let [postio_core::Command::MoveEventTo { event, .. }] = &posted(&moved)[..] else {
        panic!("one move, got {:?}", posted(&moved));
    };
    assert_eq!(
        event.occurrence.event,
        EventId::new(8),
        "it moves Platform sync, the person's own, not the invitation"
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

fn sync_asked(effects: &[Effect]) -> Option<(Ticket, u64)> {
    asks(effects)
        .into_iter()
        .find_map(|(ticket, request)| match request {
            Request::CalendarSync { stamp } | Request::SyncCalendarsNow { stamp } => {
                Some((ticket, stamp))
            }
            _ => None,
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
    let (ticket, sync_stamp) = sync_asked(&opened).expect("the pane reads each account's sync");
    let answered = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::CalendarSync {
                stamp: sync_stamp,
                answer: Ok(vec![broken_sync(account)]),
            },
        ),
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
        matches!(&asks(&asked)[..], [(_, Request::SyncCalendarsNow { .. })]),
        "Sync now is one request, never a wait: {:?}",
        asks(&asked)
    );
}

#[test]
fn a_broken_account_is_named_in_the_toolbar_until_a_round_fixes_it() {
    let mut focus = gtk();
    let account = postio_model::AccountId::new(7);
    let heard = focus.handle_on(Input::Event(postio_core::Event::CalendarChanged), &NoRows);
    let (ticket, sync_stamp) = sync_asked(&heard).expect("a change reads the sync again");
    let read = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::CalendarSync {
                stamp: sync_stamp,
                answer: Ok(vec![broken_sync(account)]),
            },
        ),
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
        Input::Reply(
            ticket,
            Reply::CalendarSync {
                stamp: sync_stamp,
                answer: Ok(vec![broken_sync(account)]),
            },
        ),
        &NoRows,
    );
    assert_eq!(trouble_shown(&again), None, "said once, not every round");

    let fixed = postio_model::calendar::CalendarSync {
        trouble: None,
        ..broken_sync(account)
    };
    let told = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::CalendarSync {
                stamp: sync_stamp,
                answer: Ok(vec![fixed]),
            },
        ),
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

#[test]
fn a_reminder_s_open_shows_its_event_in_day_from_mail() {
    let mut focus = FocusController::new(Policy::for_platform(Platform::Freedesktop));
    set_clock(&mut focus, 9, 28, 11, 20, 0);
    let _ = focus.handle(Input::CalendarWidth(1440.0));
    assert_eq!(focus.section(), Section::Mail);

    let asked = focus.handle_on(
        Input::ReminderOpened {
            event: EventId::new(3),
            starts: local(9, 28, 14, 0),
        },
        &NoRows,
    );
    assert_eq!(sections(&asked), [Section::Calendar]);
    let screen = drawn(&answer(&mut focus, &asked)).expect("drawn");
    assert_eq!(screen.view, GridView::Day);
    assert_eq!(screen.anchor, day_number(date(9, 28)));
    assert_eq!(ringed(&screen).as_deref(), Some("Harbor API review"));
}

#[test]
fn a_reminder_s_snooze_asks_the_host_to_remind_again_later() {
    let mut focus = gtk();
    let due = local(9, 28, 13, 50);
    let asked = focus.handle_on(
        Input::ReminderSnoozed {
            event: EventId::new(3),
            starts: local(9, 28, 14, 0),
            due,
        },
        &NoRows,
    );
    let snoozed: Vec<_> = asks(&asked)
        .into_iter()
        .filter_map(|(_, request)| match request {
            Request::SnoozeReminder { event, starts, due } => Some((event, starts, due)),
            _ => None,
        })
        .collect();
    assert_eq!(
        snoozed,
        [(EventId::new(3), local(9, 28, 14, 0), due)],
        "one snooze, for that alarm"
    );
    assert!(sections(&asked).is_empty(), "snoozing opens nothing");
}

#[test]
fn r_offers_the_next_free_slots_of_the_event_s_length_and_return_moves_it_to_the_first() {
    let mut focus = gtk();
    let opened = focus.handle_on(Input::Command(CommandId::RescheduleEvent), &NoRows);
    let mover = editor_of(&opened).expect("the move prompt, filled in");
    let zone = jiff::tz::TimeZone::system();
    let first = postio_ui::calendar::editor::start_text(local(9, 28, 11, 30), &zone);
    assert!(
        mover.fields.iter().any(|(field, text)| *field
            == postio_ui::calendar::editor::EditorField::Starts
            && *text == first),
        "the first free half hour after now, with the 1:1 itself not in the way: {:?}",
        mover.fields
    );
    assert_eq!(mover.suggestions.len(), 3, "{:?}", mover.suggestions);
    assert!(
        asks(&opened)
            .iter()
            .all(|(_, request)| !matches!(request, Request::Post(_))),
        "nothing moves until it is confirmed"
    );

    let _ = read_as(
        &mut focus,
        &opened,
        postio_model::calendar::EventRole::Alone,
    );
    let effects = focus.handle_on(Input::Command(CommandId::OpenMessage), &NoRows);
    let [postio_core::Command::MoveEventTo { start, .. }] = &posted(&effects)[..] else {
        panic!("one move: {:?}", posted(&effects));
    };
    assert_eq!(*start, local(9, 28, 11, 30));
}

#[test]
fn r_never_offers_the_event_s_own_time_and_tab_steps_through_the_offers() {
    let mut focus = gtk();
    let zone = jiff::tz::TimeZone::system();
    let _ = focus.handle_on(Input::Command(CommandId::NextMessage), &NoRows);
    let opened = focus.handle_on(Input::Command(CommandId::RescheduleEvent), &NoRows);
    let offers = editor_of(&opened).expect("the prompt").suggestions;
    let own = postio_ui::calendar::editor::start_text(local(9, 28, 14, 0), &zone);
    assert!(!offers.contains(&own), "{offers:?}");

    let starts = |effects: &[Effect]| {
        editor_of(effects)
            .and_then(|view| {
                view.fields
                    .into_iter()
                    .find(|(field, _)| *field == postio_ui::calendar::editor::EditorField::Starts)
            })
            .map(|(_, text)| text)
    };
    let second = focus.handle_on(Input::EventEditorNextOffer, &NoRows);
    assert_eq!(starts(&second).as_ref(), offers.get(1));
    let _ = focus.handle_on(Input::EventEditorNextOffer, &NoRows);
    let wrapped = focus.handle_on(Input::EventEditorNextOffer, &NoRows);
    assert_eq!(starts(&wrapped).as_ref(), offers.first(), "and round again");
    assert!(
        editor_of(&wrapped)
            .is_some_and(|view| view.keys.iter().any(|hint| hint.label == "next free time")),
        "Tab is taught"
    );
}

#[test]
fn free_times_are_never_offered_before_the_days_that_were_read() {
    let mut focus = gtk();
    let moved = run(&mut focus, CommandId::CalendarNextDay);
    let _ = moved;
    let opened = focus.handle_on(Input::Command(CommandId::RescheduleEvent), &NoRows);
    let offers = editor_of(&opened).expect("the prompt").suggestions;
    let zone = jiff::tz::TimeZone::system();
    let today = postio_ui::calendar::editor::start_text(local(9, 28, 11, 30), &zone);
    assert!(
        !offers.iter().any(|offer| offer.starts_with("28 Sep")),
        "today was not read, so none of its times is offered as free: {offers:?} (not {today})"
    );
}

#[test]
fn mod_j_opens_the_ringed_event_s_call_in_the_browser_and_says_when_there_is_none() {
    let mut focus = gtk();
    let joined = |focus: &mut FocusController, call: Option<&str>| {
        let asked = focus.handle_on(Input::Command(CommandId::JoinCall), &NoRows);
        let [(ticket, Request::EventDetail { stamp, .. })] = asks(&asked)[..] else {
            panic!("the event is read first: {asked:?}");
        };
        let mut detail = detail_as(postio_model::calendar::EventRole::Alone);
        detail.call = call.map(str::to_owned);
        focus.handle_on(
            Input::Reply(
                ticket,
                Reply::EventDetail {
                    stamp,
                    answer: Ok(Some(Box::new(detail))),
                },
            ),
            &NoRows,
        )
    };

    let opened = joined(&mut focus, Some("https://meet.google.com/abc-defg-hij"));
    assert!(
        shown(&opened).iter().any(|intent| matches!(
            intent,
            Intent::OpenInBrowser(url) if url == "https://meet.google.com/abc-defg-hij"
        )),
        "{opened:?}"
    );

    let none = joined(&mut focus, None);
    assert!(
        shown(&none).iter().any(|intent| matches!(
            intent,
            Intent::Toast { text, .. } if text == "This event has no call link"
        )),
        "{none:?}"
    );
}

#[test]
fn return_in_the_invitation_popover_opens_its_message_in_mail() {
    let mut focus = gtk_invited();
    let opened = focus.handle_on(Input::Command(CommandId::OpenMessage), &NoRows);
    let screen = drawn(&read_detail(&mut focus, &opened, Some(42))).expect("drawn");
    assert!(screen.invitation.is_some(), "the popover first");

    let mail = focus.handle_on(Input::Command(CommandId::OpenMessage), &NoRows);
    assert!(
        asks(&mail).iter().any(
            |(_, request)| matches!(request, Request::FindMessage(found) if found.get() == 42)
        ),
        "the invitation's message is found: {:?}",
        asks(&mail)
    );
    assert_eq!(focus.section(), Section::Mail, "and shown in Mail");
}

#[test]
fn turning_an_account_s_calendars_off_asks_the_host_then_reads_the_pane_again() {
    let mut focus = gtk();
    let _ = focus.handle_on(Input::CalendarsSettingsOpened, &NoRows);
    let account = postio_model::AccountId::new(3);

    let asked = focus.handle_on(Input::CalendarsTurnOff(account), &NoRows);
    let (ticket, turned) = asks(&asked)
        .into_iter()
        .find_map(|(ticket, request)| match request {
            Request::TurnOffCalendars(turned) => Some((ticket, turned)),
            _ => None,
        })
        .expect("the host is asked");
    assert_eq!(turned, account);

    let done = focus.handle_on(Input::Reply(ticket, Reply::TurnedOff(Ok(()))), &NoRows);
    assert!(
        offers_asked(&done).is_some(),
        "the account goes back among those without calendars"
    );
    assert!(
        calendars_asked(&done).is_some(),
        "its calendars leave the list"
    );
}

#[test]
fn a_sync_read_answered_after_a_newer_one_is_not_drawn() {
    let mut focus = gtk();
    let account = postio_model::AccountId::new(7);
    let opened = focus.handle_on(Input::CalendarsSettingsOpened, &NoRows);
    let (older, older_stamp) = sync_asked(&opened).expect("the pane reads the sync");
    let heard = focus.handle_on(Input::Event(postio_core::Event::CalendarChanged), &NoRows);
    let (newer, newer_stamp) = sync_asked(&heard).expect("a change reads it again");

    let _ = focus.handle_on(
        Input::Reply(
            newer,
            Reply::CalendarSync {
                stamp: newer_stamp,
                answer: Ok(Vec::new()),
            },
        ),
        &NoRows,
    );
    let late = focus.handle_on(
        Input::Reply(
            older,
            Reply::CalendarSync {
                stamp: older_stamp,
                answer: Ok(vec![broken_sync(account)]),
            },
        ),
        &NoRows,
    );
    assert_eq!(
        settings_shown(&late),
        None,
        "the account turned off in between stays gone"
    );
}

#[test]
fn the_keyboard_sheet_opens_over_the_grids() {
    let mut focus = gtk();

    let effects = run(&mut focus, CommandId::CheatSheet);

    assert!(
        shown(&effects)
            .iter()
            .any(|intent| matches!(intent, Intent::OpenKeyMap)),
        "{effects:?}"
    );
}

#[test]
fn p_reads_the_event_then_offers_a_guest_free_times_and_return_proposes_the_first() {
    let mut focus = gtk();
    let asked = focus.handle_on(Input::Command(CommandId::ProposeTime), &NoRows);
    assert!(
        editor_of(&asked).is_none(),
        "who organises it is read first"
    );
    let read = read_as(
        &mut focus,
        &asked,
        postio_model::calendar::EventRole::Guest {
            organiser: postio_model::EmailAddress::new(Some("Lena Park"), "lena@example.com"),
        },
    );
    let prompt = editor_of(&read).expect("the prompt, filled in");
    assert_eq!(
        prompt.heading,
        "Propose a new time for 1:1 Ada Moreno to Lena Park"
    );
    assert_eq!(prompt.suggestions.len(), 3, "{:?}", prompt.suggestions);
    assert!(
        prompt.keys.iter().any(|hint| hint.label == "send by email"),
        "Return says it sends mail: {:?}",
        prompt.keys
    );

    let effects = focus.handle_on(Input::Command(CommandId::OpenMessage), &NoRows);
    let [
        postio_core::Command::ProposeTime {
            event: Some(event),
            start: Some(start),
        },
    ] = &posted(&effects)[..]
    else {
        panic!("one proposal and no move: {:?}", posted(&effects));
    };
    assert_eq!(event.occurrence.event, EventId::new(2));
    assert_eq!(*start, local(9, 28, 11, 30));
}

#[test]
fn p_on_the_person_s_own_event_says_to_move_it() {
    let mut focus = gtk();
    let asked = focus.handle_on(Input::Command(CommandId::ProposeTime), &NoRows);
    let read = read_as(&mut focus, &asked, organises());
    assert!(editor_of(&read).is_none(), "no proposal prompt");
    assert!(
        shown(&read).iter().any(|intent| matches!(
            intent,
            Intent::Toast { text, .. } if text == "This event is yours, so move it with v instead"
        )),
        "{read:?}"
    );
}

#[test]
fn v_on_a_guest_s_event_proposes_a_time_rather_than_moving_it() {
    let mut focus = gtk();
    let asked = focus.handle_on(Input::Command(CommandId::MoveEvent), &NoRows);
    let read = read_as(
        &mut focus,
        &asked,
        postio_model::calendar::EventRole::Guest {
            organiser: postio_model::EmailAddress::new(Some("Lena Park"), "lena@example.com"),
        },
    );

    let prompt = editor_of(&read).expect("the prompt");

    assert_eq!(
        prompt.heading,
        "Propose a new time for 1:1 Ada Moreno to Lena Park"
    );
}

#[test]
fn v_on_the_person_s_own_event_still_moves_it() {
    let mut focus = gtk();
    let asked = focus.handle_on(Input::Command(CommandId::MoveEvent), &NoRows);
    let read = read_as(&mut focus, &asked, organises());

    let prompt = editor_of(&read).expect("the move prompt");

    assert!(!prompt.heading.starts_with("Propose"), "{}", prompt.heading);
}

#[test]
fn delete_on_a_guest_s_event_declines_it_so_the_organiser_hears() {
    let mut focus = gtk();
    let asked = focus.handle_on(Input::Command(CommandId::Delete), &NoRows);
    let read = read_as(
        &mut focus,
        &asked,
        postio_model::calendar::EventRole::Guest {
            organiser: postio_model::EmailAddress::new(Some("Lena Park"), "lena@example.com"),
        },
    );

    assert!(
        matches!(
            &posted(&read)[..],
            [postio_core::Command::DeclineEvent { .. }]
        ),
        "{:?}",
        posted(&read)
    );
}

#[test]
fn clicking_a_cell_of_the_table_chooses_that_side_for_that_field() {
    use postio_model::calendar::{ConflictField, ConflictResolution, ConflictSide};
    let (mut focus, _) = conflict_opened();

    let _ = focus.handle_on(Input::ConflictPick(2, ConflictSide::Theirs), &NoRows);
    let unchanged = focus.handle_on(Input::ConflictPick(1, ConflictSide::Theirs), &NoRows);
    let saved = focus.handle_on(Input::Command(CommandId::SaveMix), &NoRows);

    assert!(
        drawn(&unchanged).is_some_and(|screen| screen.conflict.is_some()),
        "a field both sides agree on offers nothing to choose"
    );
    assert_eq!(
        resolution(&saved),
        Some(ConflictResolution::Mix(vec![
            (ConflictField::Title, ConflictSide::Mine),
            (ConflictField::Notes, ConflictSide::Theirs),
        ]))
    );
}
