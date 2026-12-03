use postio_model::calendar::{AgendaAnchor, EventStatus};
use postio_storage::repository::{CalendarRepository, StoredEvent, StoredOccurrence};
use postio_storage::test_support::{self, counting::counted_async};

fn day(n: i64) -> jiff::Timestamp {
    jiff::civil::datetime(2026, 1, 1, 9, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .unwrap()
        .timestamp()
        + jiff::SignedDuration::from_hours(24 * n)
}

async fn filled(days: i64) -> (impl Sized, postio_storage::Checkout) {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let calendars = CalendarRepository::new(&connection);
    let local = calendars.local().await.expect("local").id;
    for n in 0..days {
        let at = day(n);
        let event = calendars
            .put_event(&StoredEvent {
                calendar: local,
                uid: format!("event{n}@example.com"),
                href: None,
                etag: None,
                object: b"ours".to_vec(),
                title: format!("Event {n}"),
                location: String::new(),
                starts_at: at,
                recurs: false,
                status: EventStatus::Confirmed,
                my_partstat: None,
                source_message: None,
            })
            .await
            .expect("stored");
        calendars
            .set_occurrences(
                event,
                &[StoredOccurrence {
                    start: at,
                    end: at + jiff::SignedDuration::from_mins(30),
                    all_day: false,
                    floating: false,
                    recurrence_id: None,
                }],
            )
            .await
            .expect("its occurrence");
    }
    (database, connection)
}

#[tokio::test]
async fn a_view_reads_one_statement_and_only_the_occurrences_in_its_range() {
    let (_database, connection) = filled(400).await;
    let calendars = CalendarRepository::new(&connection);
    let week = (day(100), day(107));
    let _ = calendars.occurrences_in(week.0, week.1).await.unwrap();

    let mut found = 0;
    let counts = counted_async(|| async {
        found = calendars
            .occurrences_in(week.0, week.1)
            .await
            .unwrap()
            .len();
    })
    .await;

    assert_eq!(found, 7);
    assert_eq!(counts.statements, 1, "{counts:?}");
    assert_eq!(
        counts.rows, 7,
        "the rows are the week's, not the calendar's four hundred days: {counts:?}"
    );
}

#[tokio::test]
async fn the_plan_reads_one_statement_and_no_more_rows_than_its_limit() {
    let (_database, connection) = filled(400).await;
    let calendars = CalendarRepository::new(&connection);
    let _ = calendars
        .agenda(AgendaAnchor::From(day(50)), 20)
        .await
        .unwrap();

    let mut found = 0;
    let counts = counted_async(|| async {
        found = calendars
            .agenda(AgendaAnchor::From(day(50)), 20)
            .await
            .unwrap()
            .len();
    })
    .await;

    assert_eq!(found, 20);
    assert_eq!(counts.statements, 1, "{counts:?}");
    assert_eq!(counts.rows, 20, "{counts:?}");
}

#[tokio::test]
async fn a_clash_check_reads_one_statement_however_full_the_calendar() {
    let (_database, connection) = filled(400).await;
    let calendars = CalendarRepository::new(&connection);
    let _ = calendars
        .clashes(
            day(200),
            day(200) + jiff::SignedDuration::from_hours(1),
            "none",
        )
        .await
        .unwrap();

    let mut found = 0;
    let counts = counted_async(|| async {
        found = calendars
            .clashes(
                day(200),
                day(200) + jiff::SignedDuration::from_hours(1),
                "none",
            )
            .await
            .unwrap()
            .len();
    })
    .await;

    assert_eq!(found, 1);
    assert_eq!(counts.statements, 1, "{counts:?}");
    assert_eq!(counts.rows, 1, "{counts:?}");
}
