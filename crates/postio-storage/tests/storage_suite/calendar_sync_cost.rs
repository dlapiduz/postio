use postio_model::calendar::{EventStatus, NewCalendar};
use postio_storage::repository::{CalendarRepository, ChangeKind, PlannedReminder, StoredEvent};
use postio_storage::test_support::{self, counting::counted_async};

#[tokio::test]
async fn due_reminders_are_one_statement_and_no_more_rows_than_the_limit() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let calendars = CalendarRepository::new(&connection);
    let local = calendars.local().await.expect("local").id;
    let start = jiff::Timestamp::UNIX_EPOCH;
    let event = calendars
        .put_event(&StoredEvent {
            calendar: local,
            uid: "weekly@example.com".to_owned(),
            href: None,
            etag: None,
            object: b"ours".to_vec(),
            title: "Weekly".to_owned(),
            location: String::new(),
            starts_at: start,
            recurs: true,
            status: EventStatus::Confirmed,
            my_partstat: None,
            source_message: None,
        })
        .await
        .expect("stored");
    let planned: Vec<PlannedReminder> = (0..300)
        .map(|n| {
            let at = start + jiff::SignedDuration::from_hours(24 * n);
            PlannedReminder {
                event,
                occurrence: at,
                due: at - jiff::SignedDuration::from_mins(10),
            }
        })
        .collect();
    calendars.plan_reminders(&planned).await.expect("planned");
    let now = start + jiff::SignedDuration::from_hours(24 * 400);
    let _ = calendars.pending_by(now, 25).await.expect("warm");

    let mut found = 0;
    let counts = counted_async(|| async {
        found = calendars.pending_by(now, 25).await.expect("due").len();
    })
    .await;

    assert_eq!(found, 25);
    assert_eq!(counts.statements, 1, "{counts:?}");
    assert_eq!(
        counts.rows, 25,
        "the rows are the limit's, not the three hundred pending: {counts:?}"
    );
}

#[tokio::test]
async fn the_sync_overview_is_two_statements_however_many_accounts_and_calendars() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let calendars = CalendarRepository::new(&connection);
    let at = jiff::Timestamp::UNIX_EPOCH;
    let mut queued = 0;
    for (who, changes) in [("ada", 3), ("ben", 2)] {
        let mut account = postio_model::Account::new(
            who,
            postio_model::EmailAddress::new(Some(who), format!("{who}@example.com")),
        );
        account.incoming.host = "imap.example.com".to_owned();
        account.outgoing.host = "smtp.example.com".to_owned();
        postio_storage::repository::AccountRepository::new(&connection)
            .create(&mut account)
            .await
            .expect("an account");
        let mut first = None;
        for n in 0..3 {
            let id = calendars
                .upsert_remote(
                    account.id,
                    &NewCalendar {
                        account: Some(account.id),
                        href: Some(format!("/cal/{who}/{n}/")),
                        name: format!("Calendar {n}"),
                        colour: None,
                        writable: true,
                        schedules: false,
                    },
                )
                .await
                .expect("a remote calendar");
            first.get_or_insert(id);
        }
        for n in 0..changes {
            calendars
                .record_change(
                    None,
                    first.expect("a calendar"),
                    ChangeKind::Create,
                    None,
                    Some(&format!("{who}{n}.ics")),
                    at,
                )
                .await
                .expect("queued");
            queued += 1;
        }
    }
    let _ = calendars.sync_overview().await.expect("warm");

    let mut overview = Vec::new();
    let counts = counted_async(|| async {
        overview = calendars.sync_overview().await.expect("overview");
    })
    .await;

    assert_eq!(overview.len(), 2, "one row for each account");
    assert_eq!(
        overview.iter().map(|sync| sync.queued.len()).sum::<usize>(),
        queued
    );
    assert_eq!(
        counts.statements, 2,
        "the accounts, then their queued changes, not a read for each account: {counts:?}"
    );
    assert_eq!(
        counts.rows,
        2 + queued,
        "an account row and a row for each queued change, none for the calendars: {counts:?}"
    );
}
