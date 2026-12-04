use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use postio_dav::{FakeCalendars, Fault};
use postio_model::calendar::{
    ConflictField, ConflictResolution, ConflictSide, EventConflict, FieldValue,
};
use postio_model::egress::{EgressOutcome, EgressSubsystem};
use postio_model::ids::{AccountId, CalendarId, EventId};
use postio_storage::Store;
use postio_storage::repository::{CalendarRepository, ChangeKind, EgressLogRepository, HeldEvent};
use postio_storage::test_support;
use postio_sync::caldav::sync_account;

fn now() -> Timestamp {
    "2026-11-23T09:00:00Z".parse().unwrap()
}

fn event(uid: &str, title: &str, location: &str, start: Timestamp) -> Vec<u8> {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//t//EN\r\nBEGIN:VEVENT\r\nUID:{uid}\r\n\
         DTSTAMP:20260101T000000Z\r\nDTSTART:{}\r\nDURATION:PT30M\r\nSUMMARY:{title}\r\n\
         LOCATION:{location}\r\nSEQUENCE:0\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        start.strftime("%Y%m%dT%H%M%SZ")
    )
    .into_bytes()
}

struct World {
    database: Store,
    account: AccountId,
    fake: FakeCalendars,
}

async fn world() -> World {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let account = test_support::account(&connection).await.id;
    drop(connection);
    let fake = FakeCalendars::new();
    fake.calendar("work", "Work", true)
        .calendar("holidays", "Holidays", false);
    fake.store(
        "work",
        "near.ics",
        &event(
            "near@example.com",
            "Standup",
            "Room 2",
            now() + SignedDuration::from_hours(24),
        ),
        Some(now() + SignedDuration::from_hours(24)),
    );
    fake.store(
        "work",
        "far.ics",
        &event(
            "far@example.com",
            "Old review",
            "",
            now() - SignedDuration::from_hours(900 * 24),
        ),
        Some(now() - SignedDuration::from_hours(900 * 24)),
    );
    World {
        database,
        account,
        fake,
    }
}

async fn sync(world: &World) -> postio_sync::caldav::Synced {
    sync_account(
        &world.database,
        &world.fake,
        world.account,
        now(),
        &TimeZone::UTC,
    )
    .await
    .expect("synced")
}

async fn calendar(world: &World, href: &str) -> CalendarId {
    let connection = world.database.connect().await.expect("checkout");
    CalendarRepository::new(&connection)
        .remote(world.account)
        .await
        .expect("calendars")
        .into_iter()
        .find(|known| known.href == href)
        .expect("that calendar")
        .id
}

async fn held(world: &World, href: &str) -> Option<HeldEvent> {
    let work = calendar(world, "work").await;
    let connection = world.database.connect().await.expect("checkout");
    CalendarRepository::new(&connection)
        .held_at(work, href)
        .await
        .expect("a read")
}

async fn change_here(world: &World, href: &str, edits: postio_calendar::Edits) {
    let before = held(world, href).await.expect("held");
    let after = postio_calendar::patch(
        &before.object,
        &edits,
        &postio_calendar::Scope::All,
        &TimeZone::UTC,
    )
    .expect("patched")
    .object;
    let connection = world.database.connect().await.expect("checkout");
    postio_sync::calendar::store_object_on(
        &connection,
        postio_sync::calendar::NewObject {
            calendar: before.calendar,
            ics: &after,
            href: before.href.clone(),
            etag: before.etag.clone(),
            my_partstat: None,
            source_message: None,
        },
        &TimeZone::UTC,
        now(),
    )
    .await
    .expect("stored");
    CalendarRepository::new(&connection)
        .record_change(
            Some(before.id),
            before.calendar,
            ChangeKind::Update,
            Some((&before.object, before.etag.as_deref())),
            before.href.as_deref(),
            now(),
        )
        .await
        .expect("recorded");
}

fn title(object: &[u8]) -> (String, String) {
    let event = &postio_calendar::parse_object(object).expect("parses")[0];
    (event.title.clone(), event.location.clone())
}

#[tokio::test]
async fn the_first_sync_takes_the_window_first_then_the_rest() {
    let world = world().await;

    let synced = sync(&world).await;

    assert_eq!(synced.fetched, 2);
    let requests = world.fake.requests();
    let windowed = requests
        .iter()
        .position(|r| r == "listing work windowed=true");
    let rest = requests
        .iter()
        .position(|r| r == "listing work windowed=false");
    assert!(windowed < rest && windowed.is_some(), "{requests:?}");
    assert!(held(&world, "near.ics").await.is_some());
    assert!(held(&world, "far.ics").await.is_some());
}

#[tokio::test]
async fn the_next_sync_asks_only_for_changes_since_its_token() {
    let world = world().await;
    sync(&world).await;
    world.fake.store(
        "work",
        "near.ics",
        &event(
            "near@example.com",
            "Standup (moved)",
            "Room 3",
            now() + SignedDuration::from_hours(24),
        ),
        Some(now() + SignedDuration::from_hours(24)),
    );
    world.fake.remove("work", "far.ics");
    let before = world.fake.requests().len();

    let synced = sync(&world).await;

    let requests = world.fake.requests()[before..].to_vec();
    assert!(
        !requests.iter().any(|r| r.starts_with("listing work")),
        "no listing once a token is held: {requests:?}"
    );
    assert_eq!((synced.fetched, synced.removed), (1, 1));
    let near = held(&world, "near.ics").await.expect("kept");
    assert_eq!(title(&near.object).0, "Standup (moved)");
    assert!(held(&world, "far.ics").await.is_none());
}

#[tokio::test]
async fn an_expired_token_starts_that_calendar_over() {
    let world = world().await;
    sync(&world).await;
    let work = calendar(&world, "work").await;
    {
        let connection = world.database.connect().await.expect("checkout");
        CalendarRepository::new(&connection)
            .set_synced(work, Some("a-token-the-server-forgot"), now())
            .await
            .expect("set");
    }

    sync(&world).await;

    let requests = world.fake.requests();
    assert_eq!(
        requests
            .iter()
            .filter(|r| *r == "listing work windowed=true")
            .count(),
        2,
        "{requests:?}"
    );
    assert!(held(&world, "near.ics").await.is_some());
}

#[tokio::test]
async fn a_change_the_server_also_changed_merges_when_the_fields_differ() {
    let world = world().await;
    sync(&world).await;
    change_here(
        &world,
        "near.ics",
        postio_calendar::Edits {
            title: Some("Standup (short)".to_owned()),
            ..postio_calendar::Edits::default()
        },
    )
    .await;
    world.fake.store(
        "work",
        "near.ics",
        &event(
            "near@example.com",
            "Standup",
            "Room 9",
            now() + SignedDuration::from_hours(24),
        ),
        Some(now() + SignedDuration::from_hours(24)),
    );

    let synced = sync(&world).await;

    assert_eq!((synced.sent, synced.conflicts), (1, 0));
    let (_, server) = world
        .fake
        .object("work", "near.ics")
        .expect("on the server");
    assert_eq!(
        title(&server),
        ("Standup (short)".to_owned(), "Room 9".to_owned())
    );
    let here = held(&world, "near.ics").await.expect("here");
    assert_eq!(title(&here.object), title(&server));
}

#[tokio::test]
async fn the_same_field_changed_on_both_sides_is_a_conflict_and_nothing_is_lost() {
    let world = world().await;
    sync(&world).await;
    change_here(
        &world,
        "near.ics",
        postio_calendar::Edits {
            title: Some("Ours".to_owned()),
            ..postio_calendar::Edits::default()
        },
    )
    .await;
    world.fake.store(
        "work",
        "near.ics",
        &event(
            "near@example.com",
            "Theirs",
            "Room 2",
            now() + SignedDuration::from_hours(24),
        ),
        Some(now() + SignedDuration::from_hours(24)),
    );

    let synced = sync(&world).await;

    assert_eq!(synced.conflicts, 1);
    let (_, server) = world
        .fake
        .object("work", "near.ics")
        .expect("on the server");
    assert_eq!(title(&server).0, "Theirs");
    let here = held(&world, "near.ics").await.expect("here");
    assert_eq!(title(&here.object).0, "Ours");
}

async fn conflicted(world: &World, ours: &str, theirs: &str) -> HeldEvent {
    sync(world).await;
    change_here(
        world,
        "near.ics",
        postio_calendar::Edits {
            title: Some(ours.to_owned()),
            location: Some("Room 7".to_owned()),
            ..postio_calendar::Edits::default()
        },
    )
    .await;
    server_title(world, theirs);
    assert_eq!(sync(world).await.conflicts, 1);
    held(world, "near.ics").await.expect("here")
}

fn server_title(world: &World, title: &str) {
    world.fake.store(
        "work",
        "near.ics",
        &event(
            "near@example.com",
            title,
            "Room 2",
            now() + SignedDuration::from_hours(24),
        ),
        Some(now() + SignedDuration::from_hours(24)),
    );
}

async fn resolve(world: &World, event: EventId, resolution: ConflictResolution) {
    let connection = world.database.connect().await.expect("checkout");
    postio_sync::caldav::resolve_conflict(&connection, event, &resolution, now(), &TimeZone::UTC)
        .await
        .expect("resolved");
}

async fn conflict_of(world: &World, event: EventId) -> Option<EventConflict> {
    let connection = world.database.connect().await.expect("checkout");
    postio_sync::caldav::conflict(&connection, event)
        .await
        .expect("read")
}

fn on_server(world: &World) -> (String, String) {
    title(
        &world
            .fake
            .object("work", "near.ics")
            .expect("on the server")
            .1,
    )
}

#[tokio::test]
async fn a_conflict_keeps_their_version_and_names_the_field_both_changed() {
    let world = world().await;
    let here = conflicted(&world, "Ours", "Theirs").await;

    let table = conflict_of(&world, here.id).await.expect("a conflict");

    let title = table
        .rows
        .iter()
        .find(|row| row.field == ConflictField::Title)
        .expect("a title row");
    assert!(title.both_changed);
    assert_eq!(
        (&title.mine, &title.theirs),
        (
            &FieldValue::Text("Ours".to_owned()),
            &FieldValue::Text("Theirs".to_owned())
        )
    );
    let place = table
        .rows
        .iter()
        .find(|row| row.field == ConflictField::Where)
        .expect("a where row");
    assert_eq!(
        (place.both_changed, place.merged),
        (false, ConflictSide::Mine)
    );
    assert_eq!(table.title, "Ours");
}

#[tokio::test]
async fn keeping_mine_sends_it_over_theirs_and_leaves_no_conflict() {
    let world = world().await;
    let here = conflicted(&world, "Ours", "Theirs").await;

    resolve(&world, here.id, ConflictResolution::KeepMine).await;
    let synced = sync(&world).await;

    assert_eq!((synced.sent, synced.conflicts), (1, 0));
    assert_eq!(on_server(&world), ("Ours".to_owned(), "Room 7".to_owned()));
    assert!(conflict_of(&world, here.id).await.is_none());
}

#[tokio::test]
async fn keeping_theirs_puts_it_here_and_sends_nothing() {
    let world = world().await;
    let here = conflicted(&world, "Ours", "Theirs").await;

    resolve(&world, here.id, ConflictResolution::KeepTheirs).await;
    let synced = sync(&world).await;

    assert_eq!((synced.sent, synced.conflicts), (0, 0));
    let here = held(&world, "near.ics").await.expect("here");
    assert_eq!(title(&here.object), on_server(&world));
    assert_eq!(on_server(&world).0, "Theirs");
}

#[tokio::test]
async fn the_mix_takes_each_chosen_side_and_what_only_one_side_changed() {
    let world = world().await;
    let here = conflicted(&world, "Ours", "Theirs").await;

    resolve(
        &world,
        here.id,
        ConflictResolution::Mix(vec![(ConflictField::Title, ConflictSide::Theirs)]),
    )
    .await;
    sync(&world).await;

    assert_eq!(
        on_server(&world),
        ("Theirs".to_owned(), "Room 7".to_owned())
    );
}

#[tokio::test]
async fn a_third_change_made_meanwhile_is_a_new_conflict_not_overwritten() {
    let world = world().await;
    let here = conflicted(&world, "Ours", "Theirs").await;

    resolve(&world, here.id, ConflictResolution::KeepMine).await;
    server_title(&world, "Theirs again");
    let synced = sync(&world).await;

    assert_eq!(synced.conflicts, 1);
    assert_eq!(on_server(&world).0, "Theirs again");
}

#[tokio::test]
async fn an_edit_behind_a_standing_conflict_waits_for_it() {
    let world = world().await;
    let here = conflicted(&world, "Ours", "Theirs").await;
    change_here(
        &world,
        "near.ics",
        postio_calendar::Edits {
            notes: Some("Bring the slides".to_owned()),
            ..postio_calendar::Edits::default()
        },
    )
    .await;

    let synced = sync(&world).await;

    assert_eq!((synced.sent, synced.conflicts), (0, 1));
    assert_eq!(on_server(&world).0, "Theirs");
    assert!(conflict_of(&world, here.id).await.is_some());
}

#[tokio::test]
async fn a_refused_change_fails_and_the_calendar_reads_as_read_only() {
    let world = world().await;
    world.fake.store(
        "holidays",
        "new-year.ics",
        &event(
            "ny@example.com",
            "New Year",
            "",
            now() + SignedDuration::from_hours(40 * 24),
        ),
        Some(now() + SignedDuration::from_hours(40 * 24)),
    );
    sync(&world).await;
    let holidays = calendar(&world, "holidays").await;
    let before = {
        let connection = world.database.connect().await.expect("checkout");
        CalendarRepository::new(&connection)
            .held_at(holidays, "new-year.ics")
            .await
            .expect("a read")
            .expect("held")
    };
    {
        let connection = world.database.connect().await.expect("checkout");
        CalendarRepository::new(&connection)
            .record_change(
                Some(before.id),
                holidays,
                ChangeKind::Update,
                Some((&before.object, before.etag.as_deref())),
                before.href.as_deref(),
                now(),
            )
            .await
            .expect("recorded");
    }

    let synced = sync(&world).await;

    assert_eq!(synced.failed, 1);
    let connection = world.database.connect().await.expect("checkout");
    let remote = CalendarRepository::new(&connection)
        .remote(world.account)
        .await
        .expect("calendars");
    assert!(
        !remote
            .iter()
            .find(|known| known.id == holidays)
            .expect("held")
            .writable
    );
}

#[tokio::test]
async fn every_connection_is_a_caldav_row_in_the_egress_log() {
    let world = world().await;
    sync(&world).await;
    let unreachable = FakeCalendars::new();
    unreachable.fail_next(Fault::Unreachable);
    let failed = sync_account(
        &world.database,
        &unreachable,
        world.account,
        now(),
        &TimeZone::UTC,
    )
    .await;
    assert!(failed.is_err());

    let connection = world.database.connect().await.expect("checkout");
    let rows = EgressLogRepository::new(&connection)
        .recent(10)
        .await
        .expect("rows");
    let caldav: Vec<_> = rows
        .iter()
        .filter(|row| row.subsystem == EgressSubsystem::Caldav)
        .collect();
    assert_eq!(caldav.len(), 2, "{rows:?}");
    assert!(
        caldav
            .iter()
            .all(|row| row.host == "caldav.example.com" && row.account == Some(world.account))
    );
    assert!(
        caldav
            .iter()
            .any(|row| row.outcome == EgressOutcome::Failed)
    );
    assert!(
        caldav
            .iter()
            .any(|row| row.outcome == EgressOutcome::Connected)
    );
}

#[tokio::test]
async fn an_event_made_here_is_created_there_and_one_deleted_here_goes_there() {
    let world = world().await;
    sync(&world).await;
    let work = calendar(&world, "work").await;
    let ics = event(
        "new@example.com",
        "Planning",
        "",
        now() + SignedDuration::from_hours(3 * 24),
    );
    {
        let connection = world.database.connect().await.expect("checkout");
        let made = postio_sync::calendar::store_object_on(
            &connection,
            postio_sync::calendar::NewObject {
                calendar: work,
                ics: &ics,
                href: None,
                etag: None,
                my_partstat: None,
                source_message: None,
            },
            &TimeZone::UTC,
            now(),
        )
        .await
        .expect("stored");
        let calendars = CalendarRepository::new(&connection);
        calendars
            .record_change(Some(made), work, ChangeKind::Create, None, None, now())
            .await
            .expect("recorded");
        let near = calendars
            .held_at(work, "near.ics")
            .await
            .expect("read")
            .expect("held");
        calendars
            .record_change(
                Some(near.id),
                work,
                ChangeKind::Delete,
                Some((&near.object, near.etag.as_deref())),
                near.href.as_deref(),
                now(),
            )
            .await
            .expect("recorded");
        calendars.delete_event(near.id).await.expect("deleted here");
    }

    let synced = sync(&world).await;

    assert_eq!(synced.sent, 2);
    let (_, there) = world
        .fake
        .object("work", "new@example.com.ics")
        .expect("created on the server");
    assert_eq!(title(&there).0, "Planning");
    let here = held(&world, "new@example.com.ics")
        .await
        .expect("knows its href");
    assert!(here.etag.is_some());
    assert!(
        world.fake.object("work", "near.ics").is_none(),
        "gone there too"
    );
}

#[tokio::test]
async fn a_new_calendar_with_no_events_is_a_change_and_the_next_round_is_not() {
    let world = world();
    let world = world.await;
    world.fake.calendar("empty", "Empty", true);
    let first = sync(&world).await;
    assert_ne!(
        first,
        postio_sync::caldav::Synced::default(),
        "three calendars arrived, so the round says so"
    );
    let empty_only = FakeCalendars::new();
    empty_only.calendar("new", "New", true);
    let added = sync_account(
        &world.database,
        &empty_only,
        world.account,
        now(),
        &TimeZone::UTC,
    )
    .await
    .expect("synced");
    assert_ne!(
        added,
        postio_sync::caldav::Synced::default(),
        "an empty calendar is still news: the window lists it"
    );
    let again = sync_account(
        &world.database,
        &empty_only,
        world.account,
        now(),
        &TimeZone::UTC,
    )
    .await
    .expect("synced");
    assert_eq!(again.calendars, 0, "a calendar already here is not new");
}
