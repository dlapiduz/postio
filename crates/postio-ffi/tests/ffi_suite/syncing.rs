use postio_ffi::{Session, SessionOptions, UiEvent};

fn session() -> std::sync::Arc<Session> {
    Session::open(SessionOptions::in_memory()).expect("an in-memory session")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_store_with_no_accounts_starts_nothing_and_says_so() {
    // A fresh store with no account is the ordinary first-run state, not an error.
    let session = session();
    let started = session
        .start_syncing()
        .await
        .expect("no accounts is not a failure");
    assert_eq!(
        started, 0,
        "engines were started for a store with no accounts"
    );
    session.shutdown();
}

#[test]
fn an_adopted_engine_reaches_the_slot_that_refresh_reads() {
    // `Refresh` needs the engine and is pressed long after the bus was built; an engine that never
    // reached the slot would sync and leave refresh inert.
    let session = session();
    assert!(
        !session.has_engine(),
        "a fresh session should hold no engine"
    );

    session.adopt_mock_engine_for_test();

    assert!(
        session.has_engine(),
        "the engine was started but never reached the slot Refresh reads"
    );
    session.shutdown();
}

#[test]
fn sleep_and_wake_reach_every_running_engine() {
    let session = session();
    assert_eq!(session.system_did_wake(), 0, "no engine, nobody to tell");
    session.adopt_mock_engine_for_test();
    assert_eq!(session.system_will_sleep(), 1);
    assert_eq!(session.system_did_wake(), 1);
    session.shutdown();
}

#[test]
fn connection_state_reaches_the_frontend() {
    // Connecting, offline and failing must cross, or the frontend cannot say whether to wait or
    // give up.
    let session = session();
    session.emit_for_test(postio_core::Event::ConnectionChanged {
        account: 1.into(),
        state: postio_core::ConnectionState::Connecting,
    });

    match session.next_event_blocking().expect("an event arrives") {
        UiEvent::ConnectionChanged { account, state } => {
            assert_eq!(account, 1);
            assert_eq!(state, postio_ffi::ConnectionStateFfi::Connecting);
        }
        other => panic!("expected ConnectionChanged, got {other:?}"),
    }
    session.shutdown();
}

#[test]
fn sync_progress_reaches_the_frontend() {
    let session = session();
    session.emit_for_test(postio_core::Event::SyncProgress {
        account: 1.into(),
        done: 40,
        total: 100,
    });

    match session.next_event_blocking().expect("an event arrives") {
        UiEvent::SyncProgress {
            account,
            done,
            total,
        } => {
            assert_eq!((account, done, total), (1, 40, 100));
        }
        other => panic!("expected SyncProgress, got {other:?}"),
    }
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_start_still_does_not_double_the_engines() {
    // The same account must never get two engines, or every server connection doubles.
    let session = session();
    session.adopt_mock_engine_for_test();

    let first = session.start_syncing().await.expect("first");
    let second = session.start_syncing().await.expect("second");

    assert_eq!(
        first, second,
        "a second start changed the count, so an account was started twice"
    );
    session.shutdown();
}
