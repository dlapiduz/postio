use postio_ffi::{Session, SessionOptions, UiEvent};
use postio_model::Message;
use postio_storage::repository::MessageRepository;
use postio_storage::test_support;

use crate::focus::{cursor_on_the_first_row, heard};

fn at(hours: i8) -> jiff::ZonedDateTime {
    jiff::civil::datetime(2026, 9, 26, 21, 50, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .expect("a time")
        .with_time_zone(jiff::tz::TimeZone::fixed(jiff::tz::offset(hours)))
}

/// One message a minute old by the frozen clock, so its row reads as a time rather than a date.
async fn a_minute_ago() -> std::sync::Arc<Session> {
    let database = test_support::memory().await;
    {
        let connection = database.connect().await.expect("a connection");
        let (account, inbox) = test_support::account_with_inbox(&connection).await;
        let sent = postio_ui::clock::now().timestamp() - jiff::SignedDuration::from_mins(1);
        let repository = MessageRepository::new(&connection);
        let threads = postio_storage::repository::ThreadRepository::new(&connection);
        let mut message = Message::new(account.id, inbox, sent);
        message.subject = Some("First".to_owned());
        message.date = Some(sent);
        message.from = vec![postio_model::EmailAddress::new(
            Some("Ada"),
            "ada@example.com",
        )];
        let id = repository.create(&mut message).await.expect("a message");
        let mut thread = postio_model::Thread::new(account.id);
        thread.subject = message.subject.clone();
        threads.create(&mut thread).await.expect("a thread");
        threads.add_message(thread.id, id).await.expect("threaded");
    }
    Session::open(SessionOptions::in_memory_with(database)).expect("a session")
}

fn row_time(session: &Session) -> Option<String> {
    session.focus_row_at(0).map(|row| row.time)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_zone_change_remakes_the_rows_times() {
    postio_ui::clock::freeze(at(2));
    let session = a_minute_ago().await;
    cursor_on_the_first_row(&session).await;
    // As the ticker does when it starts: the first tick is what a later one is measured against.
    session.focus_clock_tick();

    assert_eq!(
        row_time(&session).as_deref(),
        Some("23:49"),
        "a row a minute old at 21:50 UTC reads 23:49 in UTC+2"
    );

    postio_ui::clock::freeze(at(-5));
    session.focus_clock_tick();
    assert!(
        heard(&session, 5, |event| matches!(
            event,
            UiEvent::FocusTimesChanged
        ))
        .await,
        "the zone moving is said once, so the table redraws"
    );
    assert_eq!(
        row_time(&session).as_deref(),
        Some("16:49"),
        "and the row is read again in the new zone, not with the words it was made with"
    );

    session.focus_clock_tick();
    assert!(
        !heard(&session, 1, |event| matches!(
            event,
            UiEvent::FocusTimesChanged
        ))
        .await,
        "a tick that moves nothing says nothing"
    );
    postio_ui::clock::thaw();
    session.shutdown();
}
