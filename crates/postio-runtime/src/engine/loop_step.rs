//! Engine run loop, job serving, queue draining, and link announcements.

use super::*;

/// One worker, but multi-threaded: a `current_thread` runtime refuses `block_in_place`, which a
/// synchronous store read needs (`postio_session::blocking`).
pub(super) fn run(
    parts: EngineParts,
    store: Store,
    inbox: async_channel::Receiver<Job>,
    busy: Busy,
    filing: FilingSlot,
) {
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        // Same as `ENGINE_STACK`: a spawned task lands on this worker, which also gets the 2 MiB
        // default.
        .thread_stack_size(ENGINE_STACK)
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            tracing::error!(%error, "the sync engine has no runtime: {error}");
            parts.events.emit(Event::Error {
                message: format!("the sync engine has no runtime: {error}"),
                account: None,
            });
            return;
        }
    };

    let span = tracing::info_span!("engine", account = parts.account.get());
    runtime.block_on(tracing::Instrument::instrument(
        async move {
            let mut state = State {
                busy,
                backfill: Backfill::new(parts.backfill),
                backfill_announced: None,
                footprint: None,
                supervisor: Supervisor::new(parts.reconnect),
                status: Rc::new(RefCell::new(StatusTracker::new())),
                online: false,
                to_sync: std::collections::VecDeque::new(),
                inbox_ids: Vec::new(),
                inbox_page_pending: false,
                failing: Default::default(),
                watcher: None,
                wake: postio_sync::wake::WakeSettle::new(parts.watch.wake_settle),
                backfill_walk: Walk::Open,
                filing,
            };
            let mut ticker = tokio::time::interval(POLL_INTERVAL);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

            // A channel, not a job, so a slow or absent bus cannot hold up anything the user asked
            // for.
            let (network, mut network_changed) = tokio::sync::watch::channel(NetworkState::Unknown);
            let (power, mut power_changed) =
                tokio::sync::watch::channel(crate::sleep::Power::Awake);
            if parts.network == NetworkSource::SystemBus {
                tokio::spawn(crate::network::follow(network));
                tokio::spawn(crate::sleep::follow(power));
            }

            // Connect now rather than race `ticker`'s first tick: with a job already queued,
            // `select!`
            // picks among ready branches arbitrarily, and the race cost a full `POLL_INTERVAL`
            // (#109).
            let moved = state
                .supervisor
                .poll(parts.backend.as_ref(), jiff::Timestamp::now(), entropy())
                .await;
            announce_link(&parts, &mut state, moved);
            handle_link_transition(&parts, &store, &mut state).await;

            loop {
                // Computed before `select!` so the branch holds a number, not a borrow of `state`.
                let link_due = match state.supervisor.link() {
                    postio_sync::Link::Waiting { retry_at, .. } => Some(
                        std::time::Duration::try_from(*retry_at - jiff::Timestamp::now())
                            .unwrap_or(Duration::ZERO),
                    ),
                    _ => None,
                };
                let wake_due = until_woken(&state);
                tokio::select! {
                    job = inbox.recv() => match job {
                        Ok(job) => {
                            state.busy.set(format!("serving {job:?}"));
                            serve(job, &parts, &store, &mut state).await;
                        }
                        Err(_) => break,
                    },
                    // The link's own retry time, not the next tick: a body asked for during a short
                    // backoff was told the link was down (#1985).
                    () = async {
                        match link_due {
                            Some(wait) => tokio::time::sleep(wait).await,
                            None => std::future::pending().await,
                        }
                    } => {
                        let moved = state
                            .supervisor
                            .poll(parts.backend.as_ref(), jiff::Timestamp::now(), entropy())
                            .await;
                        announce_link(&parts, &mut state, moved);
                    }
                    _ = ticker.tick() => {
                        let moved = state
                            .supervisor
                            .poll(parts.backend.as_ref(), jiff::Timestamp::now(), entropy())
                            .await;
                        announce_link(&parts, &mut state, moved);
                        wake_due_snoozes(&parts, &store).await;
                    }
                    // Queued work wakes the drain without waiting for `ticker` (4.0 s measured for
                    // a flag on an idle app).
                    () = wait_for_queued_work(&parts, &store) => {}
                    // Only moves the link between waiting and offline; the attempt count is the
                    // supervisor's, since NetworkManager knows interfaces, not servers.
                    Ok(()) = network_changed.changed() => {
                        let reported = *network_changed.borrow_and_update();
                        let moved = state.supervisor.set_network(reported, jiff::Timestamp::now());
                        state.wake.network_changed(jiff::Timestamp::now());
                        announce_link(&parts, &mut state, moved);
                    }
                    Ok(()) = power_changed.changed() => {
                        let power = *power_changed.borrow_and_update();
                        power_moved(&mut state, power);
                    }
                    () = async {
                        match wake_due {
                            Some(wait) => tokio::time::sleep(wait).await,
                            None => std::future::pending().await,
                        }
                    } => {
                        if state.wake.take(jiff::Timestamp::now()) {
                            check_after_waking(&parts, &store, &mut state).await;
                        }
                    }
                }

                // Act on the transition first so a queue waiting for a connection goes out the
                // moment there is one.
                handle_link_transition(&parts, &store, &mut state).await;

                let slice_ends = Instant::now() + BACKFILL_SLICE;

                // A few mailboxes at a time with the inbox checked between waves; a job cancels a
                // wave in progress (see `sync_wave`).
                while nothing_asked(&inbox)
                    && state.supervisor.link().is_online()
                    && !state.to_sync.is_empty()
                    && !has_queued_work(&parts, &store).await
                {
                    state.busy.set("a sync wave");
                    if let Some(job) = sync_wave(&parts, &store, &mut state, &inbox).await {
                        // The wave took this off the inbox and could not answer it beside its
                        // lanes; serve it first.
                        state.busy.set(format!("serving {job:?}"));
                        serve(job, &parts, &store, &mut state).await;
                    }

                    // Bodies between waves: a sync seeds the backfill for the folder it changed,
                    // and without this
                    // pump the inbox's bodies waited until every folder was enumerated.
                    // Every guard of the loop below applies: a job, queued operation or going
                    // offline outranks a body nobody asked for.
                    let mut fetched = 0;
                    while fetched < BODIES_BETWEEN_WAVES
                        && Instant::now() < slice_ends
                        && nothing_asked(&inbox)
                        && state.supervisor.link().is_online()
                        && !has_queued_work(&parts, &store).await
                    {
                        // Refill before pumping: pumping alone drains the last seed and stops;
                        // `top_up_backfill` finds the next batch.
                        if state.backfill.is_idle()
                            && top_up_backfill(&parts, &store, &mut state).await == 0
                        {
                            break;
                        }
                        if !pump_body(&parts, &store, &mut state, &inbox, slice_ends, 1).await {
                            break;
                        }
                        fetched += 1;
                    }
                }

                // A wave that yielded to queued work must be followed by the drain it yielded for,
                // or the operation waits up to `POLL_INTERVAL` (#944).
                if state.supervisor.link().is_online() && has_queued_work(&parts, &store).await {
                    state.busy.set("draining after a wave");
                    let outcome = drain(&parts, &store, &mut state).await;
                    announce_drain(&parts, &outcome).await;
                }

                // Then bodies, only while nothing else is asking: a body nobody asked for is a
                // guess and must not outrank a queued operation.
                while Instant::now() < slice_ends
                    && nothing_asked(&inbox)
                    && state.supervisor.link().is_online()
                    && !state.backfill.is_idle()
                    && !has_queued_work(&parts, &store).await
                    && pump_body(&parts, &store, &mut state, &inbox, slice_ends, usize::MAX).await
                {
                }

                // Then queue the next batch (#318), only once the queue has drained: `is_idle` is
                // false while the
                // lane is merely paused, and topping up then would pull in an archive that policy
                // said not to fetch.
                while Instant::now() < slice_ends
                    && nothing_asked(&inbox)
                    && state.supervisor.link().is_online()
                    && state.backfill.is_idle()
                    && !state.backfill_walk.rests(std::time::Instant::now())
                    && !has_queued_work(&parts, &store).await
                    && top_up_backfill(&parts, &store, &mut state).await > 0
                {
                    while Instant::now() < slice_ends
                        && nothing_asked(&inbox)
                        && state.supervisor.link().is_online()
                        && !state.backfill.is_idle()
                        && !has_queued_work(&parts, &store).await
                        && pump_body(&parts, &store, &mut state, &inbox, slice_ends, usize::MAX)
                            .await
                    {}
                }

                // Then wait for mail, last because it idles. `keep_watch` is never dropped
                // mid-step: a dropped
                // step leaves its mailbox unwatched and the store a session still inside `IDLE`
                // (#755).
                if inbox.is_empty() && state.to_sync.is_empty() {
                    // A full slice means a download is in progress; a held `IDLE` would starve it,
                    // so the watch takes the cheap step.
                    let downloading = Instant::now() >= slice_ends;
                    if !downloading {
                        state.busy.set("idle");
                    }
                    keep_watch(&parts, &store, &mut state, &inbox, downloading).await;
                    // Defence in depth: a step that vanished unreported must not leave its mailbox
                    // treated as covered.
                    if let Some(watcher) = state.watcher.as_mut() {
                        watcher.interrupted(jiff::Timestamp::now());
                    }
                }
            }
        },
        span,
    ));
}

/// Silent about failure: a connection this cannot check out is reported elsewhere, and a skipped
/// drain costs one tick.
pub(super) async fn has_queued_work(parts: &EngineParts, store: &Store) -> bool {
    let Ok(connection) = store.connect_background().await else {
        return false;
    };
    OperationQueueRepository::new(&connection)
        .pending(parts.account, jiff::Timestamp::now())
        .await
        .is_ok_and(|due| !due.is_empty())
}

/// Visibility is self-healing (list queries read `snoozed_until` fresh); this only makes a due row
/// appear
/// within one `POLL_INTERVAL` (#493). Silent about failure, like `has_queued_work`.
pub(super) async fn wake_due_snoozes(parts: &EngineParts, store: &Store) {
    let Ok(connection) = store.connect_background().await else {
        return;
    };
    let Ok(woken) = MessageRepository::new(&connection)
        .wake_due(parts.account, jiff::Timestamp::now())
        .await
    else {
        return;
    };
    for mailbox in woken {
        parts.events.emit(Event::MessageListChanged {
            account: parts.account,
            mailbox,
        });
    }
}

pub(super) fn came_up(state: &mut State) -> bool {
    let online = state.supervisor.link().is_online();
    let transition = online && !state.online;
    state.online = online;
    transition
}

/// Shared with the one connection attempt before the loop, so a link up before the first iteration
/// is handled like one mid-loop.
pub(super) async fn handle_link_transition(parts: &EngineParts, store: &Store, state: &mut State) {
    if came_up(state) {
        // A link just up is when bodies set aside while it was down are worth offering again.
        state.backfill_walk = Walk::Open;
        state.backfill.reconnected();
        let outcome = drain(parts, store, state).await;
        announce_drain(parts, &outcome).await;
        // Folders first: everything below reads the local table, which is empty on a new account.
        discover(parts, store).await;
        queue_every_mailbox(parts, store, state).await;
        start_watching(parts, store, state).await;
    } else if state.supervisor.link().is_online() && has_queued_work(parts, store).await {
        // Writers cannot tell this thread they wrote a row, so it asks (one indexed read);
        // otherwise a
        // mutation made while connected would wait for the next reconnection.
        let outcome = drain(parts, store, state).await;
        announce_drain(parts, &outcome).await;
    }
}

/// Observes only: `recv` would take the job and lose it when the other `select!` branch cancels it.
pub(super) async fn wait_for_job(inbox: &async_channel::Receiver<Job>) {
    loop {
        let sent = JOB_SENT.notified();
        tokio::pin!(sent);
        sent.as_mut().enable();
        if !nothing_asked(inbox) {
            return;
        }
        // Woken by a send; the tick is for the inbox closing, which no send announces.
        tokio::select! {
            () = sent => {}
            () = tokio::time::sleep(CLOSE_CHECK) => {
                IDLE_WAKEUPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
        }
    }
}

/// Process-wide because every wait rechecks its own inbox; a wake meant for another engine costs
/// one `is_empty`.
pub(super) static JOB_SENT: tokio::sync::Notify = tokio::sync::Notify::const_new();

pub(super) const CLOSE_CHECK: Duration = Duration::from_secs(1);

/// A closed channel is also empty, so `is_empty` alone reads shutdown as leisure (#759).
pub(super) fn nothing_asked(inbox: &async_channel::Receiver<Job>) -> bool {
    inbox.is_empty() && !inbox.is_closed()
}

pub(super) async fn wait_for_close(inbox: &async_channel::Receiver<Job>) {
    while !inbox.is_closed() {
        tokio::time::sleep(CLOSE_POLL).await;
    }
}

/// Tighter than `CLOSE_CHECK`: at a second this was half the shutdown budget (#1941).
pub(super) const CLOSE_POLL: Duration = Duration::from_millis(50);

/// Polled because the queue is a table written by other threads and gives no signal; two indexed
/// reads
/// a second get a connected action to the server promptly.
pub(super) async fn wait_for_queued_work(parts: &EngineParts, store: &Store) {
    loop {
        // Enabled before the check, so a write between the check and the wait still wakes it.
        let written = store.write_gate().interactive_writes().notified();
        tokio::pin!(written);
        written.as_mut().enable();
        if has_queued_work(parts, store).await {
            return;
        }
        // Woken by interactive writes; the tick covers what no write announces, an operation whose
        // retry comes due.
        tokio::select! {
            () = written => {}
            () = tokio::time::sleep(POLL_INTERVAL) => {
                IDLE_WAKEUPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
        }
    }
}

/// Lets `keep_watch` end a held `IDLE` early without being dropped mid-command; only observes.
pub(super) async fn interruption(
    parts: &EngineParts,
    store: &Store,
    inbox: &async_channel::Receiver<Job>,
) {
    tokio::select! {
        _ = wait_for_job(inbox) => {}
        // A local write is not a job, and an `IDLE` is held for minutes.
        _ = wait_for_queued_work(parts, store) => {}
    }
}

pub(super) enum Asked {
    Nothing,
    FetchNow,
    DrainNow,
    Stop(Option<Job>),
}

/// A wave used to cancel every lane for any job or due queue, restarting first-sync passes once per
/// message
/// the person opened (#1593). Now a body request is enqueued, a query answered, and a due operation
/// drained
/// beside the lanes; only an unanswerable job stops the wave, and it is handed back because a
/// channel has no front.
pub(super) async fn attend(
    parts: &EngineParts,
    store: &Store,
    state: &mut State,
    inbox: &async_channel::Receiver<Job>,
    draining: bool,
) -> Asked {
    match inbox.try_recv() {
        Ok(job) if job.is_answered_beside_a_wave() => {
            let wants_a_body = job.asks_for_a_body();
            serve(job, parts, store, state).await;
            if wants_a_body {
                Asked::FetchNow
            } else {
                Asked::Nothing
            }
        }
        Ok(job) => Asked::Stop(Some(job)),
        Err(async_channel::TryRecvError::Closed) => Asked::Stop(None),
        Err(async_channel::TryRecvError::Empty) => {
            if !draining && has_queued_work(parts, store).await {
                Asked::DrainNow
            } else {
                Asked::Nothing
            }
        }
    }
}

/// Interruption is cooperative: the step's cancel token is fired and the command awaited, never
/// dropped;
/// a dropped command leaves the store a session still inside `IDLE` (#755).
pub(super) fn power_moved(state: &mut State, power: crate::sleep::Power) {
    match power {
        crate::sleep::Power::Asleep => {
            if let Some(watcher) = state.watcher.as_mut() {
                watcher.suspend();
            }
        }
        crate::sleep::Power::Awake => state.wake.woke(jiff::Timestamp::now()),
    }
}

pub(super) fn until_woken(state: &State) -> Option<Duration> {
    state
        .wake
        .due()
        .map(|due| Duration::try_from(due - jiff::Timestamp::now()).unwrap_or(Duration::ZERO))
}

pub(super) async fn check_after_waking(parts: &EngineParts, store: &Store, state: &mut State) {
    if let Some(watcher) = state.watcher.as_mut() {
        watcher.resume(jiff::Timestamp::now());
    }
    if parts.watch.manual {
        return;
    }
    let moved = state
        .supervisor
        .poll(parts.backend.as_ref(), jiff::Timestamp::now(), entropy())
        .await;
    announce_link(parts, state, moved);
    if state.supervisor.link().is_online() && has_queued_work(parts, store).await {
        let outcome = drain(parts, store, state).await;
        announce_drain(parts, &outcome).await;
    }
}

pub(super) async fn serve(job: Job, parts: &EngineParts, store: &Store, state: &mut State) {
    match job {
        Job::Drain { reply } => {
            let outcome = drain(parts, store, state).await;
            announce_drain(parts, &outcome).await;
            let _ = reply.send(outcome);
        }
        Job::SeedBackfill {
            mailbox,
            limit,
            reply,
        } => {
            let outcome = match store.connect_background().await {
                Ok(connection) => backfill::seed(&connection, &mut state.backfill, mailbox, limit)
                    .await
                    .map_err(|error| EngineError::new(error.to_string())),
                Err(error) => Err(EngineError::new(error.to_string())),
            };
            // Say it now: seeding is when the denominator becomes known.
            announce_backfill(parts, state, std::time::Instant::now()).await;
            let _ = reply.send(outcome);
        }
        Job::RequestBody { message, reply } => {
            let outcome = match store.connect_background().await {
                Ok(connection) => backfill::request_body(&connection, &mut state.backfill, message)
                    .await
                    .map_err(|error| EngineError::new(error.to_string())),
                Err(error) => Err(EngineError::new(error.to_string())),
            };
            // Unconditional, not throttled: the interactive lane always wins (#316).
            announce_backfill_now(parts, state, std::time::Instant::now()).await;
            let _ = reply.send(outcome);
        }
        Job::RequestPayloads {
            message,
            parts: sections,
            reply,
        } => {
            let outcome = match store.connect_background().await {
                Ok(connection) => {
                    backfill::request_payloads(&connection, &mut state.backfill, message, &sections)
                        .await
                        .map_err(|error| EngineError::new(error.to_string()))
                }
                Err(error) => Err(EngineError::new(error.to_string())),
            }
            .map(|asked| unreachable_unless_up(asked, state.supervisor.link()));
            // Interactive: the user is watching a spinner for these bytes (#316).
            announce_backfill_now(parts, state, std::time::Instant::now()).await;
            let _ = reply.send(outcome);
        }
        Job::RequestWholeMessage { message, reply } => {
            let outcome = match store.connect_background().await {
                Ok(connection) => {
                    backfill::request_whole(&connection, &mut state.backfill, message)
                        .await
                        .map_err(|error| EngineError::new(error.to_string()))
                }
                Err(error) => Err(EngineError::new(error.to_string())),
            };
            announce_backfill_now(parts, state, std::time::Instant::now()).await;
            let _ = reply.send(outcome);
        }
        Job::RetryNow { reply } => {
            let moved = state.supervisor.retry_now(jiff::Timestamp::now());
            announce_link(parts, state, moved);
            let _ = reply.send(state.supervisor.link().clone());
        }
        Job::SetNetwork {
            state: network,
            reply,
        } => {
            let moved = state
                .supervisor
                .set_network(network, jiff::Timestamp::now());
            state.wake.network_changed(jiff::Timestamp::now());
            announce_link(parts, state, moved);
            let _ = reply.send(state.supervisor.link().clone());
        }
        Job::Sleeping { reply } => {
            power_moved(state, crate::sleep::Power::Asleep);
            let _ = reply.send(());
        }
        Job::Woke { reply } => {
            power_moved(state, crate::sleep::Power::Awake);
            let _ = reply.send(());
        }
        Job::LinkState { reply } => {
            let _ = reply.send(state.supervisor.link().clone());
        }
        Job::BackfillProgress { reply } => {
            let _ = reply.send(state.backfill.progress());
        }
        Job::Sync { mailbox, reply } => {
            let outcome = sync(parts, store, state, mailbox).await;
            let _ = reply.send(outcome);
        }
    }
}

/// A queued payload ask on a link that cannot carry it says so now, so a person waiting on a save
/// hears "offline" instead of "still downloading" later.
pub(super) fn unreachable_unless_up(asked: PayloadAsk, link: &Link) -> PayloadAsk {
    let down = match link {
        Link::Online { .. } => false,
        Link::Waiting { attempts, .. } => *attempts > 0,
        Link::Offline | Link::Blocked(_) => true,
    };
    if asked == PayloadAsk::Queued && down {
        PayloadAsk::Unreachable
    } else {
        asked
    }
}

pub(super) async fn drain(
    parts: &EngineParts,
    store: &Store,
    state: &mut State,
) -> Result<DrainSummary, EngineError> {
    // Without a session the queue is not failed, only not sent yet (local-first): a link that is
    // not up leaves every row where it is.
    if !state.supervisor.link().is_online() {
        let moved = state
            .supervisor
            .poll(parts.backend.as_ref(), jiff::Timestamp::now(), entropy())
            .await;
        announce_link(parts, state, moved);
    }
    if !state.supervisor.link().is_online() {
        return Err(EngineError::new(offline_reason(state.supervisor.link())));
    }
    before_a_drain(state);
    let outcome = run_drain(parts, store).await;
    settle_drain(parts, state, outcome)
}

/// A write `SELECT`s its mailbox, so an `IDLE` armed afterwards misses a delivery that landed just
/// before it;
/// dropping the watcher's verification makes its next step a `STATUS` (#807).
pub(super) fn before_a_drain(state: &mut State) {
    if let Some(watcher) = state.watcher.as_mut() {
        watcher.unverified();
    }
}

/// Touches nothing of the engine's state, so a wave can run it beside its lanes (#1593); the caller
/// settles with `settle_drain`.
#[tracing::instrument(name = "drain", skip_all)]
pub(super) async fn run_drain(
    parts: &EngineParts,
    store: &Store,
) -> Result<DrainSummary, SyncError> {
    let connection = store.connect_background().await?;

    let smtp = SmtpContext {
        connector: parts.smtp.as_ref(),
        tokens: parts.tokens.as_ref(),
        blobs: &parts.blobs,
    };
    let drainer = Drainer::with_policy(parts.backend.as_ref(), parts.retry).with_smtp(smtp);

    let report = drainer
        .drain(&connection, parts.account, jiff::Timestamp::now())
        .await?;

    tracing::debug!(
        applied = report.applied,
        coalesced = report.coalesced,
        obsolete = report.obsolete,
        deferred = report.deferred,
        failed = report.failed.len(),
        uncertain = report.uncertain.len(),
        needs_resync = report.needs_resync.len(),
        "drained the operation queue"
    );

    Ok(DrainSummary {
        applied: report.applied,
        coalesced: report.coalesced,
        obsolete: report.obsolete,
        deferred: report.deferred,
        failed: report.failed.iter().map(|failure| failure.said()).collect(),
        uncertain: report
            .uncertain
            .iter()
            .map(|unresolved| unresolved.reason.clone())
            .collect(),
        needs_resync: report.needs_resync.clone(),
        thread_arrivals: report.thread_arrivals.clone(),
        mailboxes_changed: report.mailboxes_changed,
    })
}

pub(super) fn settle_drain(
    parts: &EngineParts,
    state: &mut State,
    outcome: Result<DrainSummary, SyncError>,
) -> Result<DrainSummary, EngineError> {
    match outcome {
        Ok(summary) => Ok(summary),
        Err(error) => {
            tracing::warn!(%error, "the drain pass failed");
            // Noticed by the operation that hit it, not the next tick: a session that died
            // mid-drain has already cost the user one action.
            if let SyncError::Backend(backend) = &error {
                let moved = state.supervisor.observe(backend, jiff::Timestamp::now());
                announce_link(parts, state, moved);
            }
            Err(EngineError::new(error.to_string()))
        }
    }
}

pub(super) fn offline_reason(link: &Link) -> String {
    match link {
        Link::Blocked(blocker) => blocker.reason().to_string(),
        Link::Offline => "there is no network".to_string(),
        Link::Waiting { .. } => "not connected yet".to_string(),
        Link::Online { .. } => "connected".to_string(),
    }
}

/// One place because a link change and a sync pass move the same status. `SyncProgress` rather than
/// `ConnectionChanged` while counting: different questions, drawn differently.
pub(super) fn announce_status(parts: &EngineParts, status: &SyncStatus) {
    if let SyncStatus::Syncing {
        progress: Some(progress),
        ..
    } = status
    {
        parts.events.emit(Event::SyncProgress {
            account: parts.account,
            done: progress.done,
            total: progress.total,
        });
        return;
    }
    parts.events.emit(Event::ConnectionChanged {
        account: parts.account,
        state: connection_of(status),
    });
    if let SyncStatus::Error { reason, .. } = status {
        parts.events.emit(Event::Error {
            message: reason.clone(),
            account: Some(parts.account),
        });
    }
}

/// `needs_credentials` is how `postio-sync` tells its two blockers apart: a refused credential is
/// `Auth` (never retried
/// on a timer), anything else a retry cannot fix is `Config`. `Network` and `Server` are reserved
/// (ADR 0005 Q10).
pub(super) fn connection_of(status: &SyncStatus) -> postio_core::ConnectionState {
    match status {
        SyncStatus::Offline => postio_core::ConnectionState::Offline,
        SyncStatus::Connecting => postio_core::ConnectionState::Connecting,
        SyncStatus::Idle { .. } | SyncStatus::Syncing { .. } => {
            postio_core::ConnectionState::Online
        }
        SyncStatus::Error {
            needs_credentials,
            no_password,
            ..
        } => postio_core::ConnectionState::Failing {
            reason: if *no_password {
                postio_core::FailureReason::NoPassword
            } else if *needs_credentials {
                postio_core::FailureReason::Auth
            } else {
                postio_core::FailureReason::Config
            },
        },
    }
}

pub(super) fn announce_link(parts: &EngineParts, state: &mut State, moved: Option<Link>) {
    let Some(link) = moved else {
        return;
    };
    // Through `Debug`, then redacted: a `Blocked` link carries its reason, and an unusable
    // credential names the account.
    tracing::info!(
        link = %postio_model::address::redact_addresses(&format!("{link:?}")),
        "connection state changed"
    );
    let status = state.status.borrow_mut().on_link(&link);
    parts.events.emit(Event::ConnectionChanged {
        account: parts.account,
        state: connection_of(&status),
    });
    if let Link::Waiting {
        throttled_since: Some(since),
        ..
    } = link
    {
        parts.events.emit(Event::SyncThrottled {
            account: parts.account,
            since,
        });
    }
    if let SyncStatus::Error { reason, .. } = &status {
        tracing::error!(
            reason = %postio_model::address::redact_addresses(reason),
            "connection failing"
        );
        parts.events.emit(Event::Error {
            message: reason.clone(),
            account: Some(parts.account),
        });
    }
}

/// `None` before the first sync has found one.
pub(super) async fn drafts_mailbox(parts: &EngineParts) -> Option<MailboxId> {
    let connection = parts.database.connect().await.ok()?;
    postio_storage::repository::MailboxRepository::new(&connection)
        .by_role(parts.account, postio_model::MailboxRole::Drafts)
        .await
        .ok()
        .flatten()
        .map(|mailbox| mailbox.id)
}

pub(super) async fn announce_drain(
    parts: &EngineParts,
    outcome: &Result<DrainSummary, EngineError>,
) {
    let events = &parts.events;
    let account = parts.account;
    match outcome {
        Ok(summary) => {
            // A drain moves drafts between Drafts and the Outbox, decided by `send_state`, so both
            // are re-read. Coarse on
            // purpose: the report does not distinguish operation kinds, and a stale "Sending" row
            // is worse.
            let moved =
                summary.applied > 0 || !summary.failed.is_empty() || !summary.uncertain.is_empty();
            if moved && let Some(drafts) = drafts_mailbox(parts).await {
                events.emit(Event::MessageListChanged {
                    account,
                    mailbox: drafts,
                });
            }
            for mailbox in &summary.needs_resync {
                events.emit(Event::MessageListChanged {
                    account,
                    mailbox: *mailbox,
                });
            }
            if summary.mailboxes_changed {
                events.emit(Event::MailboxesChanged { account });
            }
            for (thread, members_added) in summary.thread_arrivals.clone().into_threads() {
                events.emit(Event::ThreadChanged {
                    account,
                    thread,
                    members_added,
                });
            }
            // Never silently empty: an operation given up on is one the user
            // believes happened.
            for reason in &summary.failed {
                events.emit(Event::Error {
                    message: reason.clone(),
                    account: Some(account),
                });
            }
            // Deliberately not an error (#674): a send that may have arrived is a question, asked
            // by the `Unconfirmed` draft. Logged so a bug report can see it.
            for reason in &summary.uncertain {
                tracing::warn!(reason, "an operation settled without a knowable outcome");
            }
        }
        Err(error) => {
            events.emit(Event::Error {
                message: error.message().to_string(),
                account: Some(account),
            });
        }
    }
}
