//! Concurrent mailbox sync waves and per-folder sync passes.

use super::*;

/// The IMAP-side ceiling: a fourth lane would share a connection and pay a `SELECT` per batch. It
/// does not bind
/// today, because `sync_lanes` is bounded by the smaller database store (#729); #733 measured what
/// raising it buys.
pub(super) const MAX_SYNC_LANES: usize = 3;

/// One for the UI thread's reads and one for the engine's housekeeping between waves.
pub(super) const RESERVED_FOR_ELSEWHERE: usize = 2;

/// The database store decides because it is scarcer: passes contend for one writer, and leaving
/// `RESERVED_FOR_ELSEWHERE` keeps the list answering during a first sync. The limit is a parameter
/// so both ceilings are testable.
pub(super) fn sync_lanes(concurrent_passes: usize) -> usize {
    concurrent_passes
        .saturating_sub(RESERVED_FOR_ELSEWHERE)
        .clamp(1, MAX_SYNC_LANES)
}

pub(super) fn inbox_pass_pending(state: &State, active: &[MailboxId]) -> bool {
    state
        .to_sync
        .iter()
        .chain(active)
        .any(|mailbox| state.inbox_ids.contains(mailbox))
}

/// INBOX first, and nothing else until it has had its turn (`postio_sync::order`): a queued INBOX
/// is taken ahead of
/// everything, and while its pass or its first page of bodies is in flight nothing else is
/// admitted; if no fetch runs
/// (`bodies_running`) the hold is dropped. `None` means hold the lane free.
pub(super) fn next_to_sync(
    state: &mut State,
    active: &[MailboxId],
    bodies_running: bool,
) -> Option<MailboxId> {
    if let Some(position) = state
        .to_sync
        .iter()
        .position(|mailbox| state.inbox_ids.contains(mailbox))
    {
        return state.to_sync.remove(position);
    }
    if inbox_pass_pending(state, active) {
        return None;
    }
    if state.inbox_page_pending {
        if bodies_running && !state.backfill.is_idle() {
            return None;
        }
        state.inbox_page_pending = false;
    }
    state.to_sync.pop_front()
}

/// Sync several mailboxes at once, in priority order, until something the wave cannot answer
/// arrives; that job
/// is returned and the interrupted passes go back on the front of the queue. Lanes pay off on slow
/// links (#733).
/// A completed pass admits the next mailbox only after the checks `interruption` watches, or a
/// self-feeding wave
/// starves the arm that yields to the user (#944, #122).
pub(super) async fn sync_wave(
    parts: &EngineParts,
    store: &Store,
    state: &mut State,
    inbox: &async_channel::Receiver<Job>,
) -> Option<Job> {
    if !state.supervisor.link().is_online() {
        let moved = state
            .supervisor
            .poll(parts.backend.as_ref(), jiff::Timestamp::now(), entropy())
            .await;
        announce_link(parts, state, moved);
    }
    if !state.supervisor.link().is_online() {
        return None;
    }

    // Shared by every pass and cancelled as one; a cancelled pass keeps what it committed, so this
    // costs at most the batch on the wire.
    let cancel = postio_account::cancel::CancelToken::new();

    // Cloned, not borrowed: a pass is settled with `&mut state` while its wave-mates still hold
    // their own handle (see `State::status`).
    let status = state.status.clone();

    // Every pass rings this once per committed batch; the loop answers by looking up from the
    // headers (see `claim_bodies_for_the_wave`).
    let yield_point = tokio::sync::Notify::new();
    let filing = state.filing.get();
    let make_pass = |mailbox: MailboxId, connection: Checkout| {
        let status = status.clone();
        let cancel = cancel.clone();
        let yield_point = &yield_point;
        let filing = filing.clone();
        async move {
            sync_pass(
                parts,
                &connection,
                &status,
                mailbox,
                filing.as_deref(),
                &cancel,
                yield_point,
            )
            .await
        }
    };

    let settle_connection = match store.connect_background().await {
        Ok(connection) => connection,
        Err(error) => {
            tracing::warn!(%error, "no connection to settle a sync wave");
            return None;
        }
    };

    let lanes = sync_lanes(postio_storage::MAX_CONCURRENT_PASSES);
    let mut admitted: Vec<MailboxId> = Vec::new();
    // Current occupants, unlike `admitted`: a folder that changed while its pass runs needs no
    // second pass; one that changed after does.
    let mut active: Vec<MailboxId> = Vec::new();
    let mut running = FuturesUnordered::new();
    while running.len() < lanes {
        let Some(mailbox) = next_to_sync(state, &active, false) else {
            break;
        };
        match store.connect_background().await {
            Ok(connection) => {
                admitted.push(mailbox);
                active.push(mailbox);
                running.push(make_pass(mailbox, connection));
            }
            Err(error) => {
                // Put it back, not dropped: the next wave will have a connection.
                state.to_sync.push_front(mailbox);
                tracing::warn!(%error, "no connection for a sync lane");
                break;
            }
        }
    }
    if running.is_empty() {
        return None;
    }

    // Settled and pumped the instant each pass finishes (#631); batching waited out the slowest
    // wave-mate.
    let mut interrupted: Vec<MailboxId> = Vec::new();
    let mut asked_to_stop = false;
    let mut handed_back: Option<Job> = None;
    // On a clock of its own, not header commits: a wave whose folders are done keeps fetching
    // bodies with no batch to ring, and new mail went unseen.
    let mut look_at = Some(tokio::time::Instant::now());
    // Beside the lanes, never inside a handler: a pass suspends holding the write gate, so a fetch
    // taking the gate
    // from a handler deadlocks.
    let mut bodies = FuturesUnordered::new();
    let mut looks: FuturesUnordered<futures_util::future::LocalBoxFuture<'_, Look>> =
        FuturesUnordered::new();
    let mut idle_cancel: Option<postio_account::cancel::CancelToken> = None;
    let mut drains = FuturesUnordered::new();
    let make_drain = || run_drain(parts, store);
    let make_bodies = |claims: Vec<postio_sync::backfill::Claim>, inline_cap: Option<u64>| async move {
        fetch_bodies(parts, store, inline_cap, claims, inbox).await
    };
    let make_look = |step: Watch| -> Option<futures_util::future::LocalBoxFuture<'_, Look>> {
        match step {
            Watch::Idle {
                mailbox,
                path,
                timeout,
                cancel,
            } => Some(Box::pin(async move {
                Look::Woke(mailbox, parts.backend.idle(&path, timeout, &cancel).await)
            })),
            Watch::Poll { mailbox, path } => Some(Box::pin(async move {
                Look::Observed(mailbox, parts.backend.status(&path).await)
            })),
            Watch::Wait { .. } => None,
        }
    };
    // A macro, not a closure: each arm borrows a different queue, and a closure would hold them all
    // across the `select!`.
    macro_rules! act_on {
        ($attention:expr) => {
            match $attention {
                Asked::Nothing => {}
                Asked::FetchNow => {
                    let mut claims = Vec::new();
                    while let Some(claim) = state.backfill.next_interactive_body() {
                        claims.push(claim);
                    }
                    if !claims.is_empty() {
                        let inline_cap = state.backfill.policy().max_inline_bytes;
                        bodies.push(make_bodies(claims, inline_cap));
                    }
                }
                Asked::DrainNow => {
                    before_a_drain(state);
                    drains.push(make_drain());
                }
                Asked::Stop(job) => {
                    handed_back = job;
                    asked_to_stop = true;
                    cancel.cancel();
                }
            }
        };
    }

    macro_rules! refill {
        () => {
            while running.len() < lanes {
                let Some(mailbox) = next_to_sync(state, &active, !bodies.is_empty()) else {
                    break;
                };
                match store.connect_background().await {
                    Ok(connection) => {
                        admitted.push(mailbox);
                        active.push(mailbox);
                        running.push(make_pass(mailbox, connection));
                    }
                    Err(error) => {
                        state.to_sync.push_front(mailbox);
                        tracing::warn!(%error, "no connection for a refilled sync lane");
                        break;
                    }
                }
            }
        };
    }

    // `looks` does not keep the wave going: an `IDLE` lasts minutes and is wound down below.
    while !running.is_empty() || !bodies.is_empty() || !drains.is_empty() {
        tokio::select! {
            biased;
            // Completions first, so a finishing wave does not notice a job and mark everything
            // cancelled.
            Some(outcome) = running.next(), if !running.is_empty() => {
                let stopped_early = outcome.was_cancelled();
                // A pass the store turned away as busy is owed another turn like a cancelled one
                // (#1594): requeued at the front, not shown as an error.
                let turned_away = outcome.was_transient();
                if stopped_early || turned_away {
                    interrupted.push(outcome.mailbox);
                }
                active.retain(|mailbox| *mailbox != outcome.mailbox);
                // The wave acts on its own initiative, so a failed pass is reported here; an
                // interrupted one is
                // not a failure and would put a spurious error up.
                if let Err(error) = settle_pass(parts, state, &settle_connection, outcome).await
                    && !stopped_early
                    && !turned_away
                {
                    parts.events.emit(Event::Error {
                        message: error.message().to_string(),
                        account: Some(parts.account),
                    });
                }
                if !asked_to_stop {
                    act_on!(Asked::FetchNow);
                }
                // The interruption conditions are checked here too: `biased;` polls completions
                // first, so
                // back-to-back completions could starve the other arms (the first refill was
                // reverted for it).
                if !asked_to_stop {
                    let draining = !drains.is_empty();
                    act_on!(attend(parts, store, state, inbox, draining).await);
                }
                // Bodies start now beside the lanes, not in place (an in-handler drain froze the
                // lanes and could take the
                // write gate from a holder, #631). Claimed before the refill, which asks whether
                // INBOX's page is on the wire.
                while !asked_to_stop
                    && bodies.len() < BATCHES_BESIDE_A_WAVE
                    && let Some(claims) = claim_bodies_for_the_wave(parts, store, state, inbox, &active).await
                {
                    let inline_cap = state.backfill.policy().max_inline_bytes;
                    bodies.push(make_bodies(claims, inline_cap));
                }
                if !asked_to_stop {
                    refill!();
                }
            }
            // A local mutation is not a job, so the queue is watched too or a send waits out every
            // folder in
            // `to_sync` (#944); off while a drain is in flight so a queue being drained does not
            // start another.
            _ = wait_for_job(inbox), if !asked_to_stop => {
                let draining = !drains.is_empty();
                act_on!(attend(parts, store, state, inbox, draining).await);
            }
            _ = wait_for_queued_work(parts, store), if !asked_to_stop && drains.is_empty() => {
                act_on!(attend(parts, store, state, inbox, false).await);
            }
            Some(fetched) = bodies.next(), if !bodies.is_empty() => {
                settle_bodies(parts, state, fetched).await;
                if !asked_to_stop {
                    act_on!(Asked::FetchNow);
                }
                while !asked_to_stop
                    && bodies.len() < BATCHES_BESIDE_A_WAVE
                    && let Some(claims) = claim_bodies_for_the_wave(parts, store, state, inbox, &active).await
                {
                    let inline_cap = state.backfill.policy().max_inline_bytes;
                    bodies.push(make_bodies(claims, inline_cap));
                }
                if !asked_to_stop {
                    refill!();
                }
            }
            // A failed drain stops the wave: the loop's drain has the link's supervision, and a
            // still-due queue would otherwise start one every poll.
            Some(outcome) = drains.next(), if !drains.is_empty() => {
                let outcome = settle_drain(parts, state, outcome);
                let failed = outcome.is_err();
                announce_drain(parts, &outcome).await;
                if failed && !asked_to_stop {
                    asked_to_stop = true;
                    cancel.cancel();
                }
            }
            // A change to a folder no lane is syncing gets a lane of its own, not by cancelling (a
            // half-done pass costs
            // its resume); a mid-pass folder is queued for one more pass. The watcher's first look
            // always reads as a
            // change, so the inbox gets one pass it did not need, which also catches mail that
            // arrived during its own pass.
            Some(look) = looks.next(), if !looks.is_empty() => {
                idle_cancel = None;
                look_at = Some(tokio::time::Instant::now());
                if let Some(mailbox) = settle_look(parts, state, look)
                    && !asked_to_stop
                {
                    if active.contains(&mailbox) {
                        if !state.to_sync.contains(&mailbox) {
                            state.to_sync.push_front(mailbox);
                        }
                    } else {
                        state.to_sync.retain(|queued| *queued != mailbox);
                        match store.connect_background().await {
                            Ok(connection) => {
                                tracing::debug!(
                                    mailbox = mailbox.get(),
                                    "a watched folder changed during the wave; syncing it beside the lanes"
                                );
                                admitted.push(mailbox);
                                active.push(mailbox);
                                running.push(make_pass(mailbox, connection));
                            }
                            Err(error) => {
                                state.to_sync.push_front(mailbox);
                                tracing::warn!(%error, "no connection for a changed folder's lane");
                            }
                        }
                    }
                }
            }
            () = sleep_until_look(look_at), if look_at.is_some() && looks.is_empty() && !asked_to_stop => {
                look_at = None;
                let step = state
                    .watcher
                    .as_mut()
                    .map_or(Watch::Wait { until: None }, |watcher| watcher.next_push(jiff::Timestamp::now()));
                match step {
                    Watch::Wait { until } => {
                        let delay = until
                            .map(|at| std::time::Duration::try_from(at - jiff::Timestamp::now()).unwrap_or_default())
                            .unwrap_or(POLL_INTERVAL);
                        look_at = Some(
                            tokio::time::Instant::now() + delay.clamp(WATCH_FLOOR, POLL_INTERVAL),
                        );
                    }
                    step => {
                        if let Watch::Idle { cancel, .. } = &step {
                            idle_cancel = Some(cancel.clone());
                        }
                        looks.extend(make_look(step));
                    }
                }
            }
            _ = yield_point.notified(), if !asked_to_stop => {
                while bodies.len() < BATCHES_BESIDE_A_WAVE
                    && let Some(claims) = claim_bodies_for_the_wave(parts, store, state, inbox, &active).await
                {
                    let inline_cap = state.backfill.policy().max_inline_bytes;
                    bodies.push(make_bodies(claims, inline_cap));
                }
            }
        }
    }

    // Wound down, never dropped: a dropped `IDLE` hands the pool a session still inside the command
    // (#755).
    if let Some(cancel) = idle_cancel.take() {
        cancel.cancel();
    }
    while let Some(look) = looks.next().await {
        if let Some(mailbox) = settle_look(parts, state, look)
            && !state.to_sync.contains(&mailbox)
        {
            state.to_sync.push_back(mailbox);
        }
    }

    // Back on the front in the order taken off: INBOX must not come back behind the archive it
    // started with.
    for mailbox in admitted.iter().rev() {
        if interrupted.contains(mailbox) {
            state.to_sync.push_front(*mailbox);
        }
    }
    if !interrupted.is_empty() {
        tracing::debug!(
            mailboxes = interrupted.len(),
            "sync wave interrupted; requeued"
        );
    }
    handed_back
}

/// The wave looks at the inbox on its own clock and holds a real `IDLE` on the watch connection.
/// Only the inbox:
/// every folder's first observation reads as a change, so polling them all would start a pass per
/// folder.
pub(super) enum Look {
    Woke(
        MailboxId,
        Result<Vec<postio_account::backend::MailboxEvent>, BackendError>,
    ),
    Observed(
        MailboxId,
        Result<postio_account::backend::MailboxStatus, BackendError>,
    ),
}

pub(super) fn settle_look(parts: &EngineParts, state: &mut State, look: Look) -> Option<MailboxId> {
    let now = jiff::Timestamp::now();
    let (mailbox, wake) = match look {
        Look::Woke(mailbox, Ok(events)) => {
            (mailbox, state.watcher.as_mut()?.woke(mailbox, &events, now))
        }
        Look::Observed(mailbox, Ok(status)) => (
            mailbox,
            state.watcher.as_mut()?.observed(mailbox, &status, now),
        ),
        Look::Woke(mailbox, Err(error)) | Look::Observed(mailbox, Err(error)) => {
            if let Some(watcher) = state.watcher.as_mut() {
                watcher.failed(mailbox, now);
            }
            let moved = state.supervisor.observe(&error, now);
            announce_link(parts, state, moved);
            return None;
        }
    };
    (wake == Wake::Changed).then_some(mailbox)
}

pub(super) async fn sleep_until_look(at: Option<tokio::time::Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

pub(super) struct PassOutcome {
    pub(super) mailbox: MailboxId,
    pub(super) result: Result<SyncSummary, PassFailure>,
    pub(super) arrived: Vec<MessageId>,
}

impl PassOutcome {
    pub(super) fn was_cancelled(&self) -> bool {
        matches!(
            &self.result,
            Err(PassFailure::Failed(SyncError::Backend(
                BackendError::Cancelled
            )))
        )
    }

    /// The store turned a write away as busy (#1594): owed another turn like a cancelled pass.
    pub(super) fn was_transient(&self) -> bool {
        matches!(
            &self.result,
            Err(PassFailure::Failed(SyncError::Storage(error))) if error.is_busy()
        )
    }
}

pub(super) enum PassFailure {
    /// Renamed or removed by another client between discovery and this wave; not the link's fault.
    NoSuchMailbox,
    Failed(SyncError),
}

impl fmt::Display for PassFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSuchMailbox => f.write_str("that folder is not in the local store"),
            Self::Failed(error) => write!(f, "{error}"),
        }
    }
}

/// First time `sync_mailbox`, afterwards `resync_mailbox`, decided by whether the mailbox has sync
/// state.
/// Touches nothing needing `&mut State`, since passes run concurrently; the rest is `settle_pass`'s
/// job.
// Named `sync`: the span is the log surface for a mailbox pass and `logging_privacy` keys on it.
#[tracing::instrument(name = "sync", skip_all, fields(mailbox = mailbox.get(), path, incremental))]
pub(super) async fn sync_pass(
    parts: &EngineParts,
    connection: &Checkout,
    status: &RefCell<StatusTracker>,
    mailbox: MailboxId,
    filing: Option<&dyn FilingPass>,
    cancel: &postio_account::cancel::CancelToken,
    yield_point: &tokio::sync::Notify,
) -> PassOutcome {
    let failed = |failure: PassFailure| PassOutcome {
        mailbox,
        result: Err(failure),
        arrived: Vec::new(),
    };
    let record = match MailboxRepository::new(connection).get(mailbox).await {
        Ok(Some(record)) => record,
        Ok(None) => return failed(PassFailure::NoSuchMailbox),
        Err(error) => return failed(PassFailure::Failed(error.into())),
    };
    let synced_before = match SyncStateRepository::new(connection).get(mailbox).await {
        Ok(state) => state.is_some(),
        Err(error) => return failed(PassFailure::Failed(error.into())),
    };

    // A folder path is a name the user chose, not mail or an address. INBOX is what a person waits
    // on;
    // every other folder's headers are a backfill and take a shared connection only when nothing
    // else wants it.
    let quiet =
        (record.role != postio_model::MailboxRole::Inbox).then(|| background_backend(parts));
    let backend = quiet.as_deref().unwrap_or(parts.backend.as_ref());
    tracing::Span::current().record("path", record.path.as_str());
    tracing::Span::current().record("incremental", synced_before);
    tracing::info!("sync started");
    let started = std::time::Instant::now();

    announce_status(parts, &status.borrow_mut().on_sync_started(mailbox));

    let mut committed = Committed {
        parts,
        status,
        repaint: Repaint::new(parts.events.clone(), parts.account, mailbox),
        yield_point,
    };
    // Filled only by the incremental branch: a first sync inserts thousands of messages new to this
    // store, not new mail (no notification storm).
    let mut arrived: Vec<MessageId> = Vec::new();
    // `SyncSummary` folds changed and vanished into `updated`, so only here can we tell that
    // `arrived` accounts for everything the pass did to the list.
    let mut only_arrivals = false;
    let mut thread_arrivals = postio_sync::threaded::ThreadArrivals::default();
    let result = if synced_before {
        // Arrivals go to the filing pass when a Focus host gave one; a first sync never files (spec
        // 007).
        resync::resync_mailbox_filing(connection, backend, &record, filing, cancel, |progress| {
            committed.batch(progress)
        })
        .await
        .map(|outcome| {
            if let resync::Outcome::Incremental {
                arrived: ids,
                changed,
                vanished,
                filed_away,
                thread_arrivals: joined,
            } = &outcome
            {
                thread_arrivals = joined.clone();
                // What Focus's filing pass filtered or held is not new mail anybody is told of; the
                // view re-reads instead.
                arrived = ids
                    .iter()
                    .copied()
                    .filter(|id| !filed_away.contains(id))
                    .collect();
                only_arrivals = *vanished == 0 && *changed == ids.len() && filed_away.is_empty();
            }
            // A backend with no MODSEQ re-reads the folder every pass, so what it inserted arrived
            // since the last (#1704);
            // every other full pass is a reload, and announcing it would be a notification storm.
            if let resync::Outcome::Full {
                reason: postio_model::FullResyncReason::NoModSeq,
                report,
            } = &outcome
            {
                arrived = report
                    .arrived
                    .iter()
                    .copied()
                    .filter(|id| !report.filed_away.contains(id))
                    .collect();
                thread_arrivals = report.thread_arrivals.clone();
            }
            summarise_resync(outcome)
        })
    } else {
        initial::sync_mailbox(connection, backend, &record, cancel, |progress| {
            committed.batch(progress)
        })
        .await
        .map(|report| SyncSummary {
            inserted: report.inserted,
            updated: report.updated,
            threaded: report.threaded,
            full: true,
        })
    };

    if let Ok(summary) = &result {
        tracing::info!(
            inserted = summary.inserted,
            updated = summary.updated,
            threaded = summary.threaded,
            full = summary.full,
            elapsed_ms = started.elapsed().as_millis() as u64,
            "sync finished"
        );
        // Recorded here, where a pass has completed: a failed pass has not synced the folder
        // (#1281).
        if let Err(error) = MailboxRepository::new(connection)
            .record_sync(mailbox, jiff::Timestamp::now())
            .await
        {
            tracing::warn!(%error, "the folder synced but the time could not be recorded");
        }
        // `MessageListChanged` makes the view discard and rebuild every row widget; when `arrived`
        // describes every
        // insert, `NewMail` lets it prepend instead, and emitting both caused the flicker on every
        // sync tick (#72).
        let described_by_arrivals = only_arrivals && !arrived.is_empty();
        if summary.changed() && !described_by_arrivals {
            parts.events.emit(Event::MessageListChanged {
                account: parts.account,
                mailbox,
            });
        }
        if !arrived.is_empty() {
            parts.events.emit(Event::NewMail {
                account: parts.account,
                mailbox,
                messages: arrived.clone(),
            });
        }
        // After the transactions commit, one event per thread; filed-away arrivals count, since the
        // thread changed.
        for (thread, members_added) in thread_arrivals.into_threads() {
            parts.events.emit(Event::ThreadChanged {
                account: parts.account,
                thread,
                members_added,
            });
        }
    }

    PassOutcome {
        mailbox,
        result: result.map_err(PassFailure::Failed),
        arrived,
    }
}

pub(super) async fn settle_pass(
    parts: &EngineParts,
    state: &mut State,
    connection: &Checkout,
    outcome: PassOutcome,
) -> Result<SyncSummary, EngineError> {
    let turned_away = outcome.was_transient();
    let PassOutcome {
        mailbox,
        result,
        arrived,
    } = outcome;
    let now = jiff::Timestamp::now();

    // A cancelled pass is neither a failure nor a completed one: it keeps what it committed and
    // leaves the supervisor alone, since the link is fine.
    if let Err(PassFailure::Failed(SyncError::Backend(BackendError::Cancelled))) = &result {
        announce_status(parts, &state.status.borrow_mut().on_sync_abandoned(mailbox));
        return Err(EngineError::new("the sync pass was interrupted"));
    }

    match result {
        Ok(summary) => {
            announce_status(
                parts,
                &state.status.borrow_mut().on_sync_finished(mailbox, now),
            );
            if state.failing.remove(&mailbox) {
                parts.events.emit(Event::MailboxSyncChanged {
                    account: parts.account,
                    mailbox,
                    failure: None,
                });
            }
            // `done == total` is how the stream says a sync completed; an empty mailbox never
            // counted anything to reach it.
            if matches!(
                state.status.borrow().status(),
                SyncStatus::Idle {
                    last_sync: Some(_),
                    ..
                }
            ) {
                parts.events.emit(Event::SyncProgress {
                    account: parts.account,
                    done: 0,
                    total: 0,
                });
            }
            if summary.changed() {
                // A sync changes the set of messages missing a body, and new mail arrives above
                // wherever the backwards walk had reached.
                state.backfill_walk = Walk::Open;
                match backfill::seed(
                    connection,
                    &mut state.backfill,
                    mailbox,
                    parts.backfill.seed_batch,
                )
                .await
                {
                    Ok(queued) => {
                        if queued > 0 && state.inbox_ids.contains(&mailbox) {
                            state.inbox_page_pending = true;
                        }
                    }
                    Err(error) => {
                        parts.events.emit(Event::Error {
                            message: error.to_string(),
                            account: Some(parts.account),
                        });
                    }
                }

                // What just arrived goes ahead of the backlog: words, then attachments (see
                // `Backfill::arrived`).
                for message in &arrived {
                    if let Err(error) =
                        backfill::request_arrived(connection, &mut state.backfill, *message).await
                    {
                        tracing::debug!(%error, "an arrival could not be queued for its body");
                    }
                }

                // The draft reserved its `Message-ID` before the first attempt, so a message
                // arriving with that id
                // confirms the send (#674); only when the pass changed something.
                match postio_sync::send::confirm_unconfirmed(connection, parts.account).await {
                    Ok(resolved) => {
                        for (draft, message) in resolved {
                            tracing::debug!(draft = draft.get(), "an unconfirmed send is resolved");
                            parts.events.emit(Event::MessagesChanged {
                                account: parts.account,
                                messages: vec![message],
                            });
                        }
                    }
                    // The drafts stay `Unconfirmed`, the honest state; the next pass looks again.
                    Err(error) => {
                        tracing::warn!(%error, "could not check for resolved sends");
                    }
                }
            }
            Ok(summary)
        }
        Err(failure) => {
            tracing::warn!(error = %failure, "sync failed");
            if let PassFailure::Failed(SyncError::Backend(backend)) = &failure {
                let moved = state.supervisor.observe(backend, now);
                announce_link(parts, state, moved);
            }
            announce_status(parts, &state.status.borrow_mut().on_sync_abandoned(mailbox));
            // Kept until a pass of the folder completes (#1731), unless the link went down (its
            // state says so) or nothing failed the folder.
            let the_folders = !turned_away && !matches!(failure, PassFailure::NoSuchMailbox);
            if the_folders && state.supervisor.link().is_online() {
                state.failing.insert(mailbox);
                parts.events.emit(Event::MailboxSyncChanged {
                    account: parts.account,
                    mailbox,
                    failure: Some(failure.to_string()),
                });
            }
            Err(EngineError::new(failure.to_string()))
        }
    }
}

/// One mailbox synced now for a caller waiting on the answer (`Job::Sync`), without the wave's
/// machinery.
pub(super) async fn sync(
    parts: &EngineParts,
    store: &Store,
    state: &mut State,
    mailbox: MailboxId,
) -> Result<SyncSummary, EngineError> {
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

    let connection = store
        .connect()
        .await
        .map_err(|error| EngineError::new(error.to_string()))?;
    let cancel = postio_account::cancel::CancelToken::new();
    let yield_point = tokio::sync::Notify::new();
    let filing = state.filing.get();
    let outcome = sync_pass(
        parts,
        &connection,
        &state.status,
        mailbox,
        filing.as_deref(),
        &cancel,
        &yield_point,
    )
    .await;
    settle_pass(parts, state, &connection, outcome).await
}

pub(super) fn summarise_resync(outcome: resync::Outcome) -> SyncSummary {
    match outcome {
        resync::Outcome::UpToDate => SyncSummary::default(),
        resync::Outcome::Full { report, .. } | resync::Outcome::Rebuilt { report } => SyncSummary {
            inserted: report.inserted,
            updated: report.updated,
            threaded: report.threaded,
            full: true,
        },
        // An incremental pull counts what moved, not what it wrote; a flag change or a vanished
        // message makes the list stale.
        resync::Outcome::Incremental {
            changed, vanished, ..
        } => SyncSummary {
            inserted: 0,
            updated: changed + vanished,
            threaded: 0,
            full: false,
        },
    }
}
