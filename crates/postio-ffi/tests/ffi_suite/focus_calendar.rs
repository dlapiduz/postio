use jiff::SignedDuration;
use postio_ffi::{
    CalendarCardLineFfi, CalendarScreenFfi, CalendarViewFfi, SectionFfi, Session, SessionOptions,
    UiEvent,
};
use postio_storage::repository::CalendarRepository;
use postio_storage::test_support;

use crate::focus::heard;

async fn with_tomorrow() -> std::sync::Arc<Session> {
    let database = test_support::memory().await;
    seed_tomorrow(&database).await;
    Session::open(SessionOptions::in_memory_with(database)).expect("a session")
}

async fn seed_tomorrow(database: &postio_storage::Store) {
    let now = jiff::ZonedDateTime::now();
    let start = (now.date() + SignedDuration::from_hours(24))
        .at(10, 0, 0, 0)
        .to_zoned_datetime(now.time_zone().clone())
        .expect("a local time")
        .timestamp();
    let stamp = |at: jiff::Timestamp| at.strftime("%Y%m%dT%H%M%SZ").to_string();
    let ics = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Postio tests//EN\r\nBEGIN:VEVENT\r\n\
         UID:review@example.com\r\nDTSTAMP:20260101T000000Z\r\nDTSTART:{}\r\nDTEND:{}\r\n\
         SUMMARY:Harbor API review\r\nLOCATION:Room 3B\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        stamp(start),
        stamp(start + SignedDuration::from_hours(1)),
    );
    {
        let connection = database.connect().await.expect("a connection");
        let local = CalendarRepository::new(&connection)
            .local()
            .await
            .expect("On this computer")
            .id;
        postio_session::calendar::store_object_on(
            &connection,
            postio_session::calendar::NewObject {
                calendar: local,
                ics: ics.as_bytes(),
                href: None,
                etag: None,
                my_partstat: None,
                source_message: None,
            },
            now.time_zone(),
            now.timestamp(),
        )
        .await
        .expect("stored");
    }
}

async fn invoke(session: &std::sync::Arc<Session>, command: &'static str) {
    let s = session.clone();
    tokio::task::spawn_blocking(move || s.invoke(command))
        .await
        .expect(command);
}

#[tokio::test(flavor = "multi_thread")]
async fn mod_2_draws_plan_across_the_boundary_in_points_minutes_and_strings() {
    let session = with_tomorrow().await;
    let s = session.clone();
    tokio::task::spawn_blocking(move || s.focus_calendar_width(1440.0))
        .await
        .expect("the width");
    invoke(&session, "go_to_calendar").await;

    let mut section = None;
    let mut drawn: Option<CalendarScreenFfi> = None;
    assert!(
        heard(&session, 20, |event| match event {
            UiEvent::FocusSection { section: said } => {
                section = Some(*said);
                false
            }
            UiEvent::FocusCalendar { screen } if screen.loaded => {
                drawn = Some((**screen).clone());
                true
            }
            _ => false,
        })
        .await,
        "Calendar is drawn once its week is read"
    );
    assert_eq!(section, Some(SectionFfi::Calendar));
    let screen = drawn.expect("seen");
    assert_eq!(screen.view, CalendarViewFfi::Plan);
    assert_eq!(screen.subtitle, "Today and the next 6 days");
    assert_eq!(screen.columns.len(), 7);
    assert_eq!((screen.columns[0].x, screen.columns[0].w), (44, 380));
    assert!(screen.columns[0].today && screen.columns[0].wide);
    assert_eq!(screen.hour_height, 62);
    assert_eq!(screen.day_height, 24 * 62);

    let card = &screen.columns[1].cards[0];
    assert_eq!((card.start_minute, card.end_minute), (600, 660));
    assert_eq!(
        card.y,
        620 + 1,
        "10:00 at 62 an hour, one point under the line"
    );
    assert_eq!(
        card.lines[0],
        CalendarCardLineFfi::Title {
            text: "Harbor API review".to_owned()
        }
    );
    assert_eq!(
        card.accessible,
        "Harbor API review, 10:00\u{2013}11:00, On this computer"
    );
    assert_eq!(screen.views[2].command, "calendar_week");
    assert_eq!(screen.today_key.as_deref(), Some("."));

    let tabs = session.focus_sections();
    assert_eq!(
        tabs.iter()
            .map(|tab| (tab.label.as_str(), tab.key.as_deref(), tab.selected))
            .collect::<Vec<_>>(),
        [
            ("Mail", Some("cmd+1"), false),
            ("Calendar", Some("cmd+2"), true),
            ("Today", Some("cmd+3"), false),
        ]
    );
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn calendar_popped_out_at_quit_opens_popped_out_at_the_next_start() {
    let database = test_support::memory().await;
    seed_tomorrow(&database).await;
    let before =
        Session::open(SessionOptions::in_memory_with(database.clone())).expect("a session");
    invoke(&before, "go_to_calendar").await;
    invoke(&before, "pop_out").await;
    assert!(
        heard(&before, 20, |event| matches!(
            event,
            UiEvent::FocusCalendarWindow { open: true }
        ))
        .await
    );
    before.settle_focus_for_test().await;
    let state = postio_session::calendar::calendar_window(&database)
        .await
        .expect("the window state");
    assert!(state.popped, "popping out is remembered");
    before.shutdown();

    let after = Session::open(SessionOptions::in_memory_with(database.clone())).expect("a session");
    after.focus_restore_calendar_window();
    assert!(
        heard(&after, 20, |event| matches!(
            event,
            UiEvent::FocusCalendarWindow { open: true }
        ))
        .await,
        "the next start opens the Calendar window"
    );
    invoke(&after, "pop_in").await;
    after.settle_focus_for_test().await;
    let state = postio_session::calendar::calendar_window(&database)
        .await
        .expect("the window state");
    assert!(!state.popped, "popping in is remembered");
    after.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn quick_add_on_the_mac_offers_create_and_invite_as_a_key_that_can_be_pressed() {
    let session = with_tomorrow().await;
    let s = session.clone();
    tokio::task::spawn_blocking(move || s.focus_calendar_width(1440.0))
        .await
        .expect("the width");
    invoke(&session, "go_to_calendar").await;
    assert!(
        heard(&session, 20, |event| matches!(
            event,
            UiEvent::FocusCalendar { screen } if screen.loaded
                && screen.footer.iter().any(|hint| hint.command.as_deref() == Some("new_event"))
        ))
        .await,
        "the footer's new-event hint says which command it runs"
    );
    invoke(&session, "new_event").await;
    let s = session.clone();
    tokio::task::spawn_blocking(move || {
        s.focus_quick_add_typed("Review with quinn@example.com tomorrow 3pm".to_owned())
    })
    .await
    .expect("typed");

    let mut keys = Vec::new();
    assert!(
        heard(&session, 20, |event| match event {
            UiEvent::FocusCalendarSheets {
                quick_add: Some(view),
                ..
            } => {
                keys = view
                    .keys
                    .iter()
                    .map(|hint| (hint.key.clone(), hint.command.clone()))
                    .collect();
                keys.iter()
                    .any(|(_, command)| command.as_deref() == Some("save_and_send_event"))
            }
            _ => false,
        })
        .await,
        "an address after \"with\" offers create and invite: {keys:?}"
    );
    assert!(
        keys.contains(&(
            "cmd+Return".to_owned(),
            Some("save_and_send_event".to_owned())
        )),
        "{keys:?}"
    );
    session.shutdown();
}

async fn drawn_after(
    session: &std::sync::Arc<Session>,
    command: &'static str,
    wanted: impl Fn(&CalendarScreenFfi) -> bool,
) -> Option<CalendarScreenFfi> {
    invoke(session, command).await;
    let mut seen = None;
    heard(session, 20, |event| match event {
        UiEvent::FocusCalendar { screen } if screen.loaded && wanted(screen) => {
            seen = Some((**screen).clone());
            true
        }
        _ => false,
    })
    .await;
    seen
}

#[tokio::test(flavor = "multi_thread")]
async fn day_s_panel_the_calendars_chip_and_its_popover_cross_the_boundary() {
    let session = with_tomorrow().await;
    let s = session.clone();
    tokio::task::spawn_blocking(move || s.focus_calendar_width(1440.0))
        .await
        .expect("the width");
    let plan = drawn_after(&session, "go_to_calendar", |screen| {
        screen.calendars.is_some()
    })
    .await
    .expect("Plan, once the calendars are read");
    assert_eq!(plan.calendars.as_deref(), Some("Calendars 1 of 1"));
    assert_eq!(plan.calendars_command, "calendars_popover");
    assert_eq!(plan.calendars_key.as_deref(), Some("C"));

    let _ = drawn_after(&session, "calendar_next_day", |_| true).await;
    let day = drawn_after(&session, "calendar_day", |screen| {
        screen
            .detail
            .as_ref()
            .is_some_and(|detail| detail.empty.is_none() && !detail.verbs.is_empty())
    })
    .await
    .expect("Day, with the panel of the event under the cursor");
    let detail = day.detail.expect("the panel");
    assert_eq!(detail.title, "Harbor API review");
    assert_eq!(detail.calendar_line, "On this computer");
    assert!(
        detail.where_rows.iter().any(|row| row.text == "Room 3B"),
        "{:?}",
        detail.where_rows
    );
    assert!(
        detail
            .verbs
            .iter()
            .any(|verb| verb.command == "edit_event" && verb.key.as_deref() == Some("cmd+e")),
        "a verb crosses with its command and the Mac's key: {:?}",
        detail.verbs
    );

    let opened = drawn_after(&session, "calendars_popover", |screen| {
        screen.popover.is_some()
    })
    .await
    .expect("the Calendars popover");
    let popover = opened.popover.expect("its rows");
    assert_eq!(popover.groups[0].heading, "On this computer");
    assert!(popover.groups[0].rows[0].shown);
    assert_eq!(popover.groups[0].rows[0].key.as_deref(), Some("1"));
    session.shutdown();
}
