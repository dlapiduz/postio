//! The store's upkeep: passes that catch the store up with itself, and the storage ceiling.
//! Nothing here is waited on or reaches the network.

use postio_session::Wiring;

static DEFERRED_RESUME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Every body reaches the search index through the indexer and nothing else
/// (`postio_session::spawn_body_indexer`), so a store with no account or network still becomes
/// searchable.
pub fn spawn_idle_passes(wiring: &Wiring) {
    spawn_idle_passes_core(wiring);
    empty_junk_and_trash(wiring);
    remind(wiring);
}

#[cfg(feature = "test-support")]
pub(crate) fn spawn_idle_passes_notifying(
    wiring: &Wiring,
    auto_empty_passes: tokio::sync::watch::Sender<u64>,
) {
    spawn_idle_passes_core(wiring);
    empty_junk_and_trash_with(wiring, Some(auto_empty_passes));
    remind(wiring);
}

fn spawn_idle_passes_core(wiring: &Wiring) {
    postio_session::spawn_body_indexer(
        wiring.database.clone(),
        wiring.events.subscribe("indexer"),
        &wiring.runtime,
    );
    // Only what is already on disk, never a fetch.
    postio_session::spawn_attachment_indexer(
        wiring.database.clone(),
        wiring.blobs.clone(),
        wiring.events.subscribe("attachment-indexer"),
        &wiring.runtime,
        None,
    );
    postio_session::signature::spawn_signature_checker(
        wiring.database.clone(),
        wiring.blobs.clone(),
        wiring.events.subscribe("signature-checker"),
        &wiring.runtime,
    );
    postio_session::signature::read_anchors_with(|| crate::anchors::system().certificates);
    if wiring.gnupg_keyring {
        let (database, blobs) = (wiring.database.clone(), wiring.blobs.clone());
        wiring.runtime.spawn(async move {
            let home = crate::gnupg::home_of_this_user();
            if let Err(error) = crate::gnupg::sync(&database, &blobs, home.as_deref(), true).await {
                tracing::warn!(%error, "the GnuPG keyring could not be read: {error}");
            }
        });
    }
    repair_cached_mail(wiring);
    catch_up_the_header_index(wiring);
    build_contacts(wiring);
    reclaim_disk(wiring);
    expire_validation_codes(wiring);
    resume_deferred_filing(wiring);
}

const PLAN_AHEAD: jiff::SignedDuration = jiff::SignedDuration::from_hours(24 * 2);
const WAKE_AT_LEAST_EVERY: std::time::Duration = std::time::Duration::from_secs(60 * 60);

pub fn remind(wiring: &Wiring) {
    let database = wiring.database.clone();
    let events = wiring.events.clone();
    let Some(changed) = wiring.events.subscribe("reminders") else {
        return;
    };
    wiring.runtime.spawn(async move {
        let started = jiff::Timestamp::now();
        loop {
            let now = jiff::Timestamp::now();
            if let Err(error) =
                postio_session::reminders::plan_reminders(&database, now, now + PLAN_AHEAD).await
            {
                tracing::warn!(%error, "could not plan reminders");
            }
            match postio_session::reminders::due_notices(&database, now, started).await {
                Ok(notices) => {
                    for notice in notices {
                        events.emit(postio_core::Event::ReminderDue {
                            event: notice.reminder.event,
                            title: notice.reminder.title,
                            starts: notice.reminder.occurrence,
                            due: notice.reminder.due,
                            missed: notice.missed,
                        });
                    }
                }
                Err(error) => tracing::warn!(%error, "could not read due reminders"),
            }
            let next = postio_session::reminders::next_due(&database)
                .await
                .ok()
                .flatten()
                .and_then(|at| std::time::Duration::try_from(at - jiff::Timestamp::now()).ok())
                .map_or(WAKE_AT_LEAST_EVERY, |wait| wait.min(WAKE_AT_LEAST_EVERY));
            tokio::select! {
                () = tokio::time::sleep(next) => {}
                event = changed.next() => if event.is_none() {
                    return;
                },
            }
        }
    });
}

/// The setting counts days, so hours are plenty.
const AUTO_EMPTY_EVERY: std::time::Duration = std::time::Duration::from_secs(6 * 60 * 60);

/// Off by default, and then no task starts. Queues like any delete, so the drainer tells the server
/// (#1932).
pub fn empty_junk_and_trash(wiring: &Wiring) {
    empty_junk_and_trash_with(wiring, None);
}

fn empty_junk_and_trash_with(wiring: &Wiring, done: Option<tokio::sync::watch::Sender<u64>>) {
    let policy = wiring.auto_empty;
    if !policy.is_on() {
        if let Some(done) = done {
            done.send_modify(|n| *n += 1);
        }
        return;
    }
    let database = wiring.database.clone();
    wiring.runtime.spawn(async move {
        loop {
            match postio_session::auto_empty::run(&database, policy, jiff::Timestamp::now()).await {
                Ok(report) if report.purged > 0 => {
                    tracing::info!(
                        purged = report.purged,
                        more = report.more,
                        "emptied Junk and Trash"
                    );
                }
                Ok(_) => {}
                Err(error) => tracing::warn!(%error, "could not empty Junk and Trash"),
            }
            if let Some(done) = &done {
                done.send_modify(|n| *n += 1);
            }
            tokio::time::sleep(AUTO_EMPTY_EVERY).await;
        }
    });
}

const VALIDATION_EXPIRY_EVERY: std::time::Duration = std::time::Duration::from_secs(60);

/// Codes expire to Trash, independently of the six-hour auto-empty policy.
pub fn expire_validation_codes(wiring: &Wiring) {
    let database = wiring.database.clone();
    wiring.runtime.spawn(async move {
        loop {
            match postio_session::validation_expiry::run(&database, jiff::Timestamp::now()).await {
                Ok(report) if report.moved > 0 => {
                    tracing::info!(
                        moved = report.moved,
                        more = report.more,
                        "validation codes expired to Trash"
                    );
                }
                Ok(_) => {}
                Err(error) => tracing::warn!(%error, "could not expire validation codes"),
            }
            tokio::time::sleep(VALIDATION_EXPIRY_EVERY).await;
        }
    });
}

/// A body check can turn an arrival that was held for filing into ordinary inbox mail. Retry when
/// bodies land and on the same one-minute cadence as expiry, so a missed event still settles.
pub fn resume_deferred_filing(wiring: &Wiring) {
    let database = wiring.database.clone();
    let filing = wiring.filing.clone();
    let events = wiring.events.clone();
    let changed = wiring.events.subscribe("filing-resume");
    wiring.runtime.spawn(async move {
        let mut changed = changed;
        loop {
            resume_deferred(&database, &filing, &events).await;
            let Some(stream) = changed.as_mut() else {
                return;
            };
            loop {
                tokio::select! {
                    () = tokio::time::sleep(VALIDATION_EXPIRY_EVERY) => break,
                    event = stream.next() => match event {
                        None => return,
                        Some(postio_core::Event::BodyLoaded { .. })
                        | Some(postio_core::Event::BodyFailed { .. }) => break,
                        Some(_) => {}
                    },
                }
            }
        }
    });
}

pub async fn resume_deferred(
    database: &postio_storage::Store,
    filing: &postio_runtime::FilingSlot,
    events: &postio_core::bridge::EventSink,
) {
    let Some(pass) = filing.get() else {
        return;
    };
    let _serial = DEFERRED_RESUME.lock().await;
    match postio_session::focus::resume_deferred_filings(database, pass.as_ref(), 500).await {
        Ok((_, effects)) => announce_resumed(events, &effects),
        Err(error) => tracing::warn!(%error, "could not resume deferred filing"),
    }
}

/// The arrival's announcement was suppressed while it was deferred. A resumed arrival that is
/// still in the inbox is ordinary new mail now; filtered ones have their own list events.
pub fn announce_resumed(
    events: &postio_core::bridge::EventSink,
    effects: &postio_sync::FilingEffects,
) {
    let mut arrived: std::collections::BTreeMap<
        (postio_model::AccountId, postio_model::MailboxId),
        Vec<postio_model::MessageId>,
    > = std::collections::BTreeMap::new();
    for (account, mailbox, message) in &effects.stayed_in_inbox {
        arrived
            .entry((*account, *mailbox))
            .or_default()
            .push(*message);
    }
    for ((account, mailbox), messages) in arrived {
        events.emit(postio_core::Event::NewMail {
            account,
            mailbox,
            messages,
        });
    }
    for account in &effects.accounts {
        events.emit(postio_core::Event::MessagesChanged {
            account: *account,
            messages: Vec::new(),
        });
    }
}

/// Lowering it evicts without a restart (#929).
pub fn enforce_ceiling(wiring: &Wiring, max_bytes: Option<u64>) {
    enforce_ceiling_with(wiring, max_bytes, None);
}

#[cfg(feature = "test-support")]
pub(crate) fn enforce_ceiling_notifying(
    wiring: &Wiring,
    max_bytes: Option<u64>,
    done: tokio::sync::watch::Sender<u64>,
) {
    enforce_ceiling_with(wiring, max_bytes, Some(done));
}

fn enforce_ceiling_with(
    wiring: &Wiring,
    max_bytes: Option<u64>,
    done: Option<tokio::sync::watch::Sender<u64>>,
) {
    let database = wiring.database.clone();
    let blobs = wiring.blobs.clone();
    wiring.runtime.spawn(async move {
        if let Err(error) =
            postio_session::enforce_storage_ceiling(&database, &blobs, max_bytes).await
        {
            tracing::warn!(%error, "could not bring the store under its new ceiling");
        }
        if let Some(done) = done {
            done.send_modify(|n| *n += 1);
        }
    });
}

fn repair_cached_mail(wiring: &Wiring) {
    let (database, blobs) = (wiring.database.clone(), wiring.blobs.clone());
    let events = wiring.events.clone();
    wiring.runtime.spawn(async move {
        match postio_session::reading::repair_empty_bodies(&database, &blobs, &events).await {
            Ok(repaired) if repaired > 0 => {
                tracing::info!(repaired, "restored or requeued missing message bodies")
            }
            Err(error) => tracing::warn!(%error, "could not repair missing message bodies"),
            Ok(_) => {}
        }
        if let Err(error) = postio_session::repair_header_blocks(&database, &blobs).await {
            // Recoverable: `header:` is a little less complete until the next start.
            tracing::warn!(%error, "could not rebuild the stored header blocks");
        }
    });
}

/// `header:` matches `message_headers`, derived from `messages.body_headers` (ADR 0025 Q2), so
/// existing stores have blocks with no rows.
/// Runs after `repair_cached_mail`, which writes the blocks this one reads; both are
/// spawned, so the order is a head start, not a guarantee.
/// `spawn_blocking`, once per start; later passes cost one query that finds nothing.
pub fn catch_up_the_header_index(wiring: &Wiring) {
    let database = wiring.database.clone();
    wiring.runtime.spawn(async move {
        if let Err(error) = postio_session::index_local_headers(&database).await {
            tracing::warn!(%error, "could not index the header blocks already on disk");
        }
    });
}

/// Resumable: an address with a person is not in the walk, so a pass cut off by quitting leaves the
/// rest for the next start.
/// One short transaction per batch, with a pause so sync can write.
pub fn build_contacts(wiring: &Wiring) {
    let database = wiring.database.clone();
    wiring.runtime.spawn(async move {
        if let Err(error) = crate::contacts::catch_up(&database, 500, |_| {}).await {
            tracing::warn!(%error, "could not build contacts from the mail already here");
        }
        if let Err(error) = crate::contacts::detect_kinds(&database, 200).await {
            tracing::warn!(%error, "could not sort contacts by kind");
        }
        if let Err(error) = crate::contacts::save_people_written_to(&database).await {
            tracing::warn!(%error, "could not save the people written to");
        }
    });
}

/// `BLOB_GRACE_PERIOD`, never `Duration::ZERO`: a blob is written before the row that references it
/// commits, so a healthy blob inside that window looks like an orphan. The cheap debris purge runs
/// inline; the whole-tree garbage collection goes on a worker. `evict_to_fit` runs last, so it
/// never evicts a blob that an orphan of the same size could replace for free (#862). Once per
/// start.
pub fn reclaim_disk(wiring: &Wiring) {
    let (database, blobs) = (wiring.database.clone(), wiring.blobs.clone());
    let ceiling = wiring.storage_ceiling;
    wiring.runtime.spawn(async move {
        if let Err(error) = postio_session::purge_fetch_debris(&blobs) {
            tracing::warn!(%error, "could not remove debris from unfinished fetches");
        }
        // Dragged-out mail is full plaintext outside the blob store (#278); the grace period is the
        // guard, not a tuning knob.
        match postio_session::reclaim_drag_exports(
            &postio_session::paths::export_dir(),
            postio_session::DRAG_EXPORT_GRACE_PERIOD,
        ) {
            Ok(0) => {}
            Ok(removed) => tracing::debug!(removed, "reclaimed dragged-out exports"),
            Err(error) => tracing::warn!(%error, "could not reclaim dragged-out exports"),
        }
        if let Err(error) = postio_session::reclaim_orphaned_blobs(
            &database,
            &blobs,
            postio_session::BLOB_GRACE_PERIOD,
        )
        .await
        {
            // Recoverable: the next start tries again.
            tracing::warn!(%error, "could not reclaim blobs nothing references");
        }
        match postio_session::prune_settled_operations(
            &database,
            postio_session::OPERATION_RETENTION,
            jiff::Timestamp::now(),
        )
        .await
        {
            Ok(0) => {}
            Ok(removed) => tracing::debug!(removed, "pruned settled operations"),
            Err(error) => tracing::warn!(%error, "could not prune settled operations: {error}"),
        }
        // Last, and only with a ceiling set: this sweep costs a refetch, so it takes what the free
        // sweeps left.
        if let Err(error) =
            postio_session::enforce_storage_ceiling(&database, &blobs, ceiling).await
        {
            tracing::warn!(%error, "could not bring the store under its ceiling");
        }
        // A full `VACUUM` rewrites the whole database and blocks every writer (about 25 MiB/s), so
        // it is decided, not stepped:
        // `is_worth_reclaiming` says no unless the holes are large and a real share of the file
        // (see `Store::reclaim_free_pages`).
        // Here, off the startup path and every interaction.
        match database.is_worth_reclaiming().await {
            Ok(true) => match database.reclaim_free_pages().await {
                Ok(bytes) => tracing::info!(bytes, "reclaimed free database pages"),
                Err(error) => tracing::warn!(%error, "could not reclaim free pages: {error}"),
            },
            Ok(false) => {}
            Err(error) => {
                tracing::warn!(%error, "could not ask the store about free pages: {error}");
            }
        }
        // `wal_checkpoint(TRUNCATE)` reclaims the write-ahead log (#1175); here, off the startup
        // path and every interaction.
        match database.truncate_log().await {
            Ok(0) => {}
            Ok(bytes) => tracing::info!(bytes, "truncated the write-ahead log"),
            Err(error) => tracing::warn!(%error, "could not truncate the log"),
        }
    });
}
