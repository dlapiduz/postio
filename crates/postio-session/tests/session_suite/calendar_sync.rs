use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, TimeZone, Utc};
use postio_core::Event;
use postio_dav::{CalendarBackend, FakeCalendars, Fault};
use postio_model::calendar::TroubleKind;
use postio_model::ids::AccountId;
use postio_session::calendar_sync::{self, Polling};
use postio_storage::test_support;

fn start() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 23, 9, 0, 0).unwrap()
}

fn after(seconds: i64) -> jiff::Timestamp {
    postio_model::chrono_bridge::to_timestamp(start() + chrono::Duration::seconds(seconds))
}

struct World {
    fake: Arc<FakeCalendars>,
    account: AccountId,
    polling: Polling,
    events: postio_core::bridge::EventStream,
}

impl World {
    fn rounds(&self) -> usize {
        self.fake
            .requests()
            .iter()
            .filter(|request| *request == "calendars")
            .count()
    }
}

async fn world(shown: bool) -> World {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let account = test_support::account(&connection).await.id;
    drop(connection);
    let fake = Arc::new(FakeCalendars::new());
    fake.calendar("work", "Work", true);
    let backend: Arc<dyn CalendarBackend> = fake.clone();
    let (sink, events) = postio_core::bridge::event_channel();
    let polling = calendar_sync::spawn(
        database,
        Arc::new(move |asked| (asked == account).then(|| Arc::clone(&backend))),
        sink,
        shown,
        Arc::new({
            let started = tokio::time::Instant::now();
            move || start() + chrono::Duration::from_std(started.elapsed()).expect("short")
        }),
        &tokio::runtime::Handle::current(),
    );
    World {
        fake,
        account,
        polling,
        events,
    }
}

async fn at(seconds: u64) {
    tokio::time::sleep(Duration::from_secs(seconds)).await;
}

#[tokio::test(start_paused = true)]
async fn a_shown_window_polls_each_account_every_minute() {
    let world = world(true).await;

    at(1).await;
    assert_eq!(world.rounds(), 1, "the first round is at once");
    at(58).await;
    assert_eq!(world.rounds(), 1, "not before a minute");
    at(2).await;
    assert_eq!(world.rounds(), 2);
    at(60).await;
    assert_eq!(world.rounds(), 3);
}

#[tokio::test(start_paused = true)]
async fn with_no_window_shown_it_polls_every_quarter_hour() {
    let world = world(false).await;

    at(61).await;
    assert_eq!(
        world.rounds(),
        1,
        "a minute is not the cadence with no window"
    );
    at(14 * 60 - 2).await;
    assert_eq!(world.rounds(), 1);
    at(2).await;
    assert_eq!(world.rounds(), 2);
}

#[tokio::test(start_paused = true)]
async fn showing_a_window_after_a_minute_unseen_polls_at_once() {
    let world = world(false).await;
    at(5 * 60).await;
    assert_eq!(world.rounds(), 1);

    world.polling.shown(true);
    at(1).await;
    assert_eq!(world.rounds(), 2, "the minute had passed");
    at(58).await;
    assert_eq!(world.rounds(), 2);
    at(2).await;
    assert_eq!(world.rounds(), 3, "then every minute");

    world.polling.shown(false);
    at(5 * 60).await;
    assert_eq!(
        world.rounds(),
        3,
        "hidden again: a quarter hour from the last round"
    );
}

#[tokio::test(start_paused = true)]
async fn sync_now_polls_at_once_and_the_minute_counts_from_there() {
    let world = world(true).await;
    at(10).await;

    world.polling.sync_now();
    at(1).await;
    assert_eq!(world.rounds(), 2);
    at(55).await;
    assert_eq!(world.rounds(), 2);
    at(5).await;
    assert_eq!(world.rounds(), 3);
}

#[tokio::test(start_paused = true)]
async fn a_refused_password_is_trouble_from_then_until_a_round_succeeds() {
    let world = world(true).await;
    at(1).await;
    assert!(
        world.polling.troubles().is_empty(),
        "the first round synced"
    );
    while world.events.try_next().is_some() {}

    world.fake.fail_next(Fault::Unauthorized);
    at(60).await;
    let troubles = world.polling.troubles();
    assert_eq!(troubles.len(), 1);
    assert_eq!(troubles[0].0, world.account);
    assert_eq!(troubles[0].1.kind, TroubleKind::Password);
    assert_eq!(troubles[0].1.since, after(60));
    assert!(
        std::iter::from_fn(|| world.events.try_next())
            .any(|event| matches!(event, Event::CalendarChanged)),
        "the toolbar hears of it"
    );

    world.polling.shown(false);
    world.polling.shown(true);
    assert!(
        std::iter::from_fn(|| world.events.try_next())
            .any(|event| matches!(event, Event::CalendarChanged)),
        "a window shown later hears of it too"
    );

    world.fake.fail_next(Fault::Unauthorized);
    at(60).await;
    assert_eq!(
        world.polling.troubles()[0].1.since,
        after(60),
        "since the first refusal"
    );

    at(60).await;
    assert!(world.polling.troubles().is_empty());
}

#[tokio::test(start_paused = true)]
async fn nothing_polls_once_the_host_lets_go() {
    let world = world(true).await;
    at(1).await;
    let fake = Arc::clone(&world.fake);
    drop(world);

    at(5 * 60).await;
    assert_eq!(
        fake.requests()
            .iter()
            .filter(|request| *request == "calendars")
            .count(),
        1
    );
}

#[tokio::test]
async fn an_account_refused_before_its_first_sync_is_listed_with_its_trouble() {
    use postio_model::calendar::{CalendarSync, SyncTrouble};
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let account = test_support::account(&connection).await.id;
    drop(connection);
    let trouble = SyncTrouble {
        kind: TroubleKind::Password,
        since: after(0),
    };

    assert_eq!(
        postio_session::calendar::calendar_sync(&database, &[(account, trouble)])
            .await
            .expect("read"),
        vec![CalendarSync {
            account,
            synced_at: None,
            trouble: Some(trouble),
            queued: Vec::new(),
        }],
        "it has no calendars yet, and still needs its fix"
    );
}
