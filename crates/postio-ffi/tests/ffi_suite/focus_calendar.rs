use jiff::SignedDuration;
use postio_ffi::{
    CalendarCardLineFfi, CalendarScreenFfi, CalendarViewFfi, SectionFfi, Session, SessionOptions,
    SurfaceKindFfi, UiEvent,
};
use postio_model::chrono_bridge::{from_timestamp, from_zoned};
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
            &from_zoned(&now).timezone(),
            from_timestamp(now.timestamp()),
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
                drawn = Some(screen.clone());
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
            ("Calendar", Some("cmd+2"), true)
        ]
    );
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn mod_1_closes_calendar_and_says_mail() {
    let session = with_tomorrow().await;
    invoke(&session, "go_to_calendar").await;
    assert!(
        heard(&session, 20, |event| matches!(
            event,
            UiEvent::FocusCalendar { screen } if screen.loaded
        ))
        .await
    );
    invoke(&session, "go_to_mail").await;
    let (mut closed, mut mail) = (false, false);
    assert!(
        heard(&session, 20, |event| {
            match event {
                UiEvent::FocusCloseSurface {
                    kind: SurfaceKindFfi::Calendar,
                } => closed = true,
                UiEvent::FocusSection {
                    section: SectionFfi::Mail,
                } => mail = true,
                _ => {}
            }
            closed && mail
        })
        .await,
        "closed {closed}, mail {mail}"
    );
    assert!(!session.focus_sections()[1].selected);
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn pop_out_gives_calendar_its_own_window_and_pop_in_takes_it_back() {
    let session = with_tomorrow().await;
    invoke(&session, "go_to_calendar").await;
    assert!(
        heard(&session, 20, |event| matches!(
            event,
            UiEvent::FocusCalendar { screen } if screen.loaded
        ))
        .await
    );
    invoke(&session, "pop_out").await;
    let (mut opened, mut presented) = (false, false);
    assert!(
        heard(&session, 20, |event| {
            match event {
                UiEvent::FocusCalendarWindow { open: true } => opened = true,
                UiEvent::FocusPresentWindow {
                    window: postio_ffi::WindowFfi::Calendar,
                } => presented = true,
                _ => {}
            }
            opened && presented
        })
        .await,
        "opened {opened}, presented {presented}"
    );
    session.focus_window_focused(postio_ffi::WindowFfi::Calendar);
    invoke(&session, "pop_in").await;
    assert!(
        heard(&session, 20, |event| matches!(
            event,
            UiEvent::FocusCalendarWindow { open: false }
        ))
        .await,
        "back in the main window"
    );
    session.shutdown();
}

async fn stored_popped(database: &postio_storage::Store, want: bool) -> bool {
    for _ in 0..200 {
        let state = postio_session::calendar::calendar_window(database)
            .await
            .expect("the window state");
        if state.popped == want {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    false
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
    assert!(
        stored_popped(&database, true).await,
        "popping out is remembered"
    );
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
    assert!(
        stored_popped(&database, false).await,
        "popping in is remembered"
    );
    after.shutdown();
}
