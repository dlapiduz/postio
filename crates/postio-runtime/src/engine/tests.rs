use super::*;

mod pass_outcome_tests {
    use super::*;

    fn outcome(result: Result<SyncSummary, PassFailure>) -> PassOutcome {
        PassOutcome {
            mailbox: MailboxId::new(1),
            result,
            arrived: Vec::new(),
        }
    }

    #[test]
    fn a_pass_the_store_turned_away_as_busy_is_transient() {
        let busy = outcome(Err(PassFailure::Failed(SyncError::Storage(
            postio_storage::test_support::busy(),
        ))));
        assert!(busy.was_transient());
        assert!(!busy.was_cancelled());
    }

    #[test]
    fn a_cancelled_a_failed_and_a_finished_pass_are_not() {
        let cancelled = outcome(Err(PassFailure::Failed(SyncError::Backend(
            BackendError::Cancelled,
        ))));
        assert!(!cancelled.was_transient());
        assert!(!outcome(Err(PassFailure::NoSuchMailbox)).was_transient());
        assert!(!outcome(Ok(SyncSummary::default())).was_transient());
    }
}

#[test]
fn the_stall_warning_names_what_the_engine_was_doing() {
    use postio_test_support::logs::Captured;

    let busy = Busy::new();
    busy.set("the body backfill (message 7)");
    let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
    let thread = EngineThread {
        handle: Mutex::new(Some(
            std::thread::Builder::new()
                .spawn(move || {
                    let _ = release_rx.recv();
                })
                .expect("a gated thread"),
        )),
        busy,
    };

    let captured = Captured::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(captured.clone())
        .with_max_level(tracing::Level::WARN)
        .with_ansi(false)
        .finish();
    tracing::subscriber::with_default(subscriber, || thread.join_until(Instant::now()));
    drop(release_tx);

    let log = String::from_utf8_lossy(&captured.0.lock().expect("not poisoned")).into_owned();
    assert!(
        log.contains("did not stop within"),
        "the expired deadline logged no warning at all:\n{log}"
    );
    assert!(
        log.contains("the body backfill (message 7)"),
        "the warning does not say what was still running:\n{log}"
    );
}

/// `sync_lanes` is bounded by the database store, which binds before `MAX_SYNC_LANES` (#729);
/// fails if the constants move without the docs.
#[tokio::test]
async fn the_store_is_what_bounds_the_lanes_not_the_imap_ceiling() {
    let _database = postio_storage::test_support::memory().await;
    assert_eq!(
        sync_lanes(postio_storage::MAX_CONCURRENT_PASSES),
        postio_storage::MAX_CONCURRENT_PASSES - RESERVED_FOR_ELSEWHERE,
        "the reserve against the database store decides, not MAX_SYNC_LANES"
    );
    // Asserted on what the store yields: clippy rejects an assertion whose operands are all
    // constant.
    assert!(
        sync_lanes(postio_storage::MAX_CONCURRENT_PASSES) < MAX_SYNC_LANES,
        "MAX_SYNC_LANES is a ceiling held in reserve: it does not bind on \
         the shipped store, and #733 measured what reaching it would buy"
    );
}

/// `MAX_SYNC_LANES` is unreached today, not dead: a larger ceiling reaches it.
#[test]
fn a_larger_ceiling_runs_into_max_sync_lanes() {
    assert_eq!(
        sync_lanes(MAX_SYNC_LANES * 4),
        MAX_SYNC_LANES,
        "with passes to spare the IMAP ceiling is what caps a wave"
    );
}

#[test]
fn a_refused_credential_fails_as_auth_and_anything_else_as_config() {
    // ADR 0005 Q10: both blocker cases surface typed rather than as prose to parse.
    let auth = super::connection_of(&postio_sync::SyncStatus::Error {
        reason: "the server refused the password".into(),
        needs_credentials: true,
        no_password: false,
    });
    let config = super::connection_of(&postio_sync::SyncStatus::Error {
        reason: "certificate does not verify".into(),
        needs_credentials: false,
        no_password: false,
    });

    assert_eq!(
        auth,
        postio_core::ConnectionState::Failing {
            reason: postio_core::FailureReason::Auth
        }
    );
    assert_eq!(
        config,
        postio_core::ConnectionState::Failing {
            reason: postio_core::FailureReason::Config
        }
    );
}

#[test]
fn transient_trouble_is_connecting_not_failing() {
    assert_eq!(
        super::connection_of(&postio_sync::SyncStatus::Connecting),
        postio_core::ConnectionState::Connecting
    );
}

use postio_core::bridge::event_channel;

fn empty_state() -> State {
    State {
        busy: Busy::new(),
        backfill: Backfill::new(BackfillPolicy::default()),
        backfill_announced: None,
        footprint: None,
        supervisor: Supervisor::new(ReconnectPolicy::default()),
        status: Rc::new(RefCell::new(StatusTracker::new())),
        online: false,
        to_sync: std::collections::VecDeque::new(),
        inbox_ids: Vec::new(),
        inbox_page_pending: false,
        failing: Default::default(),
        watcher: None,
        wake: postio_sync::wake::WakeSettle::new(Duration::from_secs(2)),
        backfill_walk: Walk::Open,
        filing: FilingSlot::default(),
    }
}

/// Keeps the receiving end of the event channel so a test can see what was announced.
async fn parts_over(
    database: Store,
) -> (
    EngineParts,
    postio_core::bridge::EventStream,
    tempfile::TempDir,
) {
    let connection = database.connect().await.expect("checkout");
    let account = postio_storage::test_support::account(&connection).await;
    drop(connection);
    let directory = tempfile::tempdir().expect("a blob directory");
    let blobs = BlobStore::open(
        directory.path().to_path_buf(),
        &postio_storage::test_support::blob_keys(),
    )
    .expect("a blob store");
    let (sink, events) = postio_core::bridge::event_channel();
    let parts = EngineParts {
        account: account.id,
        database,
        blobs,
        backend: Arc::new(postio_account::backend::MockBackend::new()),
        smtp: Arc::new(postio_smtp::transport::RustlsConnector::new().expect("a connector")),
        tokens: Arc::new(postio_account::auth::StoredPasswordSource::new(Arc::new(
            postio_account::secret::MemorySecretStore::default(),
        ))),
        events: sink,
        retry: RetryPolicy::default(),
        backfill: BackfillPolicy::default(),
        reconnect: ReconnectPolicy::default(),
        watch: WatchPolicy::default(),
        network: NetworkSource::Ignored,
        mailbox_roles: Default::default(),
        clock: Arc::new(SystemClock),
    };
    (parts, events, directory)
}

#[tokio::test]
async fn queueing_clears_the_mark_of_a_failed_folder_that_is_gone() {
    let database = postio_storage::test_support::memory().await;
    let (parts, events, _directory) = parts_over(database.clone()).await;
    let connection = database.connect().await.expect("checkout");
    let inbox =
        postio_storage::test_support::mailbox(&connection, &account_of(&parts).await, "INBOX")
            .await;
    drop(connection);
    let gone = MailboxId::new(inbox.id.get() + 100);
    let mut state = empty_state();
    state.failing.extend([inbox.id, gone]);

    queue_every_mailbox(&parts, &database, &mut state).await;

    let mut cleared = Vec::new();
    while let Some(event) = events.try_next() {
        if let Event::MailboxSyncChanged {
            mailbox,
            failure: None,
            ..
        } = event
        {
            cleared.push(mailbox);
        }
    }
    assert_eq!(cleared, vec![gone]);
    assert_eq!(
        state.failing.into_iter().collect::<Vec<_>>(),
        vec![inbox.id]
    );
}

/// INBOX first, then the folders a person reads next, then the rest, whatever order they were
/// created in.
#[tokio::test]
async fn queueing_every_mailbox_puts_inbox_first_and_orders_the_rest_by_role() {
    let database = postio_storage::test_support::memory().await;
    let (parts, _events, _directory) = parts_over(database.clone()).await;
    let connection = database.connect().await.expect("checkout");

    let archive =
        postio_storage::test_support::mailbox(&connection, &account_of(&parts).await, "Archive")
            .await;
    let regular =
        postio_storage::test_support::mailbox(&connection, &account_of(&parts).await, "Projects")
            .await;
    let trash =
        postio_storage::test_support::mailbox(&connection, &account_of(&parts).await, "Trash")
            .await;
    let sent =
        postio_storage::test_support::mailbox(&connection, &account_of(&parts).await, "Sent").await;
    let inbox =
        postio_storage::test_support::mailbox(&connection, &account_of(&parts).await, "INBOX")
            .await;
    let junk =
        postio_storage::test_support::mailbox(&connection, &account_of(&parts).await, "Junk").await;
    let drafts =
        postio_storage::test_support::mailbox(&connection, &account_of(&parts).await, "Drafts")
            .await;
    let flagged =
        postio_storage::test_support::mailbox(&connection, &account_of(&parts).await, "Flagged")
            .await;
    drop(connection);

    let mut state = empty_state();
    queue_every_mailbox(&parts, &database, &mut state).await;

    let queued: Vec<MailboxId> = state.to_sync.into_iter().collect();
    assert_eq!(
        queued,
        vec![
            inbox.id, flagged.id, drafts.id, sent.id, archive.id, junk.id, trash.id, regular.id,
        ],
        "INBOX must sync first and a large Archive must never outrank it"
    );
}

async fn account_of(parts: &EngineParts) -> postio_model::Account {
    let connection = parts.database.connect().await.expect("checkout");
    postio_storage::repository::AccountRepository::new(&connection)
        .get(parts.account)
        .await
        .expect("read the test account")
        .expect("the test account exists")
}

/// Time is a parameter so the throttle is tested without sleeping.
#[test]
fn the_first_batch_is_announced_at_once_and_the_rest_are_throttled() {
    let (sink, events) = event_channel();
    let mut repaint = Repaint::new(sink, AccountId::new(1), MailboxId::new(4));
    let start = Instant::now();

    repaint.batch_committed(start);
    assert_eq!(events.len(), 1, "the first batch has to show immediately");

    // Three hundred batches of an initial sync must not be three hundred reloads.
    for step in 1..=50 {
        let inside = REPAINT_INTERVAL / 100 * (step % 100);
        repaint.batch_committed(start + inside);
    }
    assert_eq!(events.len(), 1, "batches inside the window must coalesce");

    repaint.batch_committed(start + REPAINT_INTERVAL);
    assert_eq!(events.len(), 2);
    repaint.batch_committed(start + REPAINT_INTERVAL * 2);
    assert_eq!(events.len(), 3);
}

#[test]
fn a_pass_that_commits_nothing_says_nothing() {
    let (sink, events) = event_channel();
    let _repaint = Repaint::new(sink, AccountId::new(1), MailboxId::new(4));

    assert_eq!(events.len(), 0);
}

fn body_request(n: u32) -> backfill::BodyRequest {
    backfill::BodyRequest {
        message: MessageId::new(n as i64),
        mailbox: MailboxId::new(1),
        path: "INBOX".to_string(),
        uid: postio_model::Uid::new(n),
        remote_id: postio_model::RemoteId::new(format!("1:{n}")),
        size: 100,
        text_size: 100,
        rank: 0,
        received_at: jiff::Timestamp::now(),
        want: postio_sync::Want::Text,
    }
}

async fn settle_claimed(
    parts: &EngineParts,
    state: &mut State,
    n: u32,
    result: Result<Outcome, SyncError>,
) {
    state.backfill.request_now(body_request(n));
    let claim = state.backfill.next_interactive_body().expect("the claim");
    settle_body(
        parts,
        state,
        claim.request.message,
        claim.request.mailbox,
        claim.request.want.sections(),
        result,
    )
    .await;
}

#[tokio::test]
async fn a_body_fetch_that_asks_for_a_full_resync_queues_the_resync_of_its_folder() {
    let database = postio_storage::test_support::memory().await;
    let (parts, _events, _directory) = parts_over(database).await;
    let mut state = empty_state();

    let renumbered = BackendError::ResyncIntegrityLost {
        mailbox: "INBOX".to_owned(),
        skipped: 1,
    };
    settle_claimed(&parts, &mut state, 1, Err(SyncError::Backend(renumbered))).await;

    assert_eq!(state.to_sync, [MailboxId::new(1)]);
}

#[tokio::test]
async fn a_dropped_link_under_a_body_fetch_queues_no_resync_and_says_so_to_the_pane() {
    let database = postio_storage::test_support::memory().await;
    let (parts, events, _directory) = parts_over(database).await;
    let mut state = empty_state();

    settle_claimed(
        &parts,
        &mut state,
        1,
        Err(SyncError::Backend(BackendError::Cancelled)),
    )
    .await;

    assert!(state.to_sync.is_empty());
    let mut told = Vec::new();
    while let Some(event) = events.try_next() {
        told.push(event);
    }
    assert!(
        told.iter().any(|event| matches!(
            event,
            Event::BodyFailed { message, .. } if *message == MessageId::new(1)
        )),
        "the pane reads again"
    );
    // Not set aside: after the backoff the same message is offered again.
    assert!(
        state
            .backfill
            .enqueue_at(body_request(1), Instant::now() + Duration::from_secs(3600)),
        "a dropped link is not the message's fault"
    );
}

#[tokio::test]
async fn a_refused_part_is_said_by_its_section_so_a_text_wait_does_not_hear_it() {
    let database = postio_storage::test_support::memory().await;
    let (parts, events, _directory) = parts_over(database).await;
    let mut state = empty_state();
    let mut request = body_request(1);
    request.want = postio_sync::Want::Payloads(vec!["2".to_owned()]);
    state.backfill.request_now(request);
    let claim = state.backfill.next_interactive_body().expect("the claim");
    settle_body(
        &parts,
        &mut state,
        claim.request.message,
        claim.request.mailbox,
        claim.request.want.sections(),
        Ok(Outcome::Failed {
            reason: "NO [UNAVAILABLE]".to_owned(),
        }),
    )
    .await;

    let mut failed = Vec::new();
    while let Some(event) = events.try_next() {
        if let Event::BodyFailed { sections, .. } = event {
            failed.push(sections);
        }
    }
    assert_eq!(failed, [Sections::Parts(vec!["2".to_owned()])]);
}

#[test]
fn a_queued_ask_on_a_link_that_is_down_says_it_cannot_be_reached() {
    let now = jiff::Timestamp::now();
    let up = Link::Online { since: now };
    let starting = Link::Waiting {
        attempts: 0,
        retry_at: now,
        throttled_since: None,
    };
    let failing = Link::Waiting {
        attempts: 2,
        retry_at: now,
        throttled_since: None,
    };
    assert_eq!(
        unreachable_unless_up(PayloadAsk::Queued, &up),
        PayloadAsk::Queued
    );
    assert_eq!(
        unreachable_unless_up(PayloadAsk::Queued, &starting),
        PayloadAsk::Queued,
        "a link about to make its first attempt is not down"
    );
    for down in [failing, Link::Offline] {
        assert_eq!(
            unreachable_unless_up(PayloadAsk::Queued, &down),
            PayloadAsk::Unreachable,
            "{down:?}"
        );
    }
    assert_eq!(
        unreachable_unless_up(PayloadAsk::Local, &Link::Offline),
        PayloadAsk::Local,
        "bytes already here are here, offline or not"
    );
}

#[tokio::test]
async fn a_second_announcement_inside_the_floor_is_throttled() {
    let database = postio_storage::test_support::memory().await;
    let (parts, events, _directory) = parts_over(database).await;
    let mut state = empty_state();
    let t0 = Instant::now();

    state.backfill.request_now(body_request(1));
    announce_backfill(&parts, &mut state, t0).await;
    assert_eq!(events.len(), 1, "the first claim must announce at once");

    state.backfill.request_now(body_request(2));
    announce_backfill(&parts, &mut state, t0 + Duration::from_millis(10)).await;
    assert_eq!(
        events.len(),
        1,
        "10ms is well inside the 250ms floor -- a second background-\
         shaped announce this soon must still be throttled"
    );
}

#[tokio::test]
async fn announce_backfill_now_is_never_throttled() {
    let database = postio_storage::test_support::memory().await;
    let (parts, events, _directory) = parts_over(database).await;
    let mut state = empty_state();
    let t0 = Instant::now();

    state.backfill.request_now(body_request(1));
    announce_backfill(&parts, &mut state, t0).await;
    assert_eq!(events.len(), 1);

    state.backfill.request_now(body_request(2));
    announce_backfill_now(&parts, &mut state, t0 + Duration::from_millis(10)).await;

    assert_eq!(
        events.len(),
        2,
        "an interactive open must be announced immediately, throttle \
         window or not"
    );
    match events.try_next() {
        Some(Event::BackfillProgress { done, total, .. }) => {
            assert_eq!((done, total), (0, 1), "the first announce")
        }
        other => panic!("expected the first BackfillProgress, got {other:?}"),
    }
    match events.try_next() {
        Some(Event::BackfillProgress { done, total, .. }) => {
            assert_eq!(
                (done, total),
                (0, 2),
                "the second announce must reflect both claims"
            )
        }
        other => panic!("expected the second BackfillProgress, got {other:?}"),
    }
}

#[tokio::test]
async fn backfill_progress_carries_what_the_mail_weighs() {
    let database = postio_storage::test_support::memory().await;
    let (parts, events, _directory) = parts_over(database.clone()).await;
    let connection = database.connect().await.expect("checkout");
    let inbox =
        postio_storage::test_support::mailbox(&connection, &account_of(&parts).await, "INBOX")
            .await;

    let repository = MessageRepository::new(&connection);
    let mut message = postio_model::Message::new(
        account_of(&parts).await.id,
        inbox.id,
        jiff::Timestamp::now(),
    );
    message.size = 5_000;
    message.server.uid = Some(postio_model::Uid::new(1));
    message.server.remote_id = Some(postio_model::RemoteId::new("1:1"));
    message.attachments = vec![postio_model::Attachment::new(
        postio_model::MessageId::UNASSIGNED,
        "application/pdf",
        4_000,
    )];
    repository.create(&mut message).await.expect("create");
    drop(connection);

    let mut state = empty_state();
    state.backfill.request_now(body_request(1));
    announce_backfill_now(&parts, &mut state, std::time::Instant::now()).await;

    match events.try_next() {
        Some(Event::BackfillProgress { footprint, .. }) => {
            let footprint = footprint.expect("the store could answer");
            assert_eq!(footprint.total_bytes, 5_000);
            assert_eq!(footprint.attachment_bytes, 4_000);
            assert_eq!(footprint.local_bytes, 0, "nothing fetched yet");
            assert!(
                !footprint.complete,
                "no folder has finished a header pass, so this is a floor \
                 and the surface must say \"over\""
            );
        }
        other => panic!("expected a BackfillProgress, got {other:?}"),
    }
}

async fn a_message_owing_its_body(
    database: &Store,
    parts: &EngineParts,
) -> postio_model::MessageId {
    let connection = database.connect().await.expect("checkout");
    let account = account_of(parts).await;
    let inbox = postio_storage::test_support::mailbox(&connection, &account, "INBOX").await;
    let mut message = postio_model::Message::new(account.id, inbox.id, jiff::Timestamp::now());
    message.size = 500;
    message.server.uid = Some(postio_model::Uid::new(1));
    message.server.remote_id = Some(postio_model::RemoteId::new("1:1"));
    MessageRepository::new(&connection)
        .create(&mut message)
        .await
        .expect("create");
    message.id
}

#[tokio::test]
async fn a_body_waiting_out_its_backoff_is_asked_for_again_when_the_wait_ends() {
    // The link never dropped and no mail came: nothing else would take the walk up again.
    let database = postio_storage::test_support::memory().await;
    let (parts, _events, _directory) = parts_over(database.clone()).await;
    let message = a_message_owing_its_body(&database, &parts).await;
    let mut state = empty_state();
    let t0 = std::time::Instant::now();

    assert_eq!(
        top_up_backfill_at(&parts, &database, &mut state, t0).await,
        1
    );
    let claim = state.backfill.next_body().expect("the body just queued");
    assert_eq!(claim.request.message, message);
    let interrupted = Outcome::Interrupted {
        reason: "the store was busy".to_owned(),
    };
    state.backfill.finished_at(message, interrupted, t0);

    assert_eq!(
        top_up_backfill_at(&parts, &database, &mut state, t0).await,
        0,
        "not while it backs off"
    );
    let later = t0 + Duration::from_secs(6);
    assert_eq!(
        top_up_backfill_at(&parts, &database, &mut state, later).await,
        1,
        "the body is still owed"
    );
}

#[tokio::test]
async fn a_walk_that_finds_nothing_owed_stops_asking() {
    let database = postio_storage::test_support::memory().await;
    let (parts, _events, _directory) = parts_over(database.clone()).await;
    let mut state = empty_state();
    let t0 = std::time::Instant::now();

    assert_eq!(
        top_up_backfill_at(&parts, &database, &mut state, t0).await,
        0
    );

    a_message_owing_its_body(&database, &parts).await;
    let later = t0 + Duration::from_secs(600);
    assert_eq!(
        top_up_backfill_at(&parts, &database, &mut state, later).await,
        0,
        "only a sync pass or the link coming up says there is more"
    );
}

/// A drain resets the clock whichever announce function reaches it, so a finished queue does
/// not stick at `2000 of 2000`.
#[tokio::test]
async fn a_drained_queue_resets_the_throttle_clock() {
    let database = postio_storage::test_support::memory().await;
    let (parts, events, _directory) = parts_over(database).await;
    let mut state = empty_state();
    let t0 = Instant::now();

    state.backfill.request_now(body_request(1));
    announce_backfill(&parts, &mut state, t0).await;
    let claim = state.backfill.next_body().expect("the claim just queued");
    state
        .backfill
        .finished(claim.request.message, Outcome::Gone);
    announce_backfill(&parts, &mut state, t0 + Duration::from_millis(10)).await;
    assert_eq!(
        events.len(),
        2,
        "a drain must always be reported, throttle or not"
    );
    assert_eq!(
        state.backfill_announced, None,
        "a drained queue must reset the clock, or the next backfill's \
         first report waits out a window that started during this one"
    );
}

#[tokio::test]
async fn only_a_pass_that_failed_its_folder_marks_it_and_only_a_completed_one_clears_it() {
    let database = postio_storage::test_support::memory().await;
    let (parts, events, _directory) = parts_over(database.clone()).await;
    let mut state = empty_state();
    state
        .supervisor
        .poll(parts.backend.as_ref(), jiff::Timestamp::now(), 0)
        .await;
    assert!(state.supervisor.link().is_online(), "the mock connects");
    let connection = database.connect().await.expect("checkout");
    let mailbox = MailboxId::new(7);
    let end = |result| PassOutcome {
        mailbox,
        result,
        arrived: Vec::new(),
    };
    let marks = |events: &postio_core::bridge::EventStream| {
        let mut marks = Vec::new();
        while let Some(event) = events.try_next() {
            if let Event::MailboxSyncChanged {
                mailbox: marked,
                failure,
                ..
            } = event
            {
                assert_eq!(marked, mailbox);
                marks.push(failure);
            }
        }
        marks
    };
    let refused = || {
        Err(PassFailure::Failed(SyncError::Backend(
            BackendError::Rejected {
                command: "SELECT".to_owned(),
                reason: "Mailbox is locked".to_owned(),
            },
        )))
    };

    let _ = settle_pass(
        &parts,
        &mut state,
        &connection,
        end(Ok(SyncSummary::default())),
    )
    .await;
    assert_eq!(marks(&events), Vec::<Option<String>>::new());

    for result in [
        Err(PassFailure::Failed(SyncError::Backend(
            BackendError::Cancelled,
        ))),
        Err(PassFailure::Failed(SyncError::Storage(
            postio_storage::test_support::busy(),
        ))),
        Err(PassFailure::NoSuchMailbox),
    ] {
        let _ = settle_pass(&parts, &mut state, &connection, end(result)).await;
    }
    assert_eq!(marks(&events), Vec::<Option<String>>::new());

    let _ = settle_pass(&parts, &mut state, &connection, end(refused())).await;
    let _ = settle_pass(&parts, &mut state, &connection, end(refused())).await;
    let marked = marks(&events);
    assert_eq!(marked.len(), 2, "{marked:?}");
    assert!(
        marked.iter().all(|mark| mark
            .as_deref()
            .is_some_and(|why| why.contains("Mailbox is locked"))),
        "{marked:?}"
    );
    assert!(
        state.supervisor.link().is_online(),
        "a refused SELECT keeps the link"
    );
    let _ = settle_pass(
        &parts,
        &mut state,
        &connection,
        end(Err(PassFailure::Failed(SyncError::Backend(
            BackendError::Cancelled,
        )))),
    )
    .await;
    assert_eq!(marks(&events), Vec::<Option<String>>::new());
    let _ = settle_pass(
        &parts,
        &mut state,
        &connection,
        end(Ok(SyncSummary::default())),
    )
    .await;
    let _ = settle_pass(
        &parts,
        &mut state,
        &connection,
        end(Ok(SyncSummary::default())),
    )
    .await;
    assert_eq!(marks(&events), vec![None]);
}
