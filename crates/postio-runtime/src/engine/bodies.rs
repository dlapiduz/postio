//! Body backfill queueing, fetching, settling, and progress reporting.

use super::*;

/// Each call asks for the next batch because a landed body leaves `needing_backfill`, so the walk
/// lives in
/// durable rows (#318). Candidates over `max_body_bytes` or failed this session are set aside and
/// count
/// zero, so the caller stops; `backfill_walk` stops the re-asking.
pub(super) async fn top_up_backfill(
    parts: &EngineParts,
    store: &Store,
    state: &mut State,
) -> usize {
    top_up_backfill_at(parts, store, state, std::time::Instant::now()).await
}

pub(super) async fn top_up_backfill_at(
    parts: &EngineParts,
    store: &Store,
    state: &mut State,
    now: std::time::Instant,
) -> usize {
    if state.backfill_walk.rests(now) {
        return 0;
    }
    let Ok(connection) = store.connect_background().await else {
        // Not latched: the next pass will have a connection.
        return 0;
    };
    let mut mailboxes = match MailboxRepository::new(&connection)
        .list_for_account(parts.account)
        .await
    {
        Ok(mailboxes) => mailboxes,
        Err(error) => {
            tracing::warn!(%error, "cannot read the account's folders to top up the backfill");
            return 0;
        }
    };
    mailboxes.sort_by_key(|mailbox| postio_sync::order::sync_priority(mailbox.role));

    for mailbox in mailboxes.iter().filter(|mailbox| mailbox.selectable) {
        let queued = match backfill::seed_at(
            &connection,
            &mut state.backfill,
            mailbox.id,
            parts.backfill.seed_batch,
            now,
        )
        .await
        {
            Ok(queued) => queued,
            Err(error) => {
                tracing::warn!(%error, "cannot top up the backfill for a folder");
                continue;
            }
        };
        if queued > 0 {
            // Counts and a folder id, all a log may carry about mail.
            tracing::debug!(mailbox = mailbox.id.get(), queued, "backfill topped up");
            announce_backfill(parts, state, std::time::Instant::now()).await;
            return queued;
        }
    }

    // Header blocks for rows that cannot rebuild one from disk (#884); unconditional because it is
    // a
    // migration finishing, not a policy.
    for mailbox in mailboxes.iter().filter(|mailbox| mailbox.selectable) {
        let queued = match backfill::seed_header_blocks(
            &connection,
            &mut state.backfill,
            mailbox.id,
            parts.backfill.seed_batch,
        )
        .await
        {
            Ok(queued) => queued,
            Err(error) => {
                tracing::warn!(%error, "cannot top up the header blocks for a folder");
                continue;
            }
        };
        if queued > 0 {
            tracing::debug!(
                mailbox = mailbox.id.get(),
                queued,
                "header blocks topped up"
            );
            announce_backfill(parts, state, std::time::Instant::now()).await;
            return queued;
        }
    }

    // Payloads only after every folder's words and only if asked (ADR 0017): text is what makes
    // search
    // complete, and attachments first would leave a mailbox unsearchable.
    if parts.backfill.attachments == AttachmentPolicy::Eager {
        for mailbox in mailboxes.iter().filter(|mailbox| mailbox.selectable) {
            let queued = match backfill::seed_payloads(
                &connection,
                &mut state.backfill,
                mailbox.id,
                parts.backfill.seed_batch,
            )
            .await
            {
                Ok(queued) => queued,
                Err(error) => {
                    tracing::warn!(%error, "cannot top up the payloads for a folder");
                    continue;
                }
            };
            if queued > 0 {
                tracing::debug!(mailbox = mailbox.id.get(), queued, "payloads topped up");
                announce_backfill(parts, state, std::time::Instant::now()).await;
                return queued;
            }
        }
    }

    state.backfill_walk = state
        .backfill
        .next_retry(now)
        .map_or(Walk::Covered, Walk::Until);
    tracing::debug!("every folder's bodies are local, set aside, or waiting out a backoff");
    0
}

/// Fetch queued bodies a batch at a time, up to `BODY_WINDOW` writes at once; returns whether it
/// did anything.
/// A priority picks who takes the next free connection, not who loses one, so the general lane must
/// never be
/// full of background fetches; the window leaves one general connection for the reader (#1551).
pub(super) async fn pump_body(
    parts: &EngineParts,
    store: &Store,
    state: &mut State,
    inbox: &async_channel::Receiver<Job>,
    until: Instant,
    batches: usize,
) -> bool {
    let first = state.backfill.next_batch();
    let Some(head) = first.first() else {
        return false;
    };
    // Every claim carries the backfill's one token, so this cancels all of them (shutdown).
    let cancel = head.cancel.clone();

    // Read before the fetches start so nothing borrows `state` while they are in flight (ADR 0017,
    // #751).
    let inline_cap = state.backfill.policy().max_inline_bytes;

    // One batch is written while the next is on the wire (#1941); the look-ahead is claimed only
    // while
    // every guard still holds, and a claim for a batch that does not start goes back to its queue.
    let mut ready = prefetch_watched(parts, store, inbox, first).await;
    let mut done = 0;
    loop {
        done += 1;
        let (claims, prefetched) = ready;
        let ahead_claims = if done < batches
            && Instant::now() < until
            && nothing_asked(inbox)
            && state.supervisor.link().is_online()
            && !has_queued_work(parts, store).await
        {
            state.backfill.next_batch()
        } else {
            Vec::new()
        };
        let mut ahead = (!ahead_claims.is_empty())
            .then(|| Box::pin(prefetch_watched(parts, store, inbox, ahead_claims)));
        let mut arrived = None;

        state.busy.set(match claims.as_slice() {
            [only] => format!("the body backfill (message {})", only.request.message),
            many => format!("the body backfill ({} messages)", many.len()),
        });
        let mut waiting: std::collections::VecDeque<_> = claims.into();
        let mut running = FuturesUnordered::new();

        // Shutdown must not wait for the wire: fire the token when the channel closes, since the
        // command
        // timeout is twelve times the grace (#759). In-flight fetches are still drained so no claim
        // is left outstanding.
        let mut cancelled = false;
        loop {
            // A job arriving mid-batch waits at most for the bodies on the wire; what has not
            // started goes back.
            if !nothing_asked(inbox) {
                for claim in waiting.drain(..) {
                    state.backfill.release(claim);
                }
            }
            while running.len() < BODY_WINDOW {
                let Some(claim) = waiting.pop_front() else {
                    break;
                };
                running.push(fetch_one_body(
                    parts,
                    store,
                    inline_cap,
                    prefetched.clone(),
                    claim,
                ));
            }
            if running.is_empty() {
                break;
            }
            let settled = tokio::select! {
                biased;
                next = running.next() => next,
                landed = async { ahead.as_mut().expect("guarded").await },
                    if ahead.is_some() => {
                    arrived = Some(landed);
                    ahead = None;
                    continue;
                }
                () = wait_for_close(inbox), if !cancelled => {
                    cancel.cancel();
                    cancelled = true;
                    continue;
                }
            };
            let Some(Settled {
                message,
                mailbox,
                sections,
                result,
            }) = settled
            else {
                break;
            };
            // A slot just freed: start a just-opened message now rather than behind the window;
            // interactive only,
            // since a background top-up would make the call unbounded.
            if !cancelled && let Some(next) = state.backfill.next_interactive_body() {
                running.push(fetch_one_body(parts, store, inline_cap, None, next));
            }
            settle_body(parts, state, message, mailbox, sections, result).await;
        }

        let next = match (arrived, ahead) {
            (Some(landed), _) => Some(landed),
            (None, Some(pending)) => Some(pending.await),
            (None, None) => None,
        };
        let Some(next) = next else {
            break;
        };
        if cancelled || !nothing_asked(inbox) {
            for claim in next.0 {
                state.backfill.release(claim);
            }
            break;
        }
        ready = next;
    }
    true
}

type Batch = (
    Vec<postio_sync::backfill::Claim>,
    Option<Rc<RefCell<postio_sync::backfill::Prefetched>>>,
);

/// Awaited outside the drain loop's `select!`, where a stop used to wait out the whole command
/// (#1941);
/// closing the channel fires the claims' token and the prefetch unwinds, returning what it had.
pub(super) async fn prefetch_watched(
    parts: &EngineParts,
    store: &Store,
    inbox: &async_channel::Receiver<Job>,
    claims: Vec<postio_sync::backfill::Claim>,
) -> Batch {
    let cancel = claims.first().map(|claim| claim.cancel.clone());
    let mut fetching = std::pin::pin!(prefetch_batch(parts, store, claims));
    tokio::select! {
        batch = &mut fetching => batch,
        () = wait_for_close(inbox) => {
            if let Some(cancel) = &cancel {
                cancel.cancel();
            }
            fetching.await
        }
    }
}

/// Best-effort: whatever it does not bring back, `fetch_body` fetches the usual way.
pub(super) async fn prefetch_batch(
    parts: &EngineParts,
    store: &Store,
    claims: Vec<postio_sync::backfill::Claim>,
) -> Batch {
    let Some(first) = claims.first() else {
        return (claims, None);
    };
    let cancel = first.cancel.clone();
    let requests: Vec<_> = claims.iter().map(|claim| claim.request.clone()).collect();
    let prefetched = match store.connect_background().await {
        Ok(connection) => {
            // Background only if every claim is; one the user or an arrival waits on lifts the
            // whole command.
            let quiet = claims
                .iter()
                .all(|claim| claim.priority == backfill::Priority::Background)
                .then(|| background_backend(parts));
            let cache = backfill::prefetch_text_sections(
                &connection,
                quiet.as_deref().unwrap_or(parts.backend.as_ref()),
                &requests,
                &cancel,
            )
            .await;
            if !cache.is_empty() {
                tracing::debug!(sections = cache.len(), "fetched a batch of text sections");
            }
            Some(Rc::new(RefCell::new(cache)))
        }
        Err(error) => {
            tracing::debug!(%error, "no connection to prefetch with");
            None
        }
    };
    (claims, prefetched)
}

pub(super) const BODY_WINDOW: usize = 2;

/// Separate so several run on one `FuturesUnordered`; everything touching `State` happens in the
/// drain loop.
pub(super) async fn fetch_one_body(
    parts: &EngineParts,
    store: &Store,
    inline_cap: Option<u64>,
    prefetched: Option<Rc<RefCell<postio_sync::backfill::Prefetched>>>,
    claim: postio_sync::backfill::Claim,
) -> Settled {
    let settled = |result| Settled {
        message: claim.request.message,
        mailbox: claim.request.mailbox,
        sections: claim.request.want.sections(),
        result,
    };
    // A body queued behind the write gate when shutdown fired has not started and may already be in
    // the
    // prefetch, so nothing below would hear the token.
    if claim.cancel.is_cancelled() {
        return settled(Err(SyncError::Backend(BackendError::Cancelled)));
    }
    let connection = match store.connect_background().await {
        Ok(connection) => connection,
        // Reported settled: a claim nobody finishes is a queue that never drains.
        Err(error) => {
            return settled(Ok(Outcome::Failed {
                reason: error.to_string(),
            }));
        }
    };
    // Lifted out before the fetch with the borrow dropped: the window's fetches share one cache, so
    // a
    // borrow held across the await would panic only under load.
    let mut mine = prefetched.map(|cache| cache.borrow_mut().split_for(&claim.request.remote_id));
    let quiet =
        (claim.priority == backfill::Priority::Background).then(|| background_backend(parts));
    let result = backfill::fetch_body(
        &connection,
        &parts.blobs,
        quiet.as_deref().unwrap_or(parts.backend.as_ref()),
        &claim.request,
        inline_cap,
        mine.as_mut(),
        &claim.cancel,
    )
    .await;
    settled(result)
}

pub(super) struct Settled {
    message: MessageId,
    mailbox: MailboxId,
    sections: Sections,
    result: Result<Outcome, SyncError>,
}

/// Pushed after every settled body, throttled like `StatusTracker` (250 ms floor): per-body events
/// crowded
/// out the engine's own work. Never dropped: the update that finishes the work, and the first after
/// the
/// queue was empty (seeding, when the denominator becomes known). `now` is a parameter so tests
/// need no sleep (#316).
pub(super) async fn announce_backfill(
    parts: &EngineParts,
    state: &mut State,
    now: std::time::Instant,
) {
    let (done, total, drained) = backfill_snapshot(state);

    let opening = state.backfill_announced.is_none();
    let due = state
        .backfill_announced
        .is_none_or(|last| now.duration_since(last) >= BACKFILL_ANNOUNCE_INTERVAL);

    if !(drained || opening || due) {
        return;
    }
    emit_backfill_progress(parts, state, done, total, drained, now).await;
}

pub(super) const BACKFILL_ANNOUNCE_INTERVAL: std::time::Duration =
    std::time::Duration::from_millis(250);

/// Never throttled: the reading pane's own open must be reported whatever the 250 ms window says
/// (#316).
pub(super) async fn announce_backfill_now(
    parts: &EngineParts,
    state: &mut State,
    now: std::time::Instant,
) {
    let (done, total, drained) = backfill_snapshot(state);
    emit_backfill_progress(parts, state, done, total, drained, now).await;
}

pub(super) fn backfill_snapshot(state: &State) -> (usize, usize, bool) {
    let progress = state.backfill.progress();
    let done = progress.settled();
    let total = done + progress.pending + progress.in_flight;
    let drained = progress.pending == 0 && progress.in_flight == 0;
    (done, total, drained)
}

pub(super) async fn emit_backfill_progress(
    parts: &EngineParts,
    state: &mut State,
    done: usize,
    total: usize,
    drained: bool,
    now: std::time::Instant,
) {
    // Called every 250 ms during a backfill; the footprint (a checkout and two reads) is recomputed
    // only when the queue opens or drains (#1508).
    if state.footprint.is_none() || drained {
        state.footprint = measure(parts).await;
    }
    // Forget the clock once drained, so the next backfill's first report is prompt.
    state.backfill_announced = if drained { None } else { Some(now) };

    parts.events.emit(Event::BackfillProgress {
        account: parts.account,
        done: done as u32,
        total: total as u32,
        footprint: state.footprint,
    });
}

/// Never fatal: without byte totals the status line falls back to message counts.
pub(super) async fn measure(parts: &EngineParts) -> Option<MailFootprint> {
    let connection = parts.database.connect().await.ok()?;
    let footprint = MessageRepository::new(&connection)
        .footprint(parts.account)
        .await
        .ok()?;
    Some(MailFootprint {
        total_bytes: footprint.total_bytes,
        attachment_bytes: footprint.attachment_bytes,
        local_bytes: footprint.local_bytes,
        complete: footprint.complete,
    })
}

/// `None` when nothing is to fetch or something outranks it. A wave lasts as long as its largest
/// folder, so
/// without this no body is fetched and nothing watches for mail for the hour an archive takes.
pub(super) async fn claim_bodies_for_the_wave(
    parts: &EngineParts,
    store: &Store,
    state: &mut State,
    inbox: &async_channel::Receiver<Job>,
    active: &[MailboxId],
) -> Option<Vec<postio_sync::backfill::Claim>> {
    if !nothing_asked(inbox)
        || !state.supervisor.link().is_online()
        || has_queued_work(parts, store).await
        // INBOX's headers come before anyone's bodies: a body fetch shares the wire and the store
        // writer with the header pass.
        || inbox_pass_pending(state, active)
    {
        return None;
    }
    // While INBOX's page is the only thing queued, finish it and nothing past: a top-up would seed
    // INBOX's next page and the other folders would wait.
    if state.backfill.is_idle()
        && !state.inbox_page_pending
        && top_up_backfill(parts, store, state).await == 0
    {
        return None;
    }
    let claims = state.backfill.next_batch();
    (!claims.is_empty()).then_some(claims)
}

pub(super) fn background_backend(parts: &EngineParts) -> Arc<dyn MailBackend> {
    parts
        .backend
        .for_background()
        .unwrap_or_else(|| Arc::clone(&parts.backend))
}

pub(super) async fn fetch_bodies(
    parts: &EngineParts,
    store: &Store,
    inline_cap: Option<u64>,
    claims: Vec<postio_sync::backfill::Claim>,
    inbox: &async_channel::Receiver<Job>,
) -> Fetched {
    let mut fetched = Fetched::default();
    if claims.is_empty() {
        return fetched;
    }
    let (claims, prefetched) = prefetch_watched(parts, store, inbox, claims).await;
    let cancel = claims.first().map(|claim| claim.cancel.clone());
    let mut waiting: std::collections::VecDeque<_> = claims.into();
    let mut running = FuturesUnordered::new();
    let mut cancelled = false;
    loop {
        // A job arriving mid-batch waits only for bodies on the wire; what has not started goes
        // back.
        while running.len() < BODIES_BESIDE_A_WAVE && nothing_asked(inbox) {
            let Some(claim) = waiting.pop_front() else {
                break;
            };
            running.push(fetch_one_body(
                parts,
                store,
                inline_cap,
                prefetched.clone(),
                claim,
            ));
        }
        // Shutdown must not wait for bodies on the wire: they unwind on the token, unfetched ones
        // stay
        // `body_state <> 'full'`, and a write already started finishes.
        let settled = tokio::select! {
            biased;
            next = running.next() => next,
            () = wait_for_close(inbox), if !cancelled => {
                if let Some(cancel) = &cancel {
                    cancel.cancel();
                }
                cancelled = true;
                continue;
            }
        };
        let Some(settled) = settled else {
            break;
        };
        fetched.results.push(settled);
    }
    fetched.unstarted = waiting.into();
    fetched
}

#[derive(Default)]
pub(super) struct Fetched {
    results: Vec<Settled>,
    unstarted: Vec<postio_sync::backfill::Claim>,
}

pub(super) async fn settle_bodies(parts: &EngineParts, state: &mut State, fetched: Fetched) {
    for claim in fetched.unstarted {
        state.backfill.release(claim);
    }
    for settled in fetched.results {
        settle_body(
            parts,
            state,
            settled.message,
            settled.mailbox,
            settled.sections,
            settled.result,
        )
        .await;
    }
}

/// An error is not necessarily about the message: a dropped link, timeout or cancel is
/// `Outcome::Interrupted`,
/// retried after a backoff (#1985). A moved `UIDVALIDITY` queues the resync that rebuilds the UIDs.
pub(super) async fn settle_body(
    parts: &EngineParts,
    state: &mut State,
    message: MessageId,
    mailbox: MailboxId,
    sections: Sections,
    result: Result<Outcome, SyncError>,
) {
    let outcome = result.unwrap_or_else(|error| {
        if let SyncError::Backend(backend) = &error {
            let moved = state.supervisor.observe(backend, jiff::Timestamp::now());
            announce_link(parts, state, moved);
            if backend.requires_full_resync() && !state.to_sync.contains(&mailbox) {
                tracing::debug!(
                    mailbox = mailbox.get(),
                    "a body fetch found the mailbox renumbered; queueing its resync"
                );
                state.to_sync.push_back(mailbox);
            }
        }
        Outcome::Interrupted {
            reason: error.to_string(),
        }
    });
    // The row was drawn before its body came; nothing else makes a list read the code.
    if matches!(
        outcome,
        Outcome::Stored {
            code_changed: true,
            ..
        }
    ) {
        parts.events.emit(Event::MessagesChanged {
            account: parts.account,
            messages: vec![message],
        });
    }
    // Named by section, so a wait for one part hears its own (#1996, #1690).
    if matches!(outcome, Outcome::Stored { .. }) {
        parts.events.emit(Event::BodyLoaded {
            account: parts.account,
            message,
            sections: sections.clone(),
        });
    }
    // A refusal changes the open message's plate (#1918); an interruption tells the host the ask is
    // over, so opening again asks again (#1985).
    if matches!(
        outcome,
        Outcome::Failed { .. } | Outcome::Interrupted { .. }
    ) {
        parts.events.emit(Event::BodyFailed {
            account: parts.account,
            message,
            sections,
        });
    }
    state.backfill.finished(message, outcome);
    announce_backfill(parts, state, std::time::Instant::now()).await;
}
