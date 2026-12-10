use postio_ffi::{SectionFfi, Session, SessionOptions, TodayScreenFfi, UiEvent};
use postio_storage::repository::CalendarRepository;
use postio_storage::test_support;

use crate::focus::heard;

async fn with_an_all_day_item_today() -> std::sync::Arc<Session> {
    let database = test_support::memory().await;
    let now = jiff::ZonedDateTime::now();
    let day = |date: jiff::civil::Date| date.strftime("%Y%m%d").to_string();
    let ics = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Postio tests//EN\r\nBEGIN:VEVENT\r\n\
         UID:offsite@example.com\r\nDTSTAMP:20260101T000000Z\r\nDTSTART;VALUE=DATE:{}\r\n\
         DTEND;VALUE=DATE:{}\r\nSUMMARY:Team offsite\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        day(now.date()),
        day(now.date() + jiff::SignedDuration::from_hours(24)),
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
    Session::open(SessionOptions::in_memory_with(database)).expect("a session")
}

async fn invoke(session: &std::sync::Arc<Session>, command: &'static str) {
    let s = session.clone();
    tokio::task::spawn_blocking(move || s.invoke(command))
        .await
        .expect(command);
}

async fn drawn(session: &Session, wanted: impl Fn(&TodayScreenFfi) -> bool) -> TodayScreenFfi {
    let mut seen = None;
    assert!(
        heard(session, 20, |event| match event {
            UiEvent::FocusToday { screen } if screen.loaded && wanted(screen) => {
                seen = Some(screen.clone());
                true
            }
            _ => false,
        })
        .await,
        "Today is drawn"
    );
    seen.expect("seen")
}

#[tokio::test(flavor = "multi_thread")]
async fn mod_3_draws_today_in_its_parts_and_selects_the_third_tab() {
    let session = with_an_all_day_item_today().await;
    invoke(&session, "go_to_today").await;

    let (mut section, mut seen) = (None, None);
    assert!(
        heard(&session, 20, |event| {
            match event {
                UiEvent::FocusSection { section: said } => section = Some(*said),
                UiEvent::FocusToday { screen } if screen.loaded => seen = Some(screen.clone()),
                _ => {}
            }
            section.is_some() && seen.is_some()
        })
        .await,
        "Today is drawn and its section said"
    );
    assert_eq!(section, Some(SectionFfi::Today));
    let screen = seen.expect("seen");
    assert_eq!(screen.title, "Today");
    let parts: Vec<(&str, Vec<&str>, &str)> = screen
        .parts
        .iter()
        .map(|part| {
            let rows = part.rows.iter().map(|row| row.title.as_str()).collect();
            (part.title.as_str(), rows, part.empty.as_str())
        })
        .collect();
    assert_eq!(
        parts,
        [
            ("Needs you", vec![], "Nothing is waiting on you."),
            ("Calendar", vec!["Team offsite"], "Nothing else today."),
        ],
        "On the way is hidden with no orders"
    );
    assert!(!screen.footer.is_empty(), "the footer says the keys");

    let tabs = session.focus_sections();
    assert_eq!(
        tabs.iter()
            .map(|tab| (tab.label.as_str(), tab.key.as_deref(), tab.selected))
            .collect::<Vec<_>>(),
        [
            ("Mail", Some("cmd+1"), false),
            ("Calendar", Some("cmd+2"), false),
            ("Today", Some("cmd+3"), true),
        ]
    );
    session.shutdown();
}

async fn the_today_demo() -> std::sync::Arc<Session> {
    let session = tokio::task::spawn_blocking(|| Session::open_demo("small:today".to_owned()))
        .await
        .expect("opened")
        .expect("the today demo");
    invoke(&session, "go_to_today").await;
    session
}

fn part<'a>(screen: &'a TodayScreenFfi, title: &str) -> Option<&'a postio_ffi::TodayPartFfi> {
    screen.parts.iter().find(|part| part.title == title)
}

async fn point_at(session: &std::sync::Arc<Session>, index: u32) {
    let s = session.clone();
    tokio::task::spawn_blocking(move || s.focus_today_point(index))
        .await
        .expect("pointed");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_today_demo_hands_the_mac_the_widgets_with_their_words() {
    let session = the_today_demo().await;
    let screen = drawn(&session, |screen| {
        [
            "Catch me up",
            "On the way",
            "Bills due",
            "Follow-ups",
            "Coming up",
        ]
        .iter()
        .all(|title| part(screen, title).is_some())
    })
    .await;

    assert!(!screen.header.date_line.is_empty());
    assert!(!screen.header.glance.is_empty());
    assert_eq!(screen.parts[0].title, "Catch me up", "the brief is on top");
    assert!(
        screen.parts[0].note.starts_with("Since "),
        "the brief says since when: {:?}",
        screen.parts[0].note
    );
    assert!(!screen.parts[0].rows.is_empty());
    assert!(
        screen.parts[1..].iter().all(|part| part.note.is_empty()),
        "only the brief has a line under its heading"
    );

    let packages = part(&screen, "On the way").expect("packages");
    assert_eq!(packages.rows.len(), 2);
    assert!(
        packages.rows[0].title.contains("Harbor Goods"),
        "{:?}",
        packages.rows[0]
    );
    assert_eq!(packages.rows[0].progress, Some(3));

    let bills = part(&screen, "Bills due").expect("bills");
    assert_eq!(bills.rows.len(), 1);
    assert_eq!(bills.rows[0].title, "Lantern Power");
    assert_eq!(bills.rows[0].meta, "$142.50");
    assert!(
        bills.rows[0].detail.starts_with("Due "),
        "{:?}",
        bills.rows[0]
    );

    let coming = part(&screen, "Coming up").expect("coming up");
    assert!(
        coming
            .rows
            .iter()
            .any(|row| row.title.contains("AA 142") && row.title.contains("JFK")),
        "{:?}",
        coming.rows
    );

    let waits = part(&screen, "Follow-ups").expect("follow-ups");
    let venue = waits
        .rows
        .iter()
        .find(|row| row.title == "Can you confirm the venue by Friday?")
        .expect("the seeded question waits");
    assert!(venue.detail.contains("Tamsin Okafor"), "{venue:?}");
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn return_on_a_follow_up_opens_the_message_that_asked() {
    let session = the_today_demo().await;
    let screen = drawn(&session, |screen| part(screen, "Follow-ups").is_some()).await;
    let venue = part(&screen, "Follow-ups")
        .expect("follow-ups")
        .rows
        .iter()
        .find(|row| row.title == "Can you confirm the venue by Friday?")
        .expect("the seeded question")
        .index;

    point_at(&session, venue).await;
    drawn(&session, |screen| {
        part(screen, "Follow-ups").is_some_and(|part| part.rows.iter().any(|row| row.cursor))
    })
    .await;
    invoke(&session, "open_message").await;
    let mut opened = None;
    assert!(
        heard(&session, 20, |event| match event {
            UiEvent::FocusOpenMessage {
                message,
                index,
                total,
            } => {
                opened = Some((*message, *index, *total));
                true
            }
            _ => false,
        })
        .await,
        "the thread's message opens"
    );
    let (message, index, total) = opened.expect("opened");
    let s = session.clone();
    let view = tokio::task::spawn_blocking(move || s.focus_message_view(message, index, total))
        .await
        .expect("read");
    assert_eq!(
        view.position, "From Today",
        "its title says where it came from, not a place in a list it is not in"
    );
    session.shutdown();
}
