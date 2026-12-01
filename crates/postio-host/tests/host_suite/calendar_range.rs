use chrono::{DateTime, Duration, TimeZone, Utc};
use postio_host::calendar::{NewObject, clashes, occurrences_in, store_object};
use postio_model::calendar::{ClashQuery, NewCalendar, RangeOccurrence};
use postio_model::chrono_bridge::to_timestamp;
use postio_model::ids::CalendarId;
use postio_storage::Store;
use postio_storage::repository::{CalendarRepository, StoredEvent, StoredOccurrence};
use postio_storage::test_support::{self, counting::counted_async};

const DST: &[u8] =
    include_bytes!("../../../postio-calendar/tests/fixtures/weekly-dst-exception.ics");

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 10, 1, 8, 0, 0).unwrap()
}

fn instant(month: u32, day: u32, hour: u32, minute: u32) -> jiff::Timestamp {
    to_timestamp(at(month, day, hour, minute))
}

fn at(month: u32, day: u32, hour: u32, minute: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, month, day, hour, minute, 0)
        .unwrap()
}

fn timed(uid: &str, title: &str, start: &str, end: &str, extra: &str) -> Vec<u8> {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Postio tests//EN\r\nBEGIN:VEVENT\r\nUID:{uid}\r\n\
         DTSTAMP:20260101T000000Z\r\nDTSTART:{start}\r\nDTEND:{end}\r\nSUMMARY:{title}\r\n{extra}\
         END:VEVENT\r\nEND:VCALENDAR\r\n"
    )
    .into_bytes()
}

fn all_day(uid: &str, title: &str, first: &str, after_last: &str) -> Vec<u8> {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Postio tests//EN\r\nBEGIN:VEVENT\r\nUID:{uid}\r\n\
         DTSTAMP:20260101T000000Z\r\nDTSTART;VALUE=DATE:{first}\r\nDTEND;VALUE=DATE:{after_last}\r\n\
         SUMMARY:{title}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    )
    .into_bytes()
}

fn daily(uid: &str) -> Vec<u8> {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Postio tests//EN\r\nBEGIN:VEVENT\r\nUID:{uid}\r\n\
         DTSTAMP:20260101T000000Z\r\nDTSTART:20260101T090000Z\r\nDURATION:PT15M\r\n\
         RRULE:FREQ=DAILY\r\nSUMMARY:Standup\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    )
    .into_bytes()
}

async fn local(database: &Store) -> CalendarId {
    let connection = database.connect().await.expect("connection");
    CalendarRepository::new(&connection)
        .local()
        .await
        .expect("local")
        .id
}

async fn calendar(database: &Store, name: &str, writable: bool) -> CalendarId {
    let connection = database.connect().await.expect("connection");
    let account = test_support::account(&connection).await;
    CalendarRepository::new(&connection)
        .create(&NewCalendar {
            account: Some(account.id),
            href: Some(format!("/cal/{name}/")),
            name: name.to_owned(),
            colour: None,
            writable,
            schedules: false,
        })
        .await
        .expect("calendar")
}

async fn put(database: &Store, calendar: CalendarId, ics: &[u8], partstat: Option<&str>) {
    store_object(
        database,
        NewObject {
            calendar,
            ics,
            href: None,
            etag: None,
            my_partstat: partstat.map(str::to_owned),
            source_message: None,
        },
        &jiff::tz::TimeZone::UTC,
        postio_model::chrono_bridge::to_timestamp(now()),
    )
    .await
    .expect("stored");
}

async fn store(database: &Store, ics: &[u8]) {
    let local = local(database).await;
    put(database, local, ics, None).await;
}

async fn within(database: &Store, from: DateTime<Utc>, to: DateTime<Utc>) -> Vec<RangeOccurrence> {
    occurrences_in(
        database,
        to_timestamp(from),
        to_timestamp(to),
        &jiff::tz::TimeZone::UTC,
        postio_model::chrono_bridge::to_timestamp(now()),
    )
    .await
    .expect("a range")
}

fn titles(rows: &[RangeOccurrence]) -> Vec<&str> {
    rows.iter().map(|row| row.entry.title.as_str()).collect()
}

#[tokio::test]
async fn a_range_is_half_open_so_an_event_ending_at_its_start_is_outside() {
    let database = test_support::memory().await;
    store(
        &database,
        &timed(
            "a@example.com",
            "First",
            "20261005T090000Z",
            "20261005T100000Z",
            "",
        ),
    )
    .await;
    store(
        &database,
        &timed(
            "b@example.com",
            "Second",
            "20261005T100000Z",
            "20261005T110000Z",
            "",
        ),
    )
    .await;

    assert_eq!(
        titles(&within(&database, at(10, 5, 10, 0), at(10, 5, 11, 0)).await),
        ["Second"]
    );
    assert_eq!(
        titles(&within(&database, at(10, 5, 9, 30), at(10, 5, 10, 0)).await),
        ["First"]
    );
    assert_eq!(
        titles(&within(&database, at(10, 5, 9, 59), at(10, 5, 10, 1)).await),
        ["First", "Second"]
    );
}

#[tokio::test]
async fn an_event_that_began_before_the_range_and_runs_into_it_is_in_it() {
    let database = test_support::memory().await;
    store(
        &database,
        &timed(
            "long@example.com",
            "Workshop",
            "20261005T220000Z",
            "20261006T020000Z",
            "",
        ),
    )
    .await;

    let rows = within(&database, at(10, 6, 0, 0), at(10, 7, 0, 0)).await;

    assert_eq!(titles(&rows), ["Workshop"]);
}

#[tokio::test]
async fn an_all_day_event_spanning_a_week_is_in_each_day_it_covers_and_in_no_other() {
    let database = test_support::memory().await;
    store(
        &database,
        &all_day("trip@example.com", "Field trip", "20261012", "20261019"),
    )
    .await;

    for day in 12..=18 {
        let rows = within(&database, at(10, day, 0, 0), at(10, day + 1, 0, 0)).await;
        assert_eq!(titles(&rows), ["Field trip"], "day {day}");
        assert!(rows[0].entry.all_day);
    }
    assert!(
        within(&database, at(10, 11, 0, 0), at(10, 12, 0, 0))
            .await
            .is_empty()
    );
    assert!(
        within(&database, at(10, 19, 0, 0), at(10, 20, 0, 0))
            .await
            .is_empty()
    );
    assert_eq!(
        titles(&within(&database, at(10, 15, 12, 0), at(10, 15, 13, 0)).await),
        ["Field trip"],
        "a window inside the span finds an event that began days before it"
    );
}

#[tokio::test]
async fn a_recurring_event_s_exception_replaces_its_day_and_an_excluded_week_is_empty() {
    let database = test_support::memory().await;
    store(&database, DST).await;

    let moved = within(&database, at(10, 27, 4, 0), at(10, 28, 4, 0)).await;
    assert_eq!(moved.len(), 1, "{moved:?}");
    assert_eq!(moved[0].entry.start, instant(10, 27, 18, 0));
    assert_eq!(
        moved[0].entry.recurrence_id.as_deref(),
        Some("20261027T093000")
    );

    let excluded = within(&database, at(10, 20, 4, 0), at(10, 21, 4, 0)).await;
    assert!(excluded.is_empty(), "{excluded:?}");
}

#[tokio::test]
async fn the_day_the_clocks_go_back_is_twenty_five_hours_and_the_next_tuesday_keeps_its_wall_time()
{
    let database = test_support::memory().await;
    store(&database, DST).await;

    let sunday = within(&database, at(11, 1, 4, 0), at(11, 2, 5, 0)).await;
    assert!(sunday.is_empty());

    let tuesday = within(&database, at(11, 3, 5, 0), at(11, 4, 5, 0)).await;
    assert_eq!(tuesday.len(), 1);
    assert_eq!(tuesday[0].entry.start, instant(11, 3, 14, 30));
}

#[tokio::test]
async fn the_same_uid_on_two_calendars_is_one_result_that_names_both() {
    let database = test_support::memory().await;
    let google = calendar(&database, "Google", true).await;
    let icloud = calendar(&database, "iCloud", true).await;
    let ics = timed(
        "shared@example.com",
        "Planning",
        "20261005T090000Z",
        "20261005T100000Z",
        "",
    );
    put(&database, google, &ics, None).await;
    put(&database, icloud, &ics, None).await;

    let rows = within(&database, at(10, 5, 0, 0), at(10, 6, 0, 0)).await;

    assert_eq!(rows.len(), 1, "{rows:?}");
    let names: Vec<&str> = rows[0]
        .calendars
        .iter()
        .map(|mark| mark.name.as_str())
        .collect();
    assert_eq!(names, ["Google", "iCloud"]);
    assert_eq!(rows[0].uid, "shared@example.com");
}

#[tokio::test]
async fn the_primary_copy_is_the_one_on_a_calendar_the_person_can_write_even_if_it_is_newer() {
    let database = test_support::memory().await;
    let subscribed = calendar(&database, "Subscribed", false).await;
    let work = calendar(&database, "Work", true).await;
    let ics = timed(
        "shared@example.com",
        "Planning",
        "20261005T090000Z",
        "20261005T100000Z",
        "",
    );
    put(&database, subscribed, &ics, None).await;
    put(&database, work, &ics, None).await;

    let rows = within(&database, at(10, 5, 0, 0), at(10, 6, 0, 0)).await;

    assert_eq!(rows[0].entry.calendar, work);
    assert_eq!(rows[0].calendars[0].calendar, work);
    assert_eq!(rows[0].calendars[1].calendar, subscribed);
}

#[tokio::test]
async fn among_writable_copies_the_primary_is_the_calendar_created_first() {
    let database = test_support::memory().await;
    let first = calendar(&database, "First", true).await;
    let second = calendar(&database, "Second", true).await;
    let ics = timed(
        "shared@example.com",
        "Planning",
        "20261005T090000Z",
        "20261005T100000Z",
        "",
    );
    put(&database, second, &ics, None).await;
    put(&database, first, &ics, None).await;

    let rows = within(&database, at(10, 5, 0, 0), at(10, 6, 0, 0)).await;

    assert_eq!(rows[0].entry.calendar, first);
}

#[tokio::test]
async fn two_occurrences_of_one_uid_are_two_results_not_a_duplicate() {
    let database = test_support::memory().await;
    store(&database, &daily("standup@example.com")).await;

    let rows = within(&database, at(10, 5, 0, 0), at(10, 7, 0, 0)).await;

    let starts: Vec<jiff::Timestamp> = rows.iter().map(|row| row.entry.start).collect();
    assert_eq!(
        starts,
        [instant(10, 5, 9, 0), instant(10, 6, 9, 0)],
        "one result per day, in order: a grid keys each occurrence by its start"
    );
}

#[tokio::test]
async fn a_hidden_calendar_s_events_are_not_in_a_range() {
    let database = test_support::memory().await;
    let local = local(&database).await;
    store(
        &database,
        &timed(
            "a@example.com",
            "Mine",
            "20261005T090000Z",
            "20261005T100000Z",
            "",
        ),
    )
    .await;
    assert_eq!(
        titles(&within(&database, at(10, 5, 0, 0), at(10, 6, 0, 0)).await),
        ["Mine"],
        "shown, it is found"
    );
    let connection = database.connect().await.expect("connection");
    postio_storage::sql::execute(
        &connection,
        "UPDATE calendars SET shown = 0 WHERE id = ?1",
        [local.get()],
    )
    .await
    .expect("hidden");

    assert!(
        within(&database, at(10, 5, 0, 0), at(10, 6, 0, 0))
            .await
            .is_empty()
    );
}

#[tokio::test]
async fn a_range_past_the_expanded_horizon_expands_the_rule_to_reach_it() {
    let database = test_support::memory().await;
    store(&database, &daily("standup@example.com")).await;
    let old = String::from_utf8(daily("old@example.com"))
        .unwrap()
        .replace("20260101", "20200101");
    store(&database, old.as_bytes()).await;
    let later = now() + Duration::days(4 * 365);

    let rows = within(&database, later, later + Duration::days(2)).await;
    let before = within(
        &database,
        now() - Duration::days(3 * 365),
        now() - Duration::days(3 * 365) + Duration::days(2),
    )
    .await;

    assert_eq!(
        rows.iter()
            .filter(|row| row.uid == "standup@example.com")
            .count(),
        2,
        "{rows:?}"
    );
    assert_eq!(titles(&before), ["Standup"; 2], "{before:?}");
    assert!(before.iter().all(|row| row.uid == "old@example.com"));
    assert!(rows.iter().all(|row| row.entry.start >= to_timestamp(later)
        && row.entry.start < to_timestamp(later + Duration::days(2))));
}

#[tokio::test]
async fn a_range_wider_than_a_quarter_is_cut_to_a_quarter() {
    let database = test_support::memory().await;
    store(&database, &daily("standup@example.com")).await;

    let rows = within(
        &database,
        at(10, 1, 0, 0),
        at(10, 1, 0, 0) + Duration::days(400),
    )
    .await;

    assert_eq!(rows.len(), 92);
    assert_eq!(
        rows.first().map(|row| row.entry.start),
        Some(instant(10, 1, 9, 0))
    );
    assert_eq!(
        rows.last().map(|row| row.entry.start),
        Some(instant(12, 31, 9, 0)),
        "the cut keeps the first 92 days, not any 92 rows"
    );
}

async fn with_occurrences(count: usize) -> Store {
    let database = test_support::memory().await;
    let calendar = local(&database).await;
    let connection = database.connect().await.expect("connection");
    let calendars = CalendarRepository::new(&connection);
    let event = calendars
        .put_event(&StoredEvent {
            calendar,
            uid: "many@example.com".to_owned(),
            href: None,
            etag: None,
            object: daily("many@example.com"),
            title: "Many".to_owned(),
            location: String::new(),
            starts_at: to_timestamp(now()),
            recurs: false,
            status: postio_model::calendar::EventStatus::Confirmed,
            my_partstat: None,
            source_message: None,
        })
        .await
        .expect("event");
    let rows: Vec<StoredOccurrence> = (0..count)
        .map(|n| StoredOccurrence {
            start: to_timestamp(now() + Duration::minutes(n as i64)),
            end: to_timestamp(now() + Duration::minutes(n as i64 + 1)),
            all_day: false,
            floating: false,
            recurrence_id: None,
        })
        .collect();
    calendars.add_occurrences(event, &rows).await.expect("rows");
    database
}

#[tokio::test]
async fn a_range_costs_the_same_statements_and_rows_at_fifty_thousand_occurrences() {
    let few = with_occurrences(60).await;
    let many = with_occurrences(50_000).await;
    let to = now() + Duration::minutes(60);
    let _ = within(&few, now(), to).await;
    let _ = within(&many, now(), to).await;

    let mut found = 0;
    let small = counted_async(|| async { found = within(&few, now(), to).await.len() }).await;
    let large = counted_async(|| async { found = within(&many, now(), to).await.len() }).await;

    assert_eq!(found, 60);
    assert_eq!(
        small.statements, large.statements,
        "a range grew with the store"
    );
    assert!(
        large.statements <= 3,
        "a range took {} statements",
        large.statements
    );
    assert_eq!(
        small.rows, large.rows,
        "a range read rows outside its window"
    );
    assert!(
        large.rows <= 64,
        "a range read {} rows for 60 results",
        large.rows
    );
}

async fn clash_world() -> Store {
    let database = test_support::memory().await;
    store(
        &database,
        &timed(
            "mine@example.com",
            "Review",
            "20261005T100000Z",
            "20261005T110000Z",
            "",
        ),
    )
    .await;
    store(
        &database,
        &timed(
            "over@example.com",
            "Overlaps",
            "20261005T103000Z",
            "20261005T113000Z",
            "",
        ),
    )
    .await;
    store(
        &database,
        &timed(
            "before@example.com",
            "Back to back",
            "20261005T090000Z",
            "20261005T100000Z",
            "",
        ),
    )
    .await;
    store(
        &database,
        &timed(
            "early@example.com",
            "Early and long",
            "20261005T080000Z",
            "20261005T101500Z",
            "",
        ),
    )
    .await;
    store(
        &database,
        &all_day("holiday@example.com", "Holiday", "20261005", "20261006"),
    )
    .await;
    store(
        &database,
        &timed(
            "cancelled@example.com",
            "Cancelled",
            "20261005T100000Z",
            "20261005T110000Z",
            "STATUS:CANCELLED\r\n",
        ),
    )
    .await;
    let local = local(&database).await;
    put(
        &database,
        local,
        &timed(
            "declined@example.com",
            "Declined",
            "20261005T100000Z",
            "20261005T110000Z",
            "",
        ),
        Some("DECLINED"),
    )
    .await;
    database
}

async fn first_of(database: &Store, title: &str) -> postio_model::calendar::AgendaCursor {
    within(database, at(10, 5, 0, 0), at(10, 6, 0, 0))
        .await
        .into_iter()
        .find(|row| row.entry.title == title)
        .expect("seeded")
        .entry
        .cursor()
}

#[tokio::test]
async fn an_occurrence_clashes_with_timed_events_that_overlap_it_and_not_with_back_to_back_ones() {
    let database = clash_world().await;
    let review = first_of(&database, "Review").await;

    let found = clashes(
        &database,
        ClashQuery::Occurrence(review),
        &jiff::tz::TimeZone::UTC,
        postio_model::chrono_bridge::to_timestamp(now()),
    )
    .await
    .expect("clashes");

    assert_eq!(titles(&found), ["Early and long", "Overlaps"]);
}

#[tokio::test]
async fn clashes_leave_out_all_day_declined_and_cancelled_events_and_the_event_itself() {
    let database = clash_world().await;
    let review = first_of(&database, "Review").await;

    let found = clashes(
        &database,
        ClashQuery::Occurrence(review),
        &jiff::tz::TimeZone::UTC,
        postio_model::chrono_bridge::to_timestamp(now()),
    )
    .await
    .expect("clashes");

    for left_out in ["Holiday", "Declined", "Cancelled", "Review", "Back to back"] {
        assert!(
            !titles(&found).contains(&left_out),
            "{left_out} clashed: {found:?}"
        );
    }
}

#[tokio::test]
async fn a_proposed_time_not_yet_stored_clashes_with_what_it_overlaps() {
    let database = clash_world().await;

    let found = clashes(
        &database,
        ClashQuery::Proposed {
            start: instant(10, 5, 11, 0),
            end: instant(10, 5, 12, 0),
            uid: None,
        },
        &jiff::tz::TimeZone::UTC,
        postio_model::chrono_bridge::to_timestamp(now()),
    )
    .await
    .expect("clashes");

    assert_eq!(titles(&found), ["Overlaps"]);
}

#[tokio::test]
async fn an_invitation_s_own_uid_already_stored_on_another_calendar_does_not_clash_with_itself() {
    let database = clash_world().await;

    let found = clashes(
        &database,
        ClashQuery::Proposed {
            start: instant(10, 5, 10, 30),
            end: instant(10, 5, 11, 0),
            uid: Some("over@example.com".to_owned()),
        },
        &jiff::tz::TimeZone::UTC,
        postio_model::chrono_bridge::to_timestamp(now()),
    )
    .await
    .expect("clashes");

    assert_eq!(titles(&found), ["Review"]);
}

#[tokio::test]
async fn a_clash_costs_a_fixed_number_of_statements() {
    let database = clash_world().await;
    let review = first_of(&database, "Review").await;
    let _ = clashes(
        &database,
        ClashQuery::Occurrence(review),
        &jiff::tz::TimeZone::UTC,
        postio_model::chrono_bridge::to_timestamp(now()),
    )
    .await;

    let counts = counted_async(|| async {
        let _ = clashes(
            &database,
            ClashQuery::Occurrence(review),
            &jiff::tz::TimeZone::UTC,
            postio_model::chrono_bridge::to_timestamp(now()),
        )
        .await;
    })
    .await;

    assert!(
        counts.statements <= 4,
        "a clash read took {} statements",
        counts.statements
    );
}
