//! Drains the mutation queue against a server that may have moved. Every step ends Applied,
//! Obsolete (mailbox goes in `needs_resync`),
//! Deferred (backoff) or Failed (loud: a silently vanished operation is a message the user cannot
//! find).
//! A vanished message is detected by a `STORE` that updates nothing. Once SMTP accepts a send it is
//! never retried or reported failed.

use postio_account::backend::{
    BackendError, Capabilities, FlagChange, MailBackend, UidMapping, UidSet,
};
use postio_model::ids::CrossAccountMoveId;
use postio_model::{
    AccountId, Flag, FlagSet, Mailbox, MailboxId, MessageId, ModSeq, Operation, OperationId,
    OperationTarget, RemoteId,
};
use postio_storage::BlobStore;
use postio_storage::Connection;
use postio_storage::repository::{MailboxRepository, MessageRepository, OperationQueueRepository};
use std::collections::BTreeSet;
use std::time::Duration;

use crate::coalesce::{Step, coalesce};
use crate::retry::RetryPolicy;
use crate::send::SmtpContext;

pub type Result<T> = std::result::Result<T, SyncError>;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum SyncError {
    #[error(transparent)]
    Storage(#[from] postio_storage::Error),

    #[error(transparent)]
    Backend(#[from] BackendError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedOperation {
    pub rows: Vec<OperationId>,
    pub target: OperationTarget,
    pub op_type: &'static str,
    pub reason: String,
}

impl FailedOperation {
    /// The sentence the person sees: what did not happen, then why (#1487). The bare reason reads
    /// as a fact, not the fate of something they asked for.
    pub fn said(&self) -> String {
        let what = match self.op_type {
            "send" => "Not sent",
            "move" => "Not moved",
            "delete" => "Not deleted",
            "expunge" => "Not expunged",
            "purge" => "Not deleted for good",
            "append" => "Not uploaded",
            "set_flags" | "clear_flags" => "Flags not changed",
            "save_draft" => "Draft not saved",
            "discard_draft" => "Draft not discarded",
            "cross_account_copy" | "cross_account_remove" => "Not moved across accounts",
            "create_mailbox" => "Folder not created",
            "rename_mailbox" => "Folder not renamed",
            "delete_mailbox" => "Folder not deleted",
            other => return format!("{other} failed \u{2014} {}", self.reason),
        };
        format!("{what} \u{2014} {}", self.reason)
    }
}

/// Counted in queue rows, so the numbers add up to what was in the queue when the pass started.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DrainReport {
    pub applied: usize,
    pub coalesced: usize,
    pub obsolete: usize,
    pub deferred: usize,
    pub failed: Vec<FailedOperation>,
    /// Rows that may or may not have happened (#674); kept apart from `failed` because the user is
    /// told differently. See `Outcome::Uncertain`.
    pub uncertain: Vec<FailedOperation>,
    pub needs_resync: Vec<MailboxId>,
    pub thread_arrivals: crate::threaded::ThreadArrivals,
    pub mailboxes_changed: bool,
}

impl DrainReport {
    pub fn settled(&self) -> usize {
        self.applied
            + self.coalesced
            + self.obsolete
            + self
                .failed
                .iter()
                .map(|failed| failed.rows.len())
                .sum::<usize>()
    }

    pub fn is_idle(&self) -> bool {
        self.settled() == 0 && self.deferred == 0
    }
}

#[derive(Debug)]
pub struct Drainer<'a> {
    backend: &'a dyn MailBackend,
    policy: RetryPolicy,
    smtp: Option<SmtpContext<'a>>,
    blobs: Option<&'a BlobStore>,
}

impl<'a> Drainer<'a> {
    /// `Operation::Send` fails outright until `with_smtp` gives it a transport.
    pub fn new(backend: &'a dyn MailBackend) -> Self {
        Self {
            backend,
            policy: RetryPolicy::default(),
            smtp: None,
            blobs: None,
        }
    }

    pub fn with_policy(backend: &'a dyn MailBackend, policy: RetryPolicy) -> Self {
        Self {
            backend,
            policy,
            smtp: None,
            blobs: None,
        }
    }

    pub fn with_smtp(mut self, smtp: SmtpContext<'a>) -> Self {
        self.blobs = Some(smtp.blobs);
        self.smtp = Some(smtp);
        self
    }

    pub fn with_blobs(mut self, blobs: &'a BlobStore) -> Self {
        self.blobs = Some(blobs);
        self
    }

    /// One pass; the caller decides when the next runs.
    pub async fn drain(
        &self,
        connection: &Connection,
        account: AccountId,
        now: jiff::Timestamp,
    ) -> Result<DrainReport> {
        // Before the early return: an account holding only orphaned sends would otherwise take that
        // return every pass and never heal.
        match postio_storage::repository::DraftRepository::new(connection)
            .fail_orphaned_sends(account)
            .await
        {
            Ok(0) => {}
            Ok(healed) => tracing::warn!(
                healed,
                "sends were queued with nothing left to carry them, and are \
                 now marked as not sent"
            ),
            Err(error) => tracing::warn!(%error, "could not reconcile orphaned sends"),
        }

        let queue = OperationQueueRepository::new(connection);
        let batch = queue.pending(account, now).await?;
        if batch.is_empty() {
            return Ok(DrainReport::default());
        }

        let plan = coalesce(&batch);
        tracing::debug!(
            pending = batch.len(),
            steps = plan.steps.len(),
            folded = plan.obsolete.len(),
            "draining the operation queue"
        );
        let mut report = DrainReport {
            coalesced: plan.obsolete.len(),
            ..DrainReport::default()
        };

        restore_cancelled(connection, &batch, &plan).await?;

        // Settled without a round trip; marked done, not deleted, since undo may still look for
        // them.
        for id in &plan.obsolete {
            queue.mark_done(*id, now).await?;
            queue
                .note(*id, "folded into an operation that undid it")
                .await?;
        }

        let capabilities = self.backend.capabilities().await?;
        let mut resync: BTreeSet<i64> = BTreeSet::new();
        let mut threaded = crate::threaded::ThreadArrivals::default();

        // Targets with a step that backed off: what is queued behind it waits for it.
        let mut waiting: Vec<OperationTarget> = Vec::new();
        for step in &plan.steps {
            if waiting.contains(&step.target) {
                continue;
            }
            // One span per operation: op type and row only, never the payload (mailbox ids and blob
            // keys carry nothing of the message).
            let span = tracing::debug_span!(
                "operation",
                op = step.operation.op_type(),
                target = step.target.id()
            );
            // A flag change confirmed against its row is settled in that check's transaction.
            let mut settled_here = false;
            let outcome = async {
                let outcome = self
                    .run(connection, step, &capabilities, &mut resync)
                    .await?;
                Ok::<_, crate::drain::SyncError>(match outcome {
                    Pending::Settled(outcome) => outcome,
                    Pending::Send(op) => {
                        self.mark_in_flight(connection, step, now, &op).await?;
                        let outcome = self
                            .send(connection, &op, &capabilities, &mut resync, &mut threaded)
                            .await;
                        match (&op, outcome) {
                            (
                                ResolvedOp::SetFlags {
                                    path,
                                    ids,
                                    watched: Some(watched),
                                    ..
                                }
                                | ResolvedOp::ClearFlags {
                                    path,
                                    ids,
                                    watched: Some(watched),
                                    ..
                                },
                                Outcome::Applied,
                            ) => {
                                let confirmed = self
                                    .confirm_flags(connection, step, path, ids, *watched, now)
                                    .await?;
                                settled_here = confirmed.is_none();
                                confirmed.unwrap_or(Outcome::Applied)
                            }
                            (_, outcome) => outcome,
                        }
                    }
                })
            };
            let outcome = tracing::Instrument::instrument(outcome, span.clone()).await?;
            if let (Operation::CreateMailbox { mailbox }, Outcome::Applied) =
                (&step.operation, &outcome)
            {
                created(connection, *mailbox).await?;
                report.mailboxes_changed = true;
            }
            if let Operation::RenameMailbox { mailbox, .. } = &step.operation {
                match &outcome {
                    Outcome::Applied => {
                        renamed(connection, *mailbox, Landed::Kept).await?;
                        report.mailboxes_changed = true;
                    }
                    Outcome::Failed { .. } => {
                        renamed(connection, *mailbox, Landed::Refused).await?;
                        report.mailboxes_changed = true;
                    }
                    _ => {}
                }
            }
            let _entered = span.enter();
            tracing::debug!(outcome = ?outcome, "operation settled");
            drop(_entered);
            let applied = matches!(outcome, Outcome::Applied);
            let backs_off = matches!(outcome, Outcome::Retry { .. });
            let failed_before = report.failed.len();
            if settled_here {
                report.applied += step.rows.len();
            } else {
                self.settle(connection, account, step, outcome, now, &mut report)
                    .await?;
            }
            if let Operation::DeleteMailbox { mailbox } = step.operation
                && (applied || report.failed.len() > failed_before)
            {
                settle_delete(connection, mailbox, applied).await?;
                report.mailboxes_changed = true;
            }
            if backs_off && report.failed.len() == failed_before {
                waiting.push(step.target);
            }
        }

        report.needs_resync = resync.into_iter().map(MailboxId::new).collect();
        report.thread_arrivals = threaded;
        Ok(report)
    }

    // A crash on the wire leaves the row `in_flight`, which the coalescer reads as "the server may
    // have it": never cancelled against, or chained with, a later row.
    async fn mark_in_flight(
        &self,
        connection: &Connection,
        step: &Step,
        now: jiff::Timestamp,
        op: &ResolvedOp<'_>,
    ) -> Result<()> {
        if !matches!(
            op,
            ResolvedOp::SetFlags { .. }
                | ResolvedOp::ClearFlags { .. }
                | ResolvedOp::Move { .. }
                | ResolvedOp::Expunge { .. }
                | ResolvedOp::Purge { .. }
        ) {
            return Ok(());
        }
        let queue = OperationQueueRepository::new(connection);
        for id in &step.rows {
            if_still_queued(queue.mark_in_flight(*id, now).await)?;
        }
        Ok(())
    }

    // A pass that wrote the row while this STORE was answered merged the still-open rows over what
    // the server held, perhaps another client's later change, and recorded that change as seen, so
    // nothing would fetch it again (docs/models/Resync.tla). `None` once the rows are settled.
    async fn confirm_flags(
        &self,
        connection: &Connection,
        step: &Step,
        path: &str,
        ids: &[RemoteId],
        watched: Watched,
        now: jiff::Timestamp,
    ) -> Result<Option<Outcome>> {
        let [id] = ids else {
            return Ok(Some(Outcome::Applied));
        };
        let Some((_, uid)) = postio_account::backend::identity::wire(id) else {
            return Ok(Some(Outcome::Applied));
        };
        let queue = OperationQueueRepository::new(connection);
        let mut read_at = watched.read_at;
        let mut server = None;
        for _ in 0..CONFIRM_TRIES {
            if queue
                .settle_unless_rewritten(&step.rows, watched.message, read_at, server.as_ref(), now)
                .await?
            {
                return Ok(None);
            }
            let fetched = self
                .backend
                .fetch_headers(
                    path,
                    &UidSet::single(uid),
                    None,
                    &postio_account::cancel::CancelToken::new(),
                )
                .await;
            let current = match fetched {
                Ok(fetched) => fetched.into_iter().find(|message| &message.remote_id == id),
                // Left open, the rows go again; the server and the row then agree.
                Err(error) => {
                    return Ok(Some(Outcome::Retry {
                        reason: format!("the change could not be confirmed: {error}"),
                        after: None,
                    }));
                }
            };
            // Gone from the server: the next pass takes the row away.
            let Some(current) = current else {
                return Ok(Some(Outcome::Applied));
            };
            // Without a MODSEQ nothing can be newer than this answer, so it stands.
            read_at = current.mod_seq.unwrap_or(ModSeq::new(u64::MAX));
            server = Some(current.flags);
        }
        Ok(Some(Outcome::Retry {
            reason: "a sync kept rewriting the message while its change was confirmed".to_owned(),
            after: None,
        }))
    }

    async fn run(
        &self,
        connection: &Connection,
        step: &Step,
        _capabilities: &Capabilities,
        resync: &mut BTreeSet<i64>,
    ) -> Result<Pending<'_>> {
        if let Some(outcome) = self.carry(connection, step).await? {
            return Ok(Pending::Settled(outcome));
        }
        Ok(match self.resolve(connection, step).await? {
            Resolved::Ready(op) => Pending::Send(op),
            Resolved::Obsolete { reason, mailbox } => {
                if let Some(mailbox) = mailbox {
                    resync.insert(mailbox.get());
                }
                Pending::Settled(Outcome::Obsolete { reason })
            }
            Resolved::Later(reason) => Pending::Settled(Outcome::Retry {
                reason,
                after: None,
            }),
            Resolved::Impossible(reason) => Pending::Settled(Outcome::Failed { reason }),
            Resolved::Uncertain(reason) => Pending::Settled(Outcome::Uncertain { reason }),
        })
    }

    async fn send(
        &self,
        connection: &Connection,
        op: &ResolvedOp<'_>,
        capabilities: &Capabilities,
        resync: &mut BTreeSet<i64>,
        threaded: &mut crate::threaded::ThreadArrivals,
    ) -> Outcome {
        let (mailbox, result) = match op {
            ResolvedOp::CrossAccountCopy { saga } => {
                return crate::cross_account::copy(self.backend, self.blobs, connection, *saga)
                    .await;
            }
            ResolvedOp::CrossAccountRemove { saga, ids } => {
                return crate::cross_account::remove(self.backend, connection, *saga, ids).await;
            }
            ResolvedOp::Append { op_type } => {
                return Outcome::Failed {
                    reason: format!(
                        "`{op_type}` needs the blob store, which the drainer does not have yet"
                    ),
                };
            }
            ResolvedOp::Draft(job) => {
                return crate::drafts::run(connection, self.backend, capabilities, resync, job)
                    .await;
            }
            ResolvedOp::Send { job, smtp } => {
                return crate::send::send(connection, self.backend, smtp, resync, threaded, job)
                    .await;
            }
            ResolvedOp::SetFlags {
                mailbox,
                path,
                ids,
                flags,
                ..
            } => (
                *mailbox,
                self.store(path, ids, FlagChange::Add(flags.clone()))
                    .await
                    .map(vanished_if_untouched),
            ),
            ResolvedOp::ClearFlags {
                mailbox,
                path,
                ids,
                flags,
                ..
            } => (
                *mailbox,
                self.store(path, ids, FlagChange::Remove(flags.clone()))
                    .await
                    .map(vanished_if_untouched),
            ),
            ResolvedOp::Move {
                mailbox,
                path,
                destination_mailbox,
                destination,
                ids,
                message,
                head,
            } => (
                *mailbox,
                self.move_and_adopt(
                    connection,
                    path,
                    ids,
                    destination,
                    *destination_mailbox,
                    message.map(|message| (message, *head)),
                )
                .await
                .map(|_mapping| {
                    // An empty mapping is not a vanished message: RFC 4315 §3 lets a server
                    // omit COPYUID, so the new UIDs are unknown (#903).
                    // Applied, and the destination is resynced, since that is where the answer
                    // is.
                    // A mapping does not spare the resync: `move_to` cleared the row's UID, and
                    // only a destination sync restores it (#1978).
                    resync.insert(destination_mailbox.get());
                    Outcome::Applied
                }),
            ),
            ResolvedOp::CreateMailbox { mailbox, path } => (
                *mailbox,
                self.backend
                    .create_mailbox(path)
                    .await
                    .map(|()| Outcome::Applied),
            ),
            ResolvedOp::RenameMailbox { mailbox, from, to } => (
                *mailbox,
                self.backend
                    .rename_mailbox(from, to)
                    .await
                    .map(|()| Outcome::Applied),
            ),
            ResolvedOp::DeleteMailbox { mailbox, path } => {
                (*mailbox, self.delete_if_empty(path).await)
            }
            ResolvedOp::Expunge { mailbox, path } => (
                *mailbox,
                self.backend
                    .expunge(path, None)
                    .await
                    .map(|_| Outcome::Applied),
            ),
            // Mark, then expunge only these: a backend without a targeted expunge leaves it marked,
            // the safe half.
            ResolvedOp::Purge { mailbox, path, ids } => {
                let deleted: FlagSet = std::iter::once(Flag::Deleted).collect();
                let outcome = match self.store(path, ids, FlagChange::Add(deleted)).await {
                    Ok(_) => self
                        .backend
                        .expunge(path, Some(ids))
                        .await
                        .map(|_| Outcome::Applied),
                    Err(error) => Err(error),
                };
                (*mailbox, outcome)
            }
        };

        match result {
            Ok(outcome) => {
                if matches!(outcome, Outcome::Obsolete { .. }) {
                    resync.insert(mailbox.get());
                }
                outcome
            }
            Err(error) => {
                if error.requires_full_resync() {
                    resync.insert(mailbox.get());
                }
                Outcome::from_error(error)
            }
        }
    }

    async fn delete_if_empty(&self, path: &str) -> std::result::Result<Outcome, BackendError> {
        match self.backend.mailbox_message_count(path).await {
            Err(BackendError::NoSuchMailbox { .. }) => Ok(Outcome::Applied),
            Err(error) => Err(error),
            Ok(0) => self
                .backend
                .delete_mailbox(path)
                .await
                .map(|()| Outcome::Applied),
            Ok(_) => Ok(Outcome::Failed {
                reason: "it has mail on the server".to_owned(),
            }),
        }
    }

    /// Runs the server move, then gives the local row the identity from the answer's `COPYUID`
    /// (#1983).
    /// Best effort: a message without a Message-ID cannot be re-attached by a destination sync.
    async fn move_and_adopt(
        &self,
        connection: &Connection,
        path: &str,
        ids: &[RemoteId],
        destination: &str,
        landed: MailboxId,
        message: Option<(MessageId, OperationId)>,
    ) -> std::result::Result<Vec<UidMapping>, BackendError> {
        let mapping = self.backend.move_messages(path, ids, destination).await?;
        if let (Some((message, after)), [landing]) = (message, mapping.as_slice()) {
            let identity = landing.destination_remote_id();
            let adopted = MessageRepository::new(connection)
                .adopt_moved_identity(
                    message,
                    landed,
                    landing.destination,
                    landing.uid_validity,
                    &identity,
                )
                .await;
            match adopted {
                // The person moved it on meanwhile: the next move out of `landed` is the one
                // that needs the copy's identity.
                Ok(false) => {
                    if let Err(error) = OperationQueueRepository::new(connection)
                        .give_source_after(message, after, landed, &identity)
                        .await
                    {
                        tracing::warn!(%error, "could not hand on where the moved message landed");
                    }
                }
                Ok(true) => {}
                Err(error) => {
                    tracing::warn!(%error, "could not record where the moved message landed");
                }
            }
        }
        Ok(mapping)
    }

    async fn store(
        &self,
        path: &str,
        ids: &[RemoteId],
        change: FlagChange,
    ) -> std::result::Result<bool, BackendError> {
        let updates = self.backend.store_flags(path, ids, &change).await?;
        Ok(updates.is_empty())
    }

    /// Fetches attachments a forward carries whose bytes were never downloaded (#1686); `None`
    /// means carry on.
    /// A separate stage because it is the one lookup that talks to the server.
    async fn carry(&self, connection: &Connection, step: &Step) -> Result<Option<Outcome>> {
        let draft = match (&step.operation, step.target) {
            (Operation::Send { draft }, _) => *draft,
            (Operation::SaveDraft { .. }, OperationTarget::Draft(draft)) => draft,
            _ => return Ok(None),
        };
        let Some(blobs) = self.blobs else {
            return Ok(None);
        };
        Ok(
            match crate::carry::fetch_missing(connection, self.backend, blobs, draft).await? {
                crate::carry::Carried::Ready => None,
                crate::carry::Carried::Later(reason) => Some(Outcome::Retry {
                    reason,
                    after: None,
                }),
                crate::carry::Carried::Impossible(reason) => match step.operation {
                    // A failed Drafts copy must not make a draft that is still being written say it
                    // failed; the send meets the same refusal.
                    Operation::SaveDraft { .. } => Some(Outcome::Retry {
                        reason,
                        after: None,
                    }),
                    _ => Some(Outcome::Failed { reason }),
                },
            },
        )
    }

    async fn resolve(&self, connection: &Connection, step: &Step) -> Result<Resolved<'_>> {
        if let Operation::Send { draft } = &step.operation {
            return Ok(
                match crate::send::resolve(connection, self.smtp.as_ref(), *draft).await? {
                    crate::send::ResolvedSend::Ready(job) => match self.smtp.as_ref() {
                        Some(smtp) => Resolved::Ready(ResolvedOp::Send { job, smtp }),
                        None => Resolved::Impossible(
                            "SMTP is not configured for this account".to_owned(),
                        ),
                    },
                    crate::send::ResolvedSend::Obsolete(reason) => Resolved::Obsolete {
                        reason,
                        mailbox: None,
                    },
                    crate::send::ResolvedSend::Impossible(reason) => Resolved::Impossible(reason),
                    crate::send::ResolvedSend::Uncertain(reason) => Resolved::Uncertain(reason),
                },
            );
        }
        if let Some(resolved) = self.resolve_draft(connection, step).await? {
            return Ok(resolved);
        }
        if let Operation::CrossAccountCopy { saga } = &step.operation {
            return Ok(Resolved::Ready(ResolvedOp::CrossAccountCopy {
                saga: *saga,
            }));
        }
        if let Operation::CrossAccountRemove { saga } = &step.operation {
            // A saga phase reads its state from the saga row at `send`, except the source
            // coordinate phase 3 removes by:
            // a snapshot taken before the local write hid the source row, needed because an inverse
            // saga's source has no identity (#940, #531, #289).
            let snapshot = OperationQueueRepository::new(connection)
                .get(step.head())
                .await?
                .and_then(|row| row.source_remote_id);
            return Ok(Resolved::Ready(ResolvedOp::CrossAccountRemove {
                saga: *saga,
                ids: snapshot.into_iter().collect(),
            }));
        }
        if let Operation::DeleteMailbox { mailbox } = &step.operation {
            return Ok(
                match MailboxRepository::new(connection).get(*mailbox).await? {
                    Some(folder) if folder.pending_delete => {
                        Resolved::Ready(ResolvedOp::DeleteMailbox {
                            mailbox: *mailbox,
                            path: folder.path,
                        })
                    }
                    _ => Resolved::Obsolete {
                        reason: "the folder was kept".to_owned(),
                        mailbox: None,
                    },
                },
            );
        }
        if let Operation::CreateMailbox { mailbox } = &step.operation {
            return Ok(
                match MailboxRepository::new(connection).get(*mailbox).await? {
                    Some(folder) if folder.pending_create => {
                        Resolved::Ready(ResolvedOp::CreateMailbox {
                            mailbox: *mailbox,
                            path: folder.path,
                        })
                    }
                    Some(_) => Resolved::Obsolete {
                        reason: "the server already has the folder".to_owned(),
                        mailbox: None,
                    },
                    None => Resolved::Obsolete {
                        reason: "the folder was removed before the server was told".to_owned(),
                        mailbox: None,
                    },
                },
            );
        }
        if let Operation::RenameMailbox { mailbox, .. } = &step.operation {
            return Ok(
                match MailboxRepository::new(connection).get(*mailbox).await? {
                    Some(folder) if folder.pending_create => {
                        Resolved::Later("the folder is not on the server yet".to_owned())
                    }
                    Some(Mailbox {
                        pending_rename: Some(from),
                        path,
                        ..
                    }) => Resolved::Ready(ResolvedOp::RenameMailbox {
                        mailbox: *mailbox,
                        from,
                        to: path,
                    }),
                    Some(_) => Resolved::Obsolete {
                        reason: "the folder has its server name again".to_owned(),
                        mailbox: None,
                    },
                    None => Resolved::Obsolete {
                        reason: "the folder was removed before the server was told".to_owned(),
                        mailbox: None,
                    },
                },
            );
        }
        if matches!(step.operation, Operation::Append { .. }) {
            return Ok(Resolved::Ready(ResolvedOp::Append {
                op_type: step.operation.op_type(),
            }));
        }

        let message = match step.target {
            OperationTarget::Message(id) => MessageRepository::new(connection).get(id).await?,
            _ => None,
        };

        // A flag change queued ahead of a move: the move nulled the live row's coordinates, so use
        // the move row's remembered position or the change is settled obsolete (#2076).
        let left = match (&step.operation, step.target, &message) {
            (
                Operation::SetFlags { .. } | Operation::ClearFlags { .. },
                OperationTarget::Message(id),
                Some(message),
            ) if message.server.remote_id.is_none() => {
                OperationQueueRepository::new(connection)
                    .leaving_after(id, step.head())
                    .await?
            }
            _ => None,
        };

        let mailbox = match &step.operation {
            Operation::Move { from, .. }
            | Operation::Delete { from, .. }
            | Operation::Expunge { mailbox: from }
            | Operation::Purge { mailbox: from } => *from,
            Operation::SetFlags { .. } | Operation::ClearFlags { .. } => match &message {
                Some(message) => left.as_ref().map_or(message.mailbox_id, |(from, _)| *from),
                None => {
                    return Ok(Resolved::Obsolete {
                        reason: "the message is no longer in the local store".to_owned(),
                        mailbox: None,
                    });
                }
            },
            Operation::Append { .. }
            | Operation::Send { .. }
            | Operation::SaveDraft { .. }
            | Operation::DiscardDraft { .. }
            | Operation::CrossAccountCopy { .. }
            | Operation::CrossAccountRemove { .. }
            | Operation::CreateMailbox { .. }
            | Operation::RenameMailbox { .. }
            | Operation::DeleteMailbox { .. } => unreachable!("handled above"),
        };

        let ids = match step.target {
            OperationTarget::Message(_) => {
                let Some(message) = message.as_ref() else {
                    return Ok(Resolved::Obsolete {
                        reason: "the message is no longer in the local store".to_owned(),
                        mailbox: None,
                    });
                };
                // The live row cannot answer for a Move or Delete: its local half nulled the
                // coordinates when enqueuing, so the queue snapshot is the only record (#289).
                let snapshot = match &step.operation {
                    Operation::Move { .. } | Operation::Delete { .. } => {
                        OperationQueueRepository::new(connection)
                            .get(step.head())
                            .await?
                            .and_then(|row| row.source_remote_id)
                    }
                    _ => left.as_ref().map(|(_, remote_id)| remote_id.clone()),
                };
                match snapshot.or(message.server.remote_id.clone()) {
                    Some(remote_id) => vec![remote_id],
                    None => {
                        return Ok(Resolved::Obsolete {
                            reason: "the message has never been uploaded, so the server has \
                                     nothing to change"
                                .to_owned(),
                            mailbox: None,
                        });
                    }
                }
            }
            _ => Vec::new(),
        };

        let mailboxes = MailboxRepository::new(connection);
        let Some(source) = mailboxes.get(mailbox).await? else {
            return Ok(Resolved::Impossible(format!(
                "mailbox {} is no longer in the local store",
                mailbox.get()
            )));
        };
        if source.pending_rename.is_some() {
            return Ok(Resolved::Later(
                "its folder's rename is not on the server yet".to_owned(),
            ));
        }

        // Only a STORE on the row's own server copy: one queued ahead of a move goes to where the
        // message was, and its row hears from where it went.
        let watched = match (step.target, &message, &left) {
            (OperationTarget::Message(id), Some(message), None) => Some(Watched {
                message: id,
                read_at: message.server.mod_seq.unwrap_or_default(),
            }),
            _ => None,
        };
        let op = match &step.operation {
            Operation::SetFlags { flags } => ResolvedOp::SetFlags {
                mailbox,
                path: source.path,
                ids,
                flags: flags.clone(),
                watched,
            },
            Operation::ClearFlags { flags } => ResolvedOp::ClearFlags {
                mailbox,
                path: source.path,
                ids,
                flags: flags.clone(),
                watched,
            },
            Operation::Move { to: dest, .. } | Operation::Delete { trash: dest, .. } => {
                let destination = match mailboxes.get(*dest).await? {
                    Some(mailbox) if mailbox.pending_rename.is_some() => {
                        return Ok(Resolved::Later(
                            "its folder's rename is not on the server yet".to_owned(),
                        ));
                    }
                    Some(mailbox) if mailbox.pending_create => {
                        return Ok(Resolved::Later(
                            "its folder is not on the server yet".to_owned(),
                        ));
                    }
                    Some(mailbox) => mailbox.path,
                    None => {
                        return Ok(Resolved::Impossible(format!(
                            "the destination mailbox {} is no longer in the local store",
                            dest.get()
                        )));
                    }
                };
                ResolvedOp::Move {
                    mailbox,
                    path: source.path,
                    destination_mailbox: *dest,
                    destination,
                    ids,
                    message: match step.target {
                        OperationTarget::Message(id) => Some(id),
                        _ => None,
                    },
                    head: step.head(),
                }
            }
            Operation::Expunge { .. } => ResolvedOp::Expunge {
                mailbox,
                path: source.path,
            },
            Operation::Purge { .. } => ResolvedOp::Purge {
                mailbox,
                path: source.path,
                ids,
            },
            Operation::Append { .. }
            | Operation::Send { .. }
            | Operation::SaveDraft { .. }
            | Operation::DiscardDraft { .. }
            | Operation::CrossAccountCopy { .. }
            | Operation::CrossAccountRemove { .. }
            | Operation::CreateMailbox { .. }
            | Operation::RenameMailbox { .. }
            | Operation::DeleteMailbox { .. } => unreachable!("handled above"),
        };

        Ok(Resolved::Ready(op))
    }

    async fn resolve_draft(
        &self,
        connection: &Connection,
        step: &Step,
    ) -> Result<Option<Resolved<'_>>> {
        let resolved = match (&step.operation, step.target) {
            (Operation::SaveDraft { mailbox }, OperationTarget::Draft(draft)) => {
                crate::drafts::resolve_save(connection, self.blobs, draft, *mailbox).await?
            }
            (Operation::DiscardDraft { mailbox, remote_id }, _) => {
                crate::drafts::resolve_discard(connection, *mailbox, remote_id.clone()).await?
            }
            // Written by hand or a newer Postio; names nothing this build can act on.
            (Operation::SaveDraft { .. }, _) => crate::drafts::ResolvedDraft::Impossible(
                "a draft operation that does not name a draft".to_owned(),
            ),
            _ => return Ok(None),
        };

        Ok(Some(match resolved {
            crate::drafts::ResolvedDraft::Ready(job) => Resolved::Ready(ResolvedOp::Draft(job)),
            crate::drafts::ResolvedDraft::Obsolete(reason) => Resolved::Obsolete {
                reason,
                mailbox: None,
            },
            crate::drafts::ResolvedDraft::Later(reason) => Resolved::Later(reason),
            crate::drafts::ResolvedDraft::Impossible(reason) => Resolved::Impossible(reason),
        }))
    }

    async fn settle(
        &self,
        connection: &Connection,
        account: AccountId,
        step: &Step,
        outcome: Outcome,
        now: jiff::Timestamp,
        report: &mut DrainReport,
    ) -> Result<()> {
        let queue = OperationQueueRepository::new(connection);
        let rows = step.rows.len();

        match outcome {
            Outcome::Applied => {
                for id in &step.rows {
                    if_still_queued(queue.mark_done(*id, now).await)?;
                }
                report.applied += rows;
            }
            Outcome::Obsolete { reason } => {
                // Settled, not failed; the reason is recorded for bug reports.
                for id in &step.rows {
                    if_still_queued(queue.mark_done(*id, now).await)?;
                    if_still_queued(queue.note(*id, &reason).await)?;
                }
                report.obsolete += rows;
            }
            Outcome::Retry { reason, after } => {
                let attempts = self.attempts(connection, step).await? + 1;
                if self.policy.is_exhausted(attempts) {
                    let reason = format!("{reason} (gave up after {attempts} attempts)");
                    self.fail(connection, account, step, &reason, now, report)
                        .await?;
                } else {
                    let retry_at = self.policy.next_attempt_at(now, attempts, after);
                    for id in &step.rows {
                        if_still_queued(queue.defer(*id, retry_at, &reason).await)?;
                    }
                    report.deferred += rows;
                }
            }
            Outcome::Failed { reason } => {
                self.fail(connection, account, step, &reason, now, report)
                    .await?;
            }
            Outcome::Uncertain { reason } => {
                // Settled and not retried: the payload may already be in an inbox and cannot be
                // recalled. `mark_done` because the unresolved thing is the message, which the
                // draft's state carries.
                for id in &step.rows {
                    if_still_queued(queue.mark_done(*id, now).await)?;
                    if_still_queued(queue.note(*id, &reason).await)?;
                }
                report.uncertain.push(FailedOperation {
                    rows: step.rows.clone(),
                    target: step.target,
                    op_type: step.operation.op_type(),
                    reason,
                });
            }
        }
        Ok(())
    }

    async fn fail(
        &self,
        connection: &Connection,
        account: AccountId,
        step: &Step,
        reason: &str,
        now: jiff::Timestamp,
        report: &mut DrainReport,
    ) -> Result<()> {
        let queue = OperationQueueRepository::new(connection);
        for id in &step.rows {
            if_still_queued(queue.mark_failed(*id, now, reason).await)?;
        }
        // A give-up must be written on the draft too, or it sits `Queued` in the Outbox for ever.
        // Through the heal, never a plain write: it asks for `Queued` with no send left to carry
        // it, so a draft cancelled or queued again under this attempt stays as the person left it.
        if matches!(step.operation, postio_model::Operation::Send { .. })
            && let Err(error) = postio_storage::repository::DraftRepository::new(connection)
                .fail_orphaned_sends(account)
                .await
        {
            tracing::warn!(%error, "a send gave up but the draft could not be marked");
        }
        report.failed.push(FailedOperation {
            rows: step.rows.clone(),
            target: step.target,
            op_type: step.operation.op_type(),
            reason: reason.to_owned(),
        });
        Ok(())
    }

    /// The most of any row's attempts, so a folded batch backs off on its worst member.
    async fn attempts(&self, connection: &Connection, step: &Step) -> Result<u32> {
        let queue = OperationQueueRepository::new(connection);
        let mut attempts = 0;
        for id in &step.rows {
            if let Some(row) = queue.get(*id).await? {
                attempts = attempts.max(row.attempts);
            }
        }
        Ok(attempts)
    }
}

#[derive(Debug, Clone, Copy)]
struct Watched {
    message: MessageId,
    read_at: ModSeq,
}

const CONFIRM_TRIES: usize = 3;

#[derive(Debug)]
enum ResolvedOp<'a> {
    SetFlags {
        mailbox: MailboxId,
        path: String,
        ids: Vec<RemoteId>,
        flags: FlagSet,
        watched: Option<Watched>,
    },
    ClearFlags {
        mailbox: MailboxId,
        path: String,
        ids: Vec<RemoteId>,
        flags: FlagSet,
        watched: Option<Watched>,
    },
    Move {
        mailbox: MailboxId,
        path: String,
        destination_mailbox: MailboxId,
        destination: String,
        ids: Vec<RemoteId>,
        message: Option<MessageId>,
        head: OperationId,
    },
    CrossAccountCopy {
        saga: CrossAccountMoveId,
    },
    CrossAccountRemove {
        saga: CrossAccountMoveId,
        ids: Vec<RemoteId>,
    },
    CreateMailbox {
        mailbox: MailboxId,
        path: String,
    },
    RenameMailbox {
        mailbox: MailboxId,
        from: String,
        to: String,
    },
    DeleteMailbox {
        mailbox: MailboxId,
        path: String,
    },
    Expunge {
        mailbox: MailboxId,
        path: String,
    },
    Purge {
        mailbox: MailboxId,
        path: String,
        ids: Vec<RemoteId>,
    },
    Append {
        op_type: &'static str,
    },
    Draft(Box<crate::drafts::DraftJob>),
    Send {
        job: Box<crate::send::SendJob>,
        smtp: &'a SmtpContext<'a>,
    },
}

enum Pending<'a> {
    Send(ResolvedOp<'a>),
    Settled(Outcome),
}

enum Resolved<'a> {
    Ready(ResolvedOp<'a>),
    Obsolete {
        reason: String,
        mailbox: Option<MailboxId>,
    },
    Later(String),
    Impossible(String),
    Uncertain(String),
}

#[derive(Debug)]
pub(crate) enum Outcome {
    Applied,
    Obsolete {
        reason: String,
    },
    Retry {
        reason: String,
        after: Option<Duration>,
    },
    Failed {
        reason: String,
    },
    /// It may have happened and cannot be found out (ADR 0021 Decision 3, #674): an SMTP session
    /// dying mid-payload.
    /// Settled like `Failed` but carried separately, since `failed` means "did not happen".
    Uncertain {
        reason: String,
    },
}

impl Outcome {
    pub(crate) fn from_error(error: BackendError) -> Self {
        let reason = error.to_string();
        if error.requires_full_resync() {
            // The UID space was renumbered, so retrying would act on the wrong message; resync and
            // tell the user.
            return Self::Failed { reason };
        }
        if error.is_transient() {
            return Self::Retry {
                reason,
                after: error.retry_after(),
            };
        }
        Self::Failed { reason }
    }
}

/// A row undone or cancelled while its operation was on the wire is not there to settle, and the
/// rest of the pass still is.
fn if_still_queued(written: postio_storage::Result<()>) -> postio_storage::Result<()> {
    match written {
        Err(postio_storage::Error::NotFound {
            entity: "operation",
            ..
        }) => Ok(()),
        written => written,
    }
}

// A round trip that cancels never reached the server, so the message still has the identity its
// first row snapshotted. The local half cleared it; give it back to the row, or failing that to
// the next move out of that folder, before the rows are settled so a crash replays all of it.
async fn restore_cancelled(
    connection: &Connection,
    batch: &[postio_storage::repository::QueuedOperation],
    plan: &crate::coalesce::Plan,
) -> Result<()> {
    let queue = OperationQueueRepository::new(connection);
    for row in batch.iter().filter(|row| plan.obsolete.contains(&row.id)) {
        let (OperationTarget::Message(message), Some(from), Some(identity)) =
            (row.target, row.mailbox_id, row.source_remote_id.as_ref())
        else {
            continue;
        };
        if !matches!(
            row.operation,
            Operation::Move { .. } | Operation::Delete { .. }
        ) {
            continue;
        }
        let Some((validity, uid)) = postio_account::backend::identity::wire(identity) else {
            continue;
        };
        let restored = MessageRepository::new(connection)
            .adopt_moved_identity(message, from, uid, validity, identity)
            .await?;
        if !restored {
            queue
                .give_source_after(message, row.id, from, identity)
                .await?;
        }
    }
    Ok(())
}

fn vanished_if_untouched(untouched: bool) -> Outcome {
    if untouched {
        Outcome::Obsolete {
            reason: "the message is no longer in that mailbox on the server".to_owned(),
        }
    } else {
        Outcome::Applied
    }
}

async fn created(connection: &Connection, folder: MailboxId) -> Result<()> {
    let mailboxes = MailboxRepository::new(connection);
    if let Some(mut mailbox) = mailboxes.get(folder).await? {
        mailbox.pending_create = false;
        mailboxes.update(&mailbox).await?;
    }
    Ok(())
}

async fn settle_delete(connection: &Connection, folder: MailboxId, gone: bool) -> Result<()> {
    let mailboxes = MailboxRepository::new(connection);
    if gone {
        mailboxes.delete(folder).await?;
    } else if let Some(mut mailbox) = mailboxes.get(folder).await? {
        mailbox.pending_delete = false;
        mailboxes.update(&mailbox).await?;
    }
    Ok(())
}

enum Landed {
    Kept,
    Refused,
}

async fn renamed(connection: &Connection, folder: MailboxId, landed: Landed) -> Result<()> {
    let mailboxes = MailboxRepository::new(connection);
    let Some(renamed) = mailboxes.get(folder).await? else {
        return Ok(());
    };
    let inside = format!("{}{}", renamed.path, renamed.delimiter.unwrap_or('/'));
    for mut row in mailboxes.list_for_account(renamed.account_id).await? {
        if row.id != folder && !row.path.starts_with(&inside) {
            continue;
        }
        let Some(server) = row.pending_rename.take() else {
            continue;
        };
        if let Landed::Refused = landed {
            if row.id == folder {
                row.name = Mailbox::new(row.account_id, &server, row.delimiter).name;
            }
            row.path = server;
        }
        mailboxes.update(&row).await?;
    }
    Ok(())
}
