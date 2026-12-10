//! Server capability discovery, folder queueing, and IDLE/poll watching.

use super::*;

pub(super) const WATCH_FLOOR: Duration = Duration::from_millis(50);

/// The inbox gets the dedicated connection; everything else is checked on an interval over the
/// shared one.
#[tracing::instrument(skip_all)]
pub(super) async fn start_watching(parts: &EngineParts, store: &Store, state: &mut State) {
    let capabilities = match parts.backend.capabilities().await {
        Ok(capabilities) => capabilities,
        Err(error) => {
            tracing::warn!(%error, "cannot read the server's capabilities; not watching");
            return;
        }
    };
    // Names only: a server's capability list is public, not the user's data.
    tracing::debug!(
        capabilities = ?capabilities.names(),
        incremental = capabilities.supports_incremental_sync(),
        "server capabilities"
    );
    let mut watcher = Watcher::new(parts.watch, &capabilities);

    let Ok(connection) = store.connect_background().await else {
        tracing::warn!("no connection to read folders with; not watching");
        return;
    };
    let mailboxes = match MailboxRepository::new(&connection)
        .list_for_account(parts.account)
        .await
    {
        Ok(mailboxes) => mailboxes,
        Err(error) => {
            tracing::error!(%error, "cannot read the account's folders; not watching: {error}");
            return;
        }
    };
    let mut watching = 0;
    for mailbox in mailboxes.into_iter().filter(|mailbox| mailbox.selectable) {
        watching += 1;
        let attention = if mailbox.role == postio_model::MailboxRole::Inbox {
            Attention::Push
        } else {
            Attention::Poll
        };
        watcher.watch(mailbox.id, mailbox.path.clone(), attention);
    }
    tracing::info!(watching, "watching for new mail");
    state.watcher = Some(watcher);
}

pub(super) async fn keep_watch(
    parts: &EngineParts,
    store: &Store,
    state: &mut State,
    inbox: &async_channel::Receiver<Job>,
    downloading: bool,
) {
    if !state.supervisor.link().is_online() {
        // Nothing to watch over: wait. Logged at debug because a `Blocked` link never retries on
        // its
        // own, and silence looks like a hang.
        tracing::debug!(
            link = %postio_model::address::redact_addresses(&format!("{:?}", state.supervisor.link())),
            "not connected; nothing to watch"
        );
        // Not past a backoff's due time, or a body asked for meanwhile is told the link is down
        // (#1985).
        let wait = match state.supervisor.link() {
            postio_sync::Link::Waiting { retry_at, .. } => {
                std::time::Duration::try_from(*retry_at - jiff::Timestamp::now())
                    .unwrap_or(Duration::ZERO)
                    .min(POLL_INTERVAL)
            }
            _ => POLL_INTERVAL,
        };
        let wait = until_woken(state).map_or(wait, |woken| wait.min(woken));
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            _ = interruption(parts, store, inbox) => {}
        }
        return;
    }
    if state.watcher.is_none() {
        let wait = until_woken(state).map_or(POLL_INTERVAL, |woken| POLL_INTERVAL.min(woken));
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            _ = interruption(parts, store, inbox) => {}
        }
        return;
    }
    let woken = until_woken(state);
    let Some(watcher) = state.watcher.as_mut() else {
        return;
    };

    let now = jiff::Timestamp::now();
    // Push first, unless a download is in progress: an `IDLE` is held for minutes and the backfill
    // does
    // not wake `interruption`, so a one-round-trip `STATUS` is used instead.
    let step = match watcher.next_push(now) {
        Watch::Wait { .. } => watcher.next_poll(now),
        step => step,
    };
    // During a download keep the same mailbox but change the step's shape: `next_poll` never offers
    // the
    // pushed mailbox (the inbox), so asking it would stop the inbox being watched at all.
    let step = match (downloading, step) {
        (true, Watch::Idle { mailbox, path, .. }) => Watch::Poll { mailbox, path },
        (true, Watch::Wait { .. }) => return,
        (_, step) => step,
    };

    let watched = step_mailbox(&step);
    let wake = match step {
        Watch::Idle {
            mailbox,
            path,
            timeout,
            cancel,
        } => {
            // Run to completion: an interruption fires the token and waits; dropping returns a
            // session
            // still inside `IDLE` and the next checkout hangs (#755).
            let command = parts.backend.idle(&path, timeout, &cancel);
            tokio::pin!(command);
            let result = tokio::select! {
                biased;
                result = &mut command => result,
                () = interruption(parts, store, inbox) => {
                    cancel.cancel();
                    command.await
                }
            };
            match result {
                Ok(events) => watcher.woke(mailbox, &events, jiff::Timestamp::now()),
                Err(error) => {
                    watcher.failed(mailbox, jiff::Timestamp::now());
                    let moved = state.supervisor.observe(&error, jiff::Timestamp::now());
                    announce_link(parts, state, moved);
                    return;
                }
            }
        }
        // An interruption waits out a `STATUS` rather than dropping a half-read reply into the
        // store.
        Watch::Poll { mailbox, path } => match parts.backend.status(&path).await {
            Ok(status) => watcher.observed(mailbox, &status, jiff::Timestamp::now()),
            Err(error) => {
                watcher.failed(mailbox, jiff::Timestamp::now());
                let moved = state.supervisor.observe(&error, jiff::Timestamp::now());
                announce_link(parts, state, moved);
                return;
            }
        },
        Watch::Wait { until } => {
            let delay = until
                .map(|at| {
                    std::time::Duration::try_from(at - jiff::Timestamp::now()).unwrap_or_default()
                })
                .unwrap_or(POLL_INTERVAL);
            let delay = delay.clamp(WATCH_FLOOR, POLL_INTERVAL);
            let delay = woken.map_or(delay, |woken| delay.min(woken));
            tokio::select! {
                _ = tokio::time::sleep(delay) => {}
                _ = interruption(parts, store, inbox) => {}
            }
            return;
        }
    };

    if let (Wake::Changed, Some(mailbox)) = (wake, watched) {
        // The events say only that the mailbox moved, not what, so pull.
        if !state.to_sync.contains(&mailbox) {
            state.to_sync.push_back(mailbox);
        }
    }
}

pub(super) fn step_mailbox(step: &Watch) -> Option<MailboxId> {
    match step {
        Watch::Idle { mailbox, .. } | Watch::Poll { mailbox, .. } => Some(*mailbox),
        _ => None,
    }
}

/// Runs on every reconnection: folders change under other clients, and a new account's local table
/// is empty.
/// A failure is reported and not fatal.
pub(super) async fn discover(parts: &EngineParts, store: &Store) {
    let connection = match store.connect_background().await {
        Ok(connection) => connection,
        Err(error) => {
            parts.events.emit(Event::Error {
                message: error.to_string(),
                account: Some(parts.account),
            });
            return;
        }
    };

    match discover::discover(
        &connection,
        parts.backend.as_ref(),
        parts.account,
        &parts.mailbox_roles,
    )
    .await
    {
        Ok(report) => {
            if report.changed() {
                parts.events.emit(Event::MailboxesChanged {
                    account: parts.account,
                });
            }
        }
        Err(error) => {
            parts.events.emit(Event::Error {
                message: error.to_string(),
                account: Some(parts.account),
            });
        }
    }
}

/// INBOX first by `sync_priority`: a large Archive queued ahead left an empty inbox for as long as
/// it took.
pub(super) async fn queue_every_mailbox(parts: &EngineParts, store: &Store, state: &mut State) {
    let Ok(connection) = store.connect_background().await else {
        tracing::warn!("no connection to read folders with; syncing nothing this pass");
        return;
    };
    let mut mailboxes = match MailboxRepository::new(&connection)
        .list_for_account(parts.account)
        .await
    {
        Ok(mailboxes) => mailboxes,
        Err(error) => {
            tracing::error!(%error, "cannot read the account's folders; syncing nothing: {error}");
            return;
        }
    };
    mailboxes.sort_by_key(|mailbox| postio_sync::order::sync_priority(mailbox.role));
    state.inbox_ids = mailboxes
        .iter()
        .filter(|mailbox| mailbox.role == postio_model::MailboxRole::Inbox)
        .map(|mailbox| mailbox.id)
        .collect();
    state.to_sync.clear();
    state.to_sync.extend(
        mailboxes
            .iter()
            .filter(|mailbox| mailbox.selectable)
            .map(|mailbox| mailbox.id),
    );
    // A failed folder that is no longer one to sync will never have the pass that clears its mark.
    let gone: Vec<MailboxId> = state
        .failing
        .iter()
        .filter(|mailbox| !state.to_sync.contains(mailbox))
        .copied()
        .collect();
    for mailbox in gone {
        state.failing.remove(&mailbox);
        parts.events.emit(Event::MailboxSyncChanged {
            account: parts.account,
            mailbox,
            failure: None,
        });
    }
    // Answers "connected and nothing happened": zero here means `discover` has not filled the local
    // table or found nothing.
    tracing::info!(
        known = mailboxes.len(),
        queued = state.to_sync.len(),
        "folders known locally, queued for sync"
    );
    if mailboxes.is_empty() {
        tracing::warn!(
            "no folders are known locally, so there is nothing to sync; either \
             discovery has not run yet or the server listed none"
        );
    }
}
