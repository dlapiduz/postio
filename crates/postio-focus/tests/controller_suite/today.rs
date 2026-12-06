use crate::search_support::{asks, shown};
use postio_config::paths::Platform;
use postio_core::CommandId;
use postio_focus::{
    Effect, FocusController, Input, Intent, NoRows, Policy, Reply, Request, Section, SurfaceKind,
    Ticket,
};
use postio_model::ids::{AccountId, MessageId, ThreadId};
use postio_model::listing::MarkerKind;
use postio_model::today::NeedsYou;
use postio_ui::keymap::KeyContext;
use postio_ui::today::{PartKind, TodayScreen};

fn linux() -> FocusController {
    let mut focus = FocusController::new(Policy::for_platform(Platform::Freedesktop));
    let _ = focus.handle(Input::Keymap(postio_core::Keymap::resolve_on(
        &postio_config::KeyBindings::default(),
        Platform::Freedesktop,
    )));
    focus
}

fn press(focus: &mut FocusController, command: CommandId) -> Vec<Effect> {
    focus.handle_on(Input::Command(command), &NoRows)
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
fn go_to_today_shows_the_today_section_and_keeps_the_list_s_keys() {
    let mut focus = linux();
    let opened = press(&mut focus, CommandId::GoToToday);
    assert_eq!(sections(&opened), [Section::Today]);
    assert_eq!(focus.top_surface(), Some(SurfaceKind::Today));
    assert_eq!(focus.key_context(), KeyContext::List);
    assert_eq!(focus.section(), Section::Today);
}

#[test]
fn go_to_today_in_today_changes_nothing() {
    let mut focus = linux();
    let _ = press(&mut focus, CommandId::GoToToday);
    let again = press(&mut focus, CommandId::GoToToday);
    assert!(shown(&again).is_empty(), "{again:?}");
}

#[test]
fn mail_and_escape_leave_today_for_mail() {
    for leave in [CommandId::GoToMail, CommandId::Back] {
        let mut focus = linux();
        let _ = press(&mut focus, CommandId::GoToToday);
        let left = press(&mut focus, leave);
        assert!(shown(&left).contains(&Intent::CloseSurface(SurfaceKind::Today)));
        assert_eq!(sections(&left), [Section::Mail], "{leave:?}");
        assert_eq!(focus.top_surface(), None);
    }
}

#[test]
fn calendar_and_today_replace_each_other() {
    let mut focus = linux();
    let _ = press(&mut focus, CommandId::GoToCalendar);
    let today = press(&mut focus, CommandId::GoToToday);
    assert_eq!(focus.section(), Section::Today, "{today:?}");
    assert_eq!(focus.top_surface(), Some(SurfaceKind::Today));

    let _ = press(&mut focus, CommandId::GoToCalendar);
    assert_eq!(focus.section(), Section::Calendar);
    assert_ne!(focus.top_surface(), Some(SurfaceKind::Today));
}

#[test]
fn a_mac_without_the_surface_yet_ignores_the_key() {
    let mut focus = FocusController::new(Policy::for_platform(Platform::Apple));
    let effects = press(&mut focus, CommandId::GoToToday);
    assert!(shown(&effects).is_empty(), "{effects:?}");
    assert_eq!(focus.top_surface(), None);
}

fn mail(id: i64, kind: MarkerKind, sent: u32) -> NeedsYou {
    NeedsYou {
        message: MessageId::new(id),
        thread: Some(ThreadId::new(100 + id)),
        account: AccountId::new(1),
        kind,
        due_at: None,
        excerpt: None,
        subject: Some(format!("Subject {id}")),
        received_at: jiff::Timestamp::from_second(1_780_000_000 + id).unwrap(),
        sender: Some("Quinn".to_owned()),
        sender_address: Some("quinn@example.com".to_owned()),
        sender_sent_count: sent,
    }
}

fn asked_today(effects: &[Effect]) -> Option<(Ticket, u64)> {
    asks(effects)
        .into_iter()
        .find_map(|(ticket, request)| match request {
            Request::Today { stamp, .. } => Some((ticket, stamp)),
            _ => None,
        })
}

fn drawn(effects: &[Effect]) -> Option<TodayScreen> {
    shown(effects)
        .into_iter()
        .rev()
        .find_map(|intent| match intent {
            Intent::Today(screen) => Some(*screen),
            _ => None,
        })
}

fn titles(screen: &TodayScreen, kind: PartKind) -> Vec<String> {
    screen
        .parts
        .iter()
        .find(|part| part.kind == kind)
        .map(|part| part.rows.iter().map(|row| row.title.clone()).collect())
        .unwrap_or_default()
}

fn ringed(screen: &TodayScreen) -> Option<String> {
    screen
        .parts
        .iter()
        .flat_map(|part| part.rows.iter())
        .find(|row| row.cursor)
        .map(|row| row.title.clone())
}

fn opened_with(needs: Vec<NeedsYou>) -> (FocusController, TodayScreen) {
    let mut focus = linux();
    let asked = press(&mut focus, CommandId::GoToToday);
    let (ticket, stamp) = asked_today(&asked).expect("Today reads the store");
    let answered = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Today {
                stamp,
                needs: Ok(needs),
                events: Ok(Vec::new()),
            },
        ),
        &NoRows,
    );
    let screen = drawn(&answered).expect("drawn");
    (focus, screen)
}

#[test]
fn opening_draws_at_once_and_reads_the_store_for_what_needs_the_person() {
    let mut focus = linux();
    let opened = press(&mut focus, CommandId::GoToToday);
    let screen = drawn(&opened).expect("drawn before the read comes back");
    assert!(!screen.loaded);
    assert!(asked_today(&opened).is_some());
}

#[test]
fn the_rows_arrive_in_the_rule_order_with_the_ring_on_the_first() {
    let (_, screen) = opened_with(vec![
        mail(1, MarkerKind::Todo, 0),
        mail(2, MarkerKind::Question, 0),
        mail(3, MarkerKind::Question, 5),
    ]);
    assert_eq!(
        titles(&screen, PartKind::NeedsYou),
        ["Subject 3", "Subject 2", "Subject 1"]
    );
    assert_eq!(ringed(&screen).as_deref(), Some("Subject 3"));
}

#[test]
fn j_and_k_walk_the_rows_and_stop_at_the_ends() {
    let (mut focus, _) = opened_with(vec![
        mail(1, MarkerKind::Question, 0),
        mail(2, MarkerKind::Question, 0),
    ]);
    let next = drawn(&press(&mut focus, CommandId::NextMessage)).expect("redrawn");
    assert_eq!(ringed(&next).as_deref(), Some("Subject 2"));
    let end = drawn(&press(&mut focus, CommandId::NextMessage)).expect("redrawn");
    assert_eq!(ringed(&end).as_deref(), Some("Subject 2"));
    let back = drawn(&press(&mut focus, CommandId::PrevMessage)).expect("redrawn");
    assert_eq!(ringed(&back).as_deref(), Some("Subject 1"));
}

#[test]
fn a_change_in_the_mail_reads_again_and_an_old_answer_is_ignored() {
    let (mut focus, _) = opened_with(vec![mail(1, MarkerKind::Question, 0)]);
    let changed = focus.handle_on(
        Input::Event(postio_core::Event::MessagesChanged {
            account: AccountId::new(1),
            messages: vec![MessageId::new(1)],
        }),
        &NoRows,
    );
    let (ticket, stamp) = asked_today(&changed).expect("asked again");
    let stale = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Today {
                stamp: stamp - 1,
                needs: Ok(Vec::new()),
                events: Ok(Vec::new()),
            },
        ),
        &NoRows,
    );
    assert!(drawn(&stale).is_none(), "an older read changes nothing");
    let fresh = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Today {
                stamp,
                needs: Ok(Vec::new()),
                events: Ok(Vec::new()),
            },
        ),
        &NoRows,
    );
    let screen = drawn(&fresh).expect("drawn");
    assert!(titles(&screen, PartKind::NeedsYou).is_empty());
}

#[test]
fn return_opens_the_row_s_message_and_escape_comes_back_to_today() {
    let (mut focus, _) = opened_with(vec![mail(7, MarkerKind::Question, 0)]);
    let opened = press(&mut focus, CommandId::OpenMessage);
    assert!(
        shown(&opened)
            .iter()
            .any(|intent| matches!(intent, Intent::OpenMessage { message, .. } if *message == MessageId::new(7))),
        "{opened:?}"
    );
    assert_eq!(focus.top_surface(), Some(SurfaceKind::Message));
    let _ = press(&mut focus, CommandId::Back);
    assert_eq!(focus.top_surface(), Some(SurfaceKind::Today));
}

#[test]
fn a_verb_acts_on_the_row_the_ring_is_on_and_not_on_the_list_underneath() {
    let (mut focus, _) = opened_with(vec![
        mail(1, MarkerKind::Question, 0),
        mail(2, MarkerKind::Question, 0),
    ]);
    let _ = press(&mut focus, CommandId::NextMessage);
    let effects = press(&mut focus, CommandId::Archive);
    let acted = format!("{effects:?}");
    assert!(acted.contains("Threads([ThreadId(102)])"), "{acted}");
}

fn set_clock(focus: &mut FocusController, day: i8, hour: i8) {
    let at = jiff::civil::date(2026, 12, day)
        .at(hour, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .expect("a local time");
    let _ = focus.handle(Input::Clock(Some(at.clone())));
    let _ = focus.handle(Input::ClockTick(at));
}

#[test]
fn return_on_an_event_opens_it_in_calendar() {
    let mut focus = linux();
    set_clock(&mut focus, 7, 9);
    let asked = press(&mut focus, CommandId::GoToToday);
    let (ticket, stamp) = asked_today(&asked).expect("asked");
    let start = jiff::civil::date(2026, 12, 7)
        .at(15, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .expect("local")
        .timestamp();
    let event = postio_model::calendar::AgendaEntry {
        event: postio_model::ids::EventId::new(1),
        calendar: postio_model::ids::CalendarId::new(1),
        calendar_name: "Work".to_owned(),
        colour: None,
        title: "Vendor call".to_owned(),
        location: String::new(),
        start,
        end: start + jiff::SignedDuration::from_mins(45),
        all_day: false,
        floating: false,
        recurrence_id: None,
        status: postio_model::calendar::EventStatus::Confirmed,
        my_partstat: None,
        queued: false,
        conflict: false,
    };
    let _ = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Today {
                stamp,
                needs: Ok(vec![mail(1, MarkerKind::Question, 0)]),
                events: Ok(vec![event]),
            },
        ),
        &NoRows,
    );

    let _ = press(&mut focus, CommandId::LastMessage);
    let calendar = press(&mut focus, CommandId::OpenMessage);
    assert!(
        sections(&calendar).contains(&Section::Calendar),
        "{calendar:?}"
    );
    assert_ne!(focus.section(), Section::Today);
}

#[test]
fn the_count_row_opens_mail_on_what_needs_the_person() {
    let many: Vec<NeedsYou> = (1..=22)
        .map(|id| mail(id, MarkerKind::Question, 0))
        .collect();
    let (mut focus, screen) = opened_with(many);
    assert_eq!(titles(&screen, PartKind::NeedsYou).len(), 21);
    let _ = press(&mut focus, CommandId::LastMessage);
    let more = press(&mut focus, CommandId::OpenMessage);
    assert_eq!(sections(&more).last(), Some(&Section::Mail), "{more:?}");
    assert_eq!(focus.top_surface(), None);
}

#[test]
fn a_new_day_reads_again_without_a_restart() {
    let mut focus = linux();
    set_clock(&mut focus, 7, 23);
    let _ = press(&mut focus, CommandId::GoToToday);
    let at = jiff::civil::date(2026, 12, 8)
        .at(0, 1, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .expect("a local time");
    let rolled = focus.handle(Input::ClockTick(at));
    assert!(asked_today(&rolled).is_some(), "{rolled:?}");
}

#[test]
fn pointing_at_a_row_moves_the_ring_there() {
    let (mut focus, _) = opened_with(vec![
        mail(1, MarkerKind::Question, 0),
        mail(2, MarkerKind::Question, 0),
    ]);
    let pointed = drawn(&focus.handle_on(Input::TodayPoint(1), &NoRows)).expect("redrawn");
    assert_eq!(ringed(&pointed).as_deref(), Some("Subject 2"));
    let past = focus.handle_on(Input::TodayPoint(9), &NoRows);
    assert!(drawn(&past).is_none());
}
