use crate::search_support::{List, asks, results_view, settle, shown};
use postio_config::paths::Platform;
use postio_core::CommandId;
use postio_focus::{
    BarMode, CalendarView, Effect, FocusController, Input, Intent, NoRows, Placement, Policy,
    Reply, Request, SurfaceKind,
};
use postio_model::calendar::{AgendaAnchor, AgendaEntry, EditScope, EventDetail, EventStatus};
use postio_model::ids::{CalendarId, EventId};
use postio_search::results::ResultsTab;
use postio_ui::calendar::AgendaRow;
use postio_ui::calendar::editor::EditorField;
use postio_ui::keymap::KeyContext;

fn local(day: u32, hour: u32) -> jiff::Timestamp {
    jiff::civil::datetime(2026, 11, day as i8, hour as i8, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .unwrap()
        .timestamp()
}

fn stamp(day: u32, hour: u32) -> jiff::Timestamp {
    local(day, hour)
}

fn linux() -> FocusController {
    let mut policy = Policy::for_platform(Platform::Freedesktop);
    policy.caps.calendar_grids = false;
    let mut focus = FocusController::new(policy);
    let _ = focus.handle(Input::Keymap(postio_core::Keymap::resolve_on(
        &postio_config::KeyBindings::default(),
        Platform::Freedesktop,
    )));
    let noon = jiff::civil::datetime(2026, 11, 24, 12, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .unwrap();
    let _ = focus.handle(Input::Clock(Some(noon)));
    focus
}

fn entry(id: i64, start: jiff::Timestamp, title: &str) -> AgendaEntry {
    AgendaEntry {
        event: EventId::new(id),
        calendar: CalendarId::new(1),
        calendar_name: "On this computer".to_owned(),
        colour: None,
        title: title.to_owned(),
        location: String::new(),
        start,
        end: start + jiff::SignedDuration::from_mins(30),
        all_day: false,
        floating: false,
        recurrence_id: None,
        status: EventStatus::Confirmed,
        my_partstat: None,
        queued: false,
        conflict: false,
    }
}

fn run(focus: &mut FocusController, command: CommandId) -> Vec<Effect> {
    focus.handle_on(Input::Command(command), &NoRows)
}

fn frame(effects: &[Effect]) -> Option<CalendarView> {
    shown(effects)
        .into_iter()
        .rev()
        .find_map(|intent| match intent {
            Intent::Calendar(view) => Some(*view),
            _ => None,
        })
}

fn ringed(view: &CalendarView) -> String {
    match &view.rows[view.cursor.expect("a cursor")] {
        AgendaRow::Occurrence(row) => row.title.clone(),
        AgendaRow::Day { label, .. } => panic!("the ring is on a heading, {label}"),
    }
}

fn page_asked(effects: &[Effect]) -> (postio_focus::Ticket, AgendaAnchor, u64, Placement) {
    asks(effects)
        .into_iter()
        .find_map(|(ticket, request)| match request {
            Request::AgendaPage {
                anchor,
                stamp,
                placement,
                ..
            } => Some((ticket, anchor, stamp, placement)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("a page is asked for: {effects:?}"))
}

fn answer(focus: &mut FocusController, effects: &[Effect], page: Vec<AgendaEntry>) -> Vec<Effect> {
    let (ticket, _, stamp, placement) = page_asked(effects);
    focus.handle_on(
        Input::Reply(
            ticket,
            Reply::AgendaPage {
                stamp,
                placement,
                answer: Ok(page),
            },
        ),
        &NoRows,
    )
}

fn today() -> Vec<AgendaEntry> {
    vec![
        entry(1, local(24, 9), "Standup"),
        entry(2, local(24, 14), "Review"),
        entry(3, local(25, 9), "Standup"),
        entry(4, local(26, 11), "Dentist"),
    ]
}

fn opened() -> (FocusController, CalendarView) {
    let mut focus = linux();
    let asked = run(&mut focus, CommandId::GoToCalendar);
    let view = frame(&answer(&mut focus, &asked, today())).expect("drawn");
    (focus, view)
}

#[test]
fn g_e_opens_agenda_on_today_with_the_ring_on_the_next_event_not_over() {
    let mut focus = linux();
    let asked = run(&mut focus, CommandId::GoToCalendar);
    let (_, anchor, _, placement) = page_asked(&asked);

    assert_eq!(anchor, AgendaAnchor::From(stamp(24, 0)));
    assert_eq!(placement, Placement::Replace);
    assert_eq!(focus.key_context(), KeyContext::Calendar);

    let view = frame(&answer(&mut focus, &asked, today())).expect("drawn");
    assert_eq!(ringed(&view), "Review", "Standup at 09:00 is over by noon");
}

#[test]
fn j_and_k_walk_the_occurrences_and_pass_over_headings() {
    let (mut focus, _) = opened();

    let view = frame(&run(&mut focus, CommandId::NextMessage)).expect("redrawn");
    assert_eq!(ringed(&view), "Standup");
    assert!(matches!(
        view.rows[view.cursor.unwrap() - 1],
        AgendaRow::Day { .. }
    ));
    let view = frame(&run(&mut focus, CommandId::PrevMessage)).expect("redrawn");
    assert_eq!(ringed(&view), "Review");
}

#[test]
fn the_walk_near_the_end_asks_for_the_next_page_and_moves_on_into_it() {
    let mut focus = linux();
    let asked = run(&mut focus, CommandId::GoToCalendar);
    let first: Vec<AgendaEntry> = (0..50)
        .map(|n| {
            entry(
                n,
                local(24, 13) + jiff::SignedDuration::from_hours(n),
                "Slot",
            )
        })
        .collect();
    let mut drawn = answer(&mut focus, &asked, first);
    for _ in 0..45 {
        drawn = run(&mut focus, CommandId::NextMessage);
        if asks(&drawn).iter().any(|(_, request)| {
            matches!(
                request,
                Request::AgendaPage {
                    placement: Placement::After,
                    ..
                }
            )
        }) {
            break;
        }
    }
    let (_, anchor, _, placement) = page_asked(&drawn);
    assert_eq!(placement, Placement::After);
    assert!(matches!(anchor, AgendaAnchor::After(_)));

    let more = (50..60)
        .map(|n| {
            entry(
                n,
                local(24, 13) + jiff::SignedDuration::from_hours(n),
                "Later",
            )
        })
        .collect();
    let _ = answer(&mut focus, &drawn, more);
    let view = frame(&run(&mut focus, CommandId::LastMessage)).expect("redrawn");
    assert_eq!(ringed(&view), "Later");
}

#[test]
fn brackets_move_a_week_and_t_comes_back_to_today() {
    let (mut focus, _) = opened();

    let (_, anchor, _, _) = page_asked(&run(&mut focus, CommandId::CalendarNext));
    let december = jiff::civil::datetime(2026, 12, 1, 0, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .unwrap();
    assert_eq!(anchor, AgendaAnchor::From(december.timestamp()));
    let (_, anchor, _, _) = page_asked(&run(&mut focus, CommandId::CalendarToday));
    assert_eq!(anchor, AgendaAnchor::From(stamp(24, 0)));
}

#[test]
fn return_opens_the_event_and_escape_climbs_back_to_the_inbox() {
    let (mut focus, view) = opened();
    let ringed_before = ringed(&view);

    let asked = run(&mut focus, CommandId::OpenMessage);
    let [(ticket, Request::EventDetail { cursor, stamp })] = asks(&asked)[..] else {
        panic!("the event is read: {asked:?}");
    };
    assert_eq!(cursor.event, EventId::new(2));
    let detail = EventDetail {
        entry: entry(2, local(24, 14), "Review"),
        notes: "Bring the numbers.".to_owned(),
        organiser: None,
        attendees: Vec::new(),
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
    let open = frame(&effects)
        .expect("redrawn")
        .open
        .expect("the event is open");
    assert_eq!(
        (open.title.as_str(), open.notes.as_str()),
        ("Review", "Bring the numbers.")
    );

    let view = frame(&run(&mut focus, CommandId::Back)).expect("redrawn");
    assert!(view.open.is_none());
    assert_eq!(ringed(&view), ringed_before);

    let effects = run(&mut focus, CommandId::Back);
    assert!(shown(&effects).contains(&Intent::CloseSurface(SurfaceKind::Calendar)));
    assert_eq!(focus.key_context(), KeyContext::List);
}

#[test]
fn a_mail_destination_leaves_calendar_for_it() {
    let (mut focus, _) = opened();

    let effects = run(&mut focus, CommandId::GoToInbox);

    assert!(shown(&effects).contains(&Intent::CloseSurface(SurfaceKind::Calendar)));
    assert_eq!(focus.key_context(), KeyContext::List);
}

#[test]
fn an_empty_range_says_so() {
    let mut focus = linux();
    let asked = run(&mut focus, CommandId::GoToCalendar);

    let view = frame(&answer(&mut focus, &asked, Vec::new())).expect("drawn");

    assert_eq!(view.empty.as_deref(), Some("Nothing on these weeks."));
    assert_eq!(view.cursor, None);
}

fn events_asked(effects: &[Effect]) -> (postio_focus::Ticket, String, u64) {
    asks(effects)
        .into_iter()
        .find_map(|(ticket, request)| match request {
            Request::EventSearch { text, stamp, .. } => Some((ticket, text, stamp)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("the events are searched: {effects:?}"))
}

fn events_found(
    focus: &mut FocusController,
    effects: &[Effect],
    found: Vec<AgendaEntry>,
    ignored: &[&str],
) -> Vec<Effect> {
    let (ticket, _, stamp) = events_asked(effects);
    focus.handle_on(
        Input::Reply(
            ticket,
            Reply::EventSearch {
                stamp,
                answer: Ok((
                    found,
                    ignored.iter().map(|word| (*word).to_owned()).collect(),
                )),
            },
        ),
        &NoRows,
    )
}

fn searched(focus: &mut FocusController, words: &str) -> Vec<Effect> {
    let _ = run(focus, CommandId::Search);
    let _ = focus.handle_on(
        Input::Typed {
            text: words.to_owned(),
        },
        &NoRows,
    );
    run(focus, CommandId::ShowAllResults)
}

fn events_tab(view: &postio_focus::ResultsView) -> postio_focus::ResultsTabView {
    view.tabs
        .iter()
        .find(|tab| tab.tab == ResultsTab::Events)
        .cloned()
        .unwrap_or_else(|| panic!("an Events tab: {:?}", view.tabs))
}

#[test]
fn slash_in_calendar_opens_the_command_bar_and_escape_comes_back_to_the_agenda() {
    let (mut focus, _) = opened();

    let effects = run(&mut focus, CommandId::Search);
    assert!(
        shown(&effects).iter().any(|intent| matches!(
            intent,
            Intent::OpenBar {
                mode: BarMode::Search,
                ..
            }
        )),
        "the one search box: {effects:?}"
    );
    assert!(
        !shown(&effects).contains(&Intent::CloseSurface(SurfaceKind::Calendar)),
        "the agenda stays under the bar"
    );
    assert_eq!(focus.key_context(), KeyContext::Search);

    let effects = run(&mut focus, CommandId::Back);
    assert!(shown(&effects).contains(&Intent::CloseSurface(SurfaceKind::Bar)));
    assert_eq!(focus.key_context(), KeyContext::Calendar);
}

#[test]
fn a_search_from_calendar_shows_its_events_and_return_opens_one_in_calendar() {
    let (mut focus, _) = opened();
    let dentist = entry(4, local(26, 11), "Dentist");

    let effects = searched(&mut focus, "dentist has:attachment");
    assert!(
        shown(&effects).contains(&Intent::CloseSurface(SurfaceKind::Calendar)),
        "the results take the main window, as from mail"
    );
    assert_eq!(events_asked(&effects).1, "dentist has:attachment");
    let effects = events_found(&mut focus, &effects, vec![dentist.clone()], &["has"]);
    let view = results_view(&effects).expect("the results drawn");
    let tab = events_tab(&view);
    assert!(
        tab.selected,
        "searched from Calendar, its events come first"
    );
    assert_eq!(tab.count, "1");
    assert_eq!(view.cursor, Some(0));
    assert!(
        view.sub_line
            .contains("has: means nothing for an event, so it narrows nothing"),
        "{}",
        view.sub_line
    );
    let row = focus.result_event(0).expect("the event listed");
    assert_eq!(row.title, "Dentist");
    assert_eq!(row.when, "Thu 26 Nov \u{b7} 11:00");
    assert!(row.focused);
    assert!(focus.result_event(1).is_none());

    let effects = run(&mut focus, CommandId::OpenMessage);
    assert!(frame(&effects).is_some(), "Calendar opens");
    let (_, anchor, _, _) = page_asked(&effects);
    assert_eq!(
        anchor,
        AgendaAnchor::From(stamp(26, 0)),
        "on the event's day"
    );
    let (ticket, stamp) = asks(&effects)
        .into_iter()
        .find_map(|(ticket, request)| match request {
            Request::EventDetail { cursor, stamp } if cursor == dentist.cursor() => {
                Some((ticket, stamp))
            }
            _ => None,
        })
        .expect("the event itself is read");
    let shown_event = frame(&focus.handle_on(
        Input::Reply(
            ticket,
            Reply::EventDetail {
                stamp,
                answer: Ok(Some(Box::new(detail_of(dentist, false)))),
            },
        ),
        &NoRows,
    ))
    .expect("redrawn");
    assert_eq!(shown_event.open.expect("the event shown").title, "Dentist");

    let _ = run(&mut focus, CommandId::Back);
    let effects = run(&mut focus, CommandId::Back);
    assert!(shown(&effects).contains(&Intent::CloseSurface(SurfaceKind::Calendar)));
    assert_eq!(
        focus.key_context(),
        KeyContext::Results,
        "back where the event was found"
    );
}

#[test]
fn a_mail_search_counts_its_events_on_a_tab_of_their_own() {
    let rows = List::of(3);
    let mut focus = linux();

    let effects = searched(&mut focus, "atlas");
    let effects = settle(&mut focus, effects, &rows);
    let effects = events_found(
        &mut focus,
        &effects,
        vec![entry(9, local(27, 10), "Atlas review")],
        &[],
    );
    let view = results_view(&effects).expect("the results drawn");
    assert!(view.tabs[0].selected, "from mail, the threads come first");
    let tab = events_tab(&view);
    assert!(!tab.selected);
    assert_eq!(tab.count, "1");
    assert_eq!(tab.key.as_deref(), Some("ctrl+alt+4"));

    let view = results_view(&run(&mut focus, CommandId::ResultsEvents)).expect("redrawn");
    assert!(events_tab(&view).selected);
    assert_eq!(view.rows, 1);
    assert!(view.groups.is_empty(), "a list, not month groups");
}

#[test]
fn when_mail_finds_nothing_and_an_event_matches_the_event_is_shown() {
    let rows = List::of(3);
    let mut focus = linux();

    let effects = searched(&mut focus, "subject:v4");
    let effects = settle(&mut focus, effects, &rows);
    let effects = events_found(
        &mut focus,
        &effects,
        vec![entry(9, local(27, 10), "Plan v4")],
        &[],
    );
    let view = results_view(&effects).expect("the results drawn");
    assert!(events_tab(&view).selected, "not a page of nothing");
}

#[test]
fn pop_out_moves_calendar_whole_into_its_own_window_and_pop_in_brings_it_back() {
    let (mut focus, _) = opened();
    let _ = run(&mut focus, CommandId::NextMessage);

    let out = run(&mut focus, CommandId::PopOut);
    let shown_out = shown(&out);
    assert!(shown_out.contains(&Intent::CalendarWindow(true)));
    assert!(shown_out.contains(&Intent::CloseSurface(SurfaceKind::Calendar)));
    assert!(shown_out.contains(&Intent::PresentWindow(postio_focus::Window::Calendar)));
    let view = frame(&out).expect("drawn in its window");
    assert!(view.popped);
    assert_eq!(ringed(&view), "Standup", "the ring came along");
    assert_eq!(focus.key_context(), KeyContext::CalendarWindow);

    let back = run(&mut focus, CommandId::PopIn);
    assert!(shown(&back).contains(&Intent::CalendarWindow(false)));
    let view = frame(&back).expect("drawn in the main window");
    assert!(!view.popped);
    assert_eq!(ringed(&view), "Standup");
    assert_eq!(focus.key_context(), KeyContext::Calendar);
}

#[test]
fn escape_at_the_calendar_window_s_root_closes_nothing() {
    let (mut focus, _) = opened();
    let _ = run(&mut focus, CommandId::PopOut);

    let effects = run(&mut focus, CommandId::Back);

    assert!(shown(&effects).is_empty(), "{effects:?}");
    assert_eq!(focus.key_context(), KeyContext::CalendarWindow);
}

#[test]
fn destinations_go_to_the_window_that_shows_them() {
    let (mut focus, _) = opened();
    let _ = run(&mut focus, CommandId::PopOut);

    let effects = run(&mut focus, CommandId::GoToInbox);
    assert!(shown(&effects).contains(&Intent::PresentWindow(postio_focus::Window::Main)));
    assert_eq!(
        focus.key_context(),
        KeyContext::List,
        "the main window has the keyboard"
    );

    let effects = run(&mut focus, CommandId::GoToCalendar);
    assert_eq!(
        shown(&effects),
        [Intent::PresentWindow(postio_focus::Window::Calendar)]
    );
    assert_eq!(focus.key_context(), KeyContext::CalendarWindow);
}

fn focused(focus: &mut FocusController, window: postio_focus::Window) -> Vec<Effect> {
    focus.handle_on(Input::WindowFocused(window), &NoRows)
}

#[test]
fn a_late_main_window_activation_after_g_e_keeps_the_calendar_window_focused() {
    let (mut focus, _) = opened();
    let _ = run(&mut focus, CommandId::PopOut);
    let _ = focused(&mut focus, postio_focus::Window::Calendar);
    let _ = run(&mut focus, CommandId::GoToInbox);
    let _ = run(&mut focus, CommandId::GoToCalendar);

    let effects = focused(&mut focus, postio_focus::Window::Main);

    assert_eq!(focus.focused_window(), postio_focus::Window::Calendar);
    assert_eq!(focus.key_context(), KeyContext::CalendarWindow);
    assert_eq!(
        shown(&effects),
        [Intent::PresentWindow(postio_focus::Window::Calendar)],
        "the Calendar window comes forward again"
    );
}

#[test]
fn a_person_switching_to_the_main_window_gives_it_the_keyboard() {
    let (mut focus, _) = opened();
    let _ = run(&mut focus, CommandId::PopOut);
    let _ = run(&mut focus, CommandId::GoToInbox);
    let _ = focused(&mut focus, postio_focus::Window::Main);
    let _ = run(&mut focus, CommandId::GoToCalendar);

    let effects = focused(&mut focus, postio_focus::Window::Main);

    assert_eq!(focus.focused_window(), postio_focus::Window::Main);
    assert_eq!(focus.key_context(), KeyContext::List);
    assert!(shown(&effects).is_empty(), "{effects:?}");
}

#[test]
fn close_window_pops_calendar_in_closes_a_detached_composer_and_quits_the_main_window() {
    let (mut focus, _) = opened();
    let _ = run(&mut focus, CommandId::PopOut);
    let effects = run(&mut focus, CommandId::CloseWindow);
    assert!(shown(&effects).contains(&Intent::CalendarWindow(false)));
    assert!(!shown(&effects).contains(&Intent::Quit));

    let _ = run(&mut focus, CommandId::Back);
    let effects = run(&mut focus, CommandId::CloseWindow);
    assert_eq!(shown(&effects), [Intent::Quit], "the main window's X quits");
}

#[test]
fn close_window_in_a_detached_composer_closes_that_composer() {
    let mut focus = linux();
    let _ = focus.handle_on(Input::SurfaceOpened(SurfaceKind::Composer), &NoRows);
    let _ = focus.handle_on(
        Input::WindowFocused(postio_focus::Window::Composer),
        &NoRows,
    );

    let effects = run(&mut focus, CommandId::CloseWindow);

    assert!(shown(&effects).contains(&Intent::CloseSurface(SurfaceKind::Composer)));
    assert!(!shown(&effects).contains(&Intent::Quit));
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

fn typed(focus: &mut FocusController, field: EditorField, text: &str) -> CalendarView {
    let effects = focus.handle_on(
        Input::EventEditorTyped {
            field,
            text: text.to_owned(),
        },
        &NoRows,
    );
    frame(&effects).expect("redrawn")
}

fn detail_of(item: AgendaEntry, repeat: bool) -> EventDetail {
    EventDetail {
        entry: item,
        notes: "Bring the numbers.".to_owned(),
        organiser: None,
        attendees: Vec::new(),
        zone: None,
        repeat: repeat.then(|| postio_model::calendar::Repeat {
            frequency: postio_model::calendar::Frequency::Weekly,
            interval: 1,
            weekdays: Vec::new(),
            until: None,
            count: None,
        }),
        minutes_before: Vec::new(),
        writable: true,
        role: postio_model::calendar::EventRole::Alone,
        invitation: None,
        related: Vec::new(),
        call: None,
        private_note: None,
    }
}

fn opened_on(focus: &mut FocusController, detail: EventDetail) {
    let asked = run(focus, CommandId::OpenMessage);
    let [(ticket, Request::EventDetail { stamp, .. })] = asks(&asked)[..] else {
        panic!("the event is read: {asked:?}");
    };
    focus.handle_on(
        Input::Reply(
            ticket,
            Reply::EventDetail {
                stamp,
                answer: Ok(Some(Box::new(detail))),
            },
        ),
        &NoRows,
    );
}

#[test]
fn c_opens_a_new_event_at_the_next_hour_and_save_posts_it_and_follows_it() {
    let (mut focus, _) = opened();

    let view = frame(&run(&mut focus, CommandId::NewEvent)).expect("redrawn");
    let editor = view.editor.expect("the editor is open");
    assert_eq!(editor.heading, "New event");
    assert_eq!(
        editor.when.as_deref(),
        Ok("Tue 24 Nov, 13:00 \u{2013} 14:00")
    );
    assert_eq!(editor.scope, None);

    let view = frame(&run(&mut focus, CommandId::SaveEvent)).expect("redrawn");
    assert_eq!(
        view.editor.and_then(|editor| editor.error).as_deref(),
        Some("Give the event a title"),
        "nothing is posted without a title"
    );

    typed(&mut focus, EditorField::Title, "Dentist");
    let view = typed(&mut focus, EditorField::Ends, "until 2:30pm");
    assert_eq!(
        view.editor.expect("open").when.as_deref(),
        Ok("Tue 24 Nov, 13:00 \u{2013} 14:30")
    );
    let effects = run(&mut focus, CommandId::SaveEvent);
    let [
        postio_core::Command::SaveEvent {
            event: None,
            fields: Some(fields),
            scope: None,
            ..
        },
    ] = &posted(&effects)[..]
    else {
        panic!("one save: {effects:?}");
    };
    assert_eq!(
        (fields.title.as_str(), fields.start),
        ("Dentist", stamp(24, 13))
    );
    assert_eq!(
        fields.end.duration_since(fields.start),
        jiff::SignedDuration::from_mins(90)
    );
    assert!(frame(&effects).expect("redrawn").editor.is_none());

    let heard = focus.handle_on(Input::Event(postio_core::Event::CalendarChanged), &NoRows);
    let mut with_new = today();
    with_new.insert(1, entry(9, local(24, 13), "Dentist"));
    let view = frame(&answer(&mut focus, &heard, with_new)).expect("redrawn");
    assert_eq!(ringed(&view), "Dentist", "the ring follows what was saved");
}

#[test]
fn an_unreadable_start_says_so_and_escape_leaves_without_saving() {
    let (mut focus, _) = opened();
    run(&mut focus, CommandId::NewEvent);
    typed(&mut focus, EditorField::Title, "Planning");

    let view = typed(&mut focus, EditorField::Starts, "whenever");
    assert_eq!(
        view.editor.expect("open").when,
        Err("Postio cannot read \u{201c}whenever\u{201d} as a start".to_owned())
    );
    let effects = run(&mut focus, CommandId::SaveEvent);
    assert!(posted(&effects).is_empty());

    let effects = run(&mut focus, CommandId::Back);
    assert!(posted(&effects).is_empty());
    let view = frame(&effects).expect("redrawn");
    assert!(view.editor.is_none());
    assert_eq!(ringed(&view), "Review", "the agenda is where it was");
}

#[test]
fn mod_e_edits_the_open_event_keeping_its_time_and_a_series_asks_which() {
    let (mut focus, _) = opened();
    opened_on(
        &mut focus,
        detail_of(entry(2, local(24, 14), "Review"), true),
    );

    let view = frame(&run(&mut focus, CommandId::EditEvent)).expect("redrawn");
    let editor = view.editor.expect("the editor is open");
    assert_eq!(editor.heading, "Edit event");
    assert_eq!(editor.scope, Some(EditScope::This));
    assert_eq!(
        editor.when.as_deref(),
        Ok("Tue 24 Nov, 14:00 \u{2013} 14:30")
    );

    focus.handle_on(Input::EventEditorScope(EditScope::All), &NoRows);
    typed(&mut focus, EditorField::Title, "Review (all hands)");
    let effects = run(&mut focus, CommandId::SaveEvent);
    let [
        postio_core::Command::SaveEvent {
            event: Some(target),
            fields: Some(fields),
            scope,
            ..
        },
    ] = &posted(&effects)[..]
    else {
        panic!("one save: {effects:?}");
    };
    assert_eq!(target.occurrence.event, EventId::new(2));
    assert_eq!(*scope, Some(EditScope::All));
    assert_eq!(fields.title, "Review (all hands)");
    assert_eq!(
        (fields.start, fields.end),
        (
            stamp(24, 14),
            local(24, 14) + jiff::SignedDuration::from_mins(30)
        )
    );
}

fn editing(
    focus: &mut FocusController,
    detail: EventDetail,
) -> postio_ui::calendar::editor::EditorView {
    opened_on(focus, detail);
    let opened = run(focus, CommandId::EditEvent);
    let (ticket, stamp) = crate::calendar_grid::calendars_asked(&opened)
        .expect("the editor reads the calendars an event can be kept on");
    focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Calendars {
                stamp,
                answer: Ok((crate::calendar_grid::calendar_list(), Vec::new())),
            },
        ),
        &NoRows,
    );
    frame(&opened)
        .and_then(|view| view.editor)
        .expect("the editor is open")
}

fn text_of(editor: &postio_ui::calendar::editor::EditorView, field: EditorField) -> &str {
    editor
        .fields
        .iter()
        .find(|(known, _)| *known == field)
        .map_or("", |(_, text)| text.as_str())
}

fn saved(effects: &[Effect]) -> (Option<CalendarId>, postio_model::calendar::EventFields) {
    match &posted(effects)[..] {
        [
            postio_core::Command::SaveEvent {
                calendar,
                fields: Some(fields),
                ..
            },
        ] => (*calendar, fields.clone()),
        other => panic!("one save: {other:?}"),
    }
}

#[test]
fn the_editor_opens_saying_how_the_event_repeats_reminds_and_where_it_is_kept() {
    let (mut focus, _) = opened();
    let mut detail = detail_of(entry(2, local(24, 14), "Review"), true);
    detail.minutes_before = vec![10, 60];
    detail.zone = Some("Pacific/Kiritimati".to_owned());

    let editor = editing(&mut focus, detail);

    assert_eq!(
        editor
            .fields
            .iter()
            .map(|(field, _)| *field)
            .collect::<Vec<_>>(),
        EditorField::ALL
    );
    assert_eq!(text_of(&editor, EditorField::Repeat), "Every week");
    assert_eq!(
        text_of(&editor, EditorField::Remind),
        "10 minutes before, 1 hour before"
    );
    assert_eq!(text_of(&editor, EditorField::Calendar), "On this computer");
    let there = postio_ui::calendar::editor::zone_said(local(24, 14), "Pacific/Kiritimati")
        .expect("a zone jiff knows");
    assert_eq!(
        editor.when,
        Ok(format!("Tue 24 Nov, 14:00 \u{2013} 14:30 \u{b7} {there}"))
    );
}

#[test]
fn a_field_left_alone_is_kept_and_one_typed_over_is_changed() {
    use postio_model::calendar::{Change, Frequency, Repeat};
    let (mut focus, _) = opened();
    let mut detail = detail_of(entry(2, local(24, 14), "Review"), true);
    detail.minutes_before = vec![10];
    editing(&mut focus, detail.clone());
    focus.handle_on(Input::EventEditorScope(EditScope::All), &NoRows);

    typed(&mut focus, EditorField::Title, "Review (all hands)");
    let (calendar, fields) = saved(&run(&mut focus, CommandId::SaveEvent));
    assert_eq!(
        (calendar, &fields.repeat, &fields.reminders),
        (None, &Change::Keep, &Change::Keep),
        "a rule Postio cannot spell survives a save that never touched it"
    );
    assert!(!fields.all_day);

    editing(&mut focus, detail);
    focus.handle_on(Input::EventEditorScope(EditScope::All), &NoRows);
    typed(&mut focus, EditorField::Repeat, "every 2 weeks");
    typed(&mut focus, EditorField::Remind, "none");
    typed(&mut focus, EditorField::Calendar, "wor");
    let (calendar, fields) = saved(&run(&mut focus, CommandId::SaveEvent));
    assert_eq!(calendar, Some(CalendarId::new(2)));
    assert_eq!(
        fields.repeat,
        Change::To(Some(Repeat {
            frequency: Frequency::Weekly,
            interval: 2,
            weekdays: Vec::new(),
            until: None,
            count: None,
        }))
    );
    assert_eq!(fields.reminders, Change::To(Vec::new()));
}

#[test]
fn a_start_with_no_time_is_all_day_and_its_end_counts_days() {
    let (mut focus, _) = opened();
    run(&mut focus, CommandId::NewEvent);
    typed(&mut focus, EditorField::Title, "Offsite");

    let view = typed(&mut focus, EditorField::Starts, "26 nov");
    assert_eq!(
        view.editor.expect("open").when.as_deref(),
        Ok("Thu 26 Nov \u{b7} All day")
    );
    let view = typed(&mut focus, EditorField::Ends, "3 days");
    assert_eq!(
        view.editor.expect("open").when.as_deref(),
        Ok("Thu 26 Nov \u{2013} Sat 28 Nov \u{b7} All day")
    );
    let (_, fields) = saved(&run(&mut focus, CommandId::SaveEvent));
    assert_eq!(
        (fields.all_day, fields.start, fields.end),
        (true, stamp(26, 0), stamp(29, 0))
    );

    let mut days = entry(7, stamp(26, 0), "Offsite");
    days.all_day = true;
    days.end = stamp(29, 0);
    let editor = editing(&mut focus, detail_of(days, false));
    assert_eq!(
        (
            text_of(&editor, EditorField::Starts),
            text_of(&editor, EditorField::Ends)
        ),
        ("26 Nov", "3 days")
    );
    assert_eq!(
        editor.when.as_deref(),
        Ok("Thu 26 Nov \u{2013} Sat 28 Nov \u{b7} All day")
    );
    let view = typed(&mut focus, EditorField::Starts, "26 nov 3pm");
    typed(&mut focus, EditorField::Ends, "45m");
    assert!(view.editor.is_some());
    let (_, fields) = saved(&run(&mut focus, CommandId::SaveEvent));
    assert_eq!(
        (fields.all_day, fields.start, fields.end),
        (
            false,
            stamp(26, 15),
            stamp(26, 15) + jiff::SignedDuration::from_mins(45)
        )
    );
}

#[test]
fn what_the_editor_cannot_read_is_said_and_nothing_is_saved() {
    let (mut focus, _) = opened();
    editing(
        &mut focus,
        detail_of(entry(2, local(24, 14), "Review"), true),
    );
    let refused = |focus: &mut FocusController| {
        let effects = run(focus, CommandId::SaveEvent);
        assert!(posted(&effects).is_empty(), "{effects:?}");
        frame(&effects)
            .and_then(|view| view.editor)
            .and_then(|editor| editor.error)
            .expect("the editor says why")
    };

    typed(&mut focus, EditorField::Repeat, "daily");
    assert_eq!(
        refused(&mut focus),
        "One occurrence cannot change how the series repeats: choose the ones after it too, or every one"
    );
    typed(&mut focus, EditorField::Repeat, "now and then");
    assert_eq!(
        refused(&mut focus),
        "Postio cannot read \u{201c}now and then\u{201d} as a repeat"
    );
    typed(&mut focus, EditorField::Repeat, "Every week");
    typed(&mut focus, EditorField::Remind, "soon");
    assert_eq!(
        refused(&mut focus),
        "Postio cannot read \u{201c}soon\u{201d} as a reminder"
    );
    typed(&mut focus, EditorField::Remind, "");
    typed(&mut focus, EditorField::Calendar, "garden");
    assert_eq!(
        refused(&mut focus),
        "Postio cannot tell which calendar \u{201c}garden\u{201d} is. Yours: On this computer, Work, Personal"
    );
}

#[test]
fn save_and_invite_is_offered_only_with_people() {
    let (mut focus, _) = opened();
    run(&mut focus, CommandId::NewEvent);
    let view = typed(&mut focus, EditorField::Title, "Planning");
    let labels = |view: &CalendarView| -> Vec<String> {
        view.editor
            .as_ref()
            .expect("open")
            .keys
            .iter()
            .map(|hint| hint.label.clone())
            .collect()
    };
    assert_eq!(labels(&view), ["save", "cancel"]);
    assert!(posted(&run(&mut focus, CommandId::SaveAndSendEvent)).is_empty());

    let view = typed(&mut focus, EditorField::People, "Quinn <quinn@example.net>");
    assert_eq!(labels(&view), ["save", "save and invite", "cancel"]);
    let effects = run(&mut focus, CommandId::SaveAndSendEvent);
    let [
        postio_core::Command::SaveAndSendEvent {
            fields: Some(fields),
            ..
        },
    ] = &posted(&effects)[..]
    else {
        panic!("one save and send: {effects:?}");
    };
    assert_eq!(fields.attendees[0].address, "quinn@example.net");
}

#[test]
fn v_moves_the_ringed_event_to_next_week_at_its_own_time() {
    let (mut focus, view) = opened();
    assert_eq!(ringed(&view), "Review");

    let view = frame(&run(&mut focus, CommandId::MoveEvent)).expect("redrawn");
    let mover = view.editor.expect("the move prompt");
    assert_eq!(mover.heading, "Move to\u{2026}");
    assert_eq!(mover.fields.len(), 1);

    let view = typed(&mut focus, EditorField::Starts, "next week");
    assert_eq!(
        view.editor.expect("open").when.as_deref(),
        Ok("Tue 1 Dec, 14:00 \u{2013} 14:30")
    );
    let effects = run(&mut focus, CommandId::OpenMessage);
    let [
        postio_core::Command::MoveEventTo {
            event,
            start,
            scope: None,
            ..
        },
    ] = &posted(&effects)[..]
    else {
        panic!("one move: {effects:?}");
    };
    assert_eq!(event.occurrence.event, EventId::new(2));
    assert_eq!(
        *start,
        local(24, 14) + jiff::SignedDuration::from_hours(24 * 7)
    );
}

#[test]
fn an_empty_move_card_says_where_the_event_is_and_return_moves_nothing() {
    let (mut focus, _) = opened();
    let view = frame(&run(&mut focus, CommandId::MoveEvent)).expect("redrawn");
    assert_eq!(
        view.editor.expect("the move prompt").when.as_deref(),
        Ok("Now Tue 24 Nov, 14:00 \u{2013} 14:30")
    );

    let effects = run(&mut focus, CommandId::OpenMessage);
    assert!(posted(&effects).is_empty(), "nothing typed, nothing moved");
    let editor = frame(&effects)
        .and_then(|view| view.editor)
        .expect("still open");
    assert_eq!(editor.error.as_deref(), Some("Type when to move it to"));
}

fn deleted_alone(focus: &mut FocusController) -> Vec<Effect> {
    let asked = run(focus, CommandId::Delete);
    let [(ticket, Request::EventDetail { stamp, .. })] = asks(&asked)[..] else {
        panic!("who is on it is read first: {asked:?}");
    };
    focus.handle_on(
        Input::Reply(
            ticket,
            Reply::EventDetail {
                stamp,
                answer: Ok(Some(Box::new(detail_of(
                    entry(2, local(24, 14), "Review"),
                    false,
                )))),
            },
        ),
        &NoRows,
    )
}

#[test]
fn hash_deletes_a_single_event_at_once_and_asks_which_for_a_series() {
    let (mut focus, _) = opened();
    let effects = deleted_alone(&mut focus);
    let [
        postio_core::Command::DeleteEvent {
            event, scope: None, ..
        },
    ] = &posted(&effects)[..]
    else {
        panic!("one delete: {effects:?}");
    };
    assert_eq!(event.occurrence.event, EventId::new(2));

    let mut focus = linux();
    let asked = run(&mut focus, CommandId::GoToCalendar);
    let mut series = today();
    series[1].recurrence_id = Some("20261124T140000".to_owned());
    answer(&mut focus, &asked, series);
    let effects = run(&mut focus, CommandId::Delete);
    assert!(posted(&effects).is_empty(), "a series asks first");
    let picker = frame(&effects)
        .and_then(|view| view.editor)
        .expect("the picker");
    assert_eq!(picker.heading, "Delete event");
    assert_eq!(picker.scope, Some(EditScope::This));
    assert_eq!(
        picker
            .scope_sentences
            .iter()
            .map(|(_, said)| said.as_str())
            .collect::<Vec<_>>(),
        [
            "Only Tuesday 24 November is deleted. The others stay.",
            "Tuesday 24 November and the ones after are deleted. Earlier ones stay.",
            "Every one is deleted.",
        ],
        "each option says what it does (screen 09)"
    );

    focus.handle_on(
        Input::EventEditorScope(EditScope::ThisAndFollowing),
        &NoRows,
    );
    let effects = run(&mut focus, CommandId::Delete);
    let [postio_core::Command::DeleteEvent { event, scope, .. }] = &posted(&effects)[..] else {
        panic!("one delete: {effects:?}");
    };
    assert_eq!(event.recurrence_id.as_deref(), Some("20261124T140000"));
    assert_eq!(*scope, Some(EditScope::ThisAndFollowing));
}

#[test]
fn duplicate_posts_a_copy_of_the_ringed_event() {
    let (mut focus, _) = opened();
    let effects = run(&mut focus, CommandId::DuplicateEvent);
    assert_eq!(
        posted(&effects),
        [postio_core::Command::DuplicateEventOf {
            event: EventId::new(2)
        }]
    );
}

#[test]
fn undo_in_calendar_reaches_the_undo_stack() {
    let (mut focus, _) = opened();
    let effects = run(&mut focus, CommandId::Undo);
    assert_eq!(posted(&effects), [postio_core::Command::Undo]);
}

#[test]
fn undoing_a_delete_rings_the_event_it_brings_back() {
    let (mut focus, _) = opened();
    deleted_alone(&mut focus);
    let heard = focus.handle_on(Input::Event(postio_core::Event::CalendarChanged), &NoRows);
    let mut without = today();
    without.remove(1);
    let view = frame(&answer(&mut focus, &heard, without)).expect("redrawn");
    assert_ne!(ringed(&view), "Review");

    run(&mut focus, CommandId::Undo);
    let heard = focus.handle_on(Input::Event(postio_core::Event::CalendarChanged), &NoRows);
    let view = frame(&answer(&mut focus, &heard, today())).expect("redrawn");
    assert_eq!(ringed(&view), "Review");
}
