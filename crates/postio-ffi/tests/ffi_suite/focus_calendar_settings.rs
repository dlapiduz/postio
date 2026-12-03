use postio_ffi::{
    CalendarDefaultFfi, CalendarSyncRowFfi, Session, SessionOptions, SyncActionFfi, SyncStateFfi,
    UiEvent, calendars_turn_off_question,
};
use postio_storage::repository::CalendarRepository;
use postio_storage::test_support;

use crate::focus::heard;

fn row(account: i64, state: SyncStateFfi, changes: &[&str]) -> CalendarSyncRowFfi {
    CalendarSyncRowFfi {
        account,
        title: "ada@example.com".to_owned(),
        detail: String::new(),
        said: String::new(),
        state,
        action: Some(SyncActionFfi::SyncNow),
        changes: changes.iter().map(|s| s.to_string()).collect(),
    }
}

#[test]
fn the_question_names_the_account_and_counts_what_is_lost() {
    let rows = vec![
        row(1, SyncStateFfi::Healthy, &[]),
        row(
            1,
            SyncStateFfi::Waiting,
            &["Harbor review (new)", "Standup (changed)"],
        ),
    ];
    let question = calendars_turn_off_question(rows, 1).expect("an account with a healthy row");
    assert_eq!(question.heading, "Turn off calendars for ada@example.com?");
    assert!(
        question.body.contains("2 changes not yet synced are lost."),
        "{}",
        question.body
    );
}

#[test]
fn an_account_with_nothing_waiting_asks_with_no_loss_sentence() {
    let rows = vec![row(1, SyncStateFfi::Healthy, &[])];
    let question = calendars_turn_off_question(rows, 1).expect("the account");
    assert!(!question.body.contains("lost"), "{}", question.body);
}

#[test]
fn an_account_with_only_a_waiting_row_asks_nothing() {
    let rows = vec![row(1, SyncStateFfi::Waiting, &["Standup (new)"])];
    assert!(calendars_turn_off_question(rows, 1).is_none());
}

async fn with_local_calendar() -> std::sync::Arc<Session> {
    let database = test_support::memory().await;
    {
        let connection = database.connect().await.expect("a connection");
        CalendarRepository::new(&connection)
            .local()
            .await
            .expect("On this computer");
    }
    Session::open(SessionOptions::in_memory_with(database)).expect("a session")
}

#[tokio::test(flavor = "multi_thread")]
async fn opening_shows_the_local_calendar_and_shown_reminder_default_all_round_trip() {
    let session = with_local_calendar().await;
    let s = session.clone();
    tokio::task::spawn_blocking(move || s.focus_calendars_settings_opened())
        .await
        .expect("opened");

    let mut view = None;
    assert!(
        heard(&session, 20, |event| match event {
            UiEvent::FocusCalendarsSettings { view: said } if !said.groups.is_empty() => {
                view = Some(said.clone());
                true
            }
            _ => false,
        })
        .await,
        "the local calendar's settings arrive once calendars are read"
    );
    let view = view.expect("seen");
    let calendar = view
        .groups
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| row.name == "On this computer")
        .expect("the local calendar is listed");
    assert!(calendar.shown, "a fresh calendar starts shown");
    let id = calendar.id;

    let s = session.clone();
    tokio::task::spawn_blocking(move || s.focus_calendar_set_shown(id, false))
        .await
        .expect("set shown");
    assert!(
        heard(&session, 20, |event| match event {
            UiEvent::FocusCalendarsSettings { view } => view
                .groups
                .iter()
                .flat_map(|group| &group.rows)
                .any(|row| row.id == id && !row.shown),
            _ => false,
        })
        .await,
        "hiding the calendar redraws it unshown"
    );

    let s = session.clone();
    tokio::task::spawn_blocking(move || s.focus_calendar_set_reminder(id, Some(30)))
        .await
        .expect("set reminder");
    assert!(
        heard(&session, 20, |event| match event {
            UiEvent::FocusCalendarsSettings { view } => view
                .groups
                .iter()
                .flat_map(|group| &group.rows)
                .any(|row| row.id == id && row.reminder == Some(30)),
            _ => false,
        })
        .await,
        "the reminder round-trips"
    );

    let s = session.clone();
    tokio::task::spawn_blocking(move || {
        s.focus_calendar_set_default_for(id, Some(CalendarDefaultFfi::WorkHours))
    })
    .await
    .expect("set default");
    assert!(
        heard(&session, 20, |event| match event {
            UiEvent::FocusCalendarsSettings { view } => view
                .groups
                .iter()
                .flat_map(|group| &group.rows)
                .any(|row| row.id == id && row.default_for == Some(CalendarDefaultFfi::WorkHours)),
            _ => false,
        })
        .await,
        "the default-for choice round-trips"
    );
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_stops_further_redraws_from_a_later_change() {
    let session = with_local_calendar().await;
    let s = session.clone();
    tokio::task::spawn_blocking(move || s.focus_calendars_settings_opened())
        .await
        .expect("opened");
    assert!(
        heard(&session, 20, |event| matches!(
            event,
            UiEvent::FocusCalendarsSettings { view } if !view.groups.is_empty()
        ))
        .await
    );
    // Opening asks twice (calendars, then sync); drain the second so closing is not credited for it.
    while heard_within_quiet(&session).await {}

    let s = session.clone();
    tokio::task::spawn_blocking(move || s.focus_calendars_settings_closed())
        .await
        .expect("closed");
    let s = session.clone();
    tokio::task::spawn_blocking(move || s.focus_calendars_sync_now())
        .await
        .expect("sync now");
    assert!(
        !heard_within_quiet(&session).await,
        "a closed pane is not redrawn"
    );
    session.shutdown();
}

async fn heard_within_quiet(session: &Session) -> bool {
    crate::focus::heard_within(session, std::time::Duration::from_millis(300), |event| {
        matches!(event, UiEvent::FocusCalendarsSettings { .. })
    })
    .await
}
