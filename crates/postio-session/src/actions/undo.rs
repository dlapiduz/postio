//! Undo replay and cross-account move cancellation.

use super::*;

impl Actions {
    /// Nothing to take back is a rejection, not a failure.
    pub(super) async fn undo(&self, events: &EventSink) -> Result<(), CommandError> {
        let entry = self
            .stack()
            .await
            .undo()
            .ok_or_else(|| CommandError::rejected("Nothing to undo"))?;
        // Not a replay: the undo stack records only source rows, so the saga table is asked first
        // (#531, ADR 0005 Q9).
        if let Some(cancelled) = self
            .cancel_cross_account_moves(entry.messages(), events)
            .await?
        {
            events.emit(Event::UndoPerformed {
                description: cancelled,
            });
            return Ok(());
        }
        for command in entry.inverse() {
            self.act(command, events, Recording::Replay).await?;
        }
        events.emit(Event::UndoPerformed {
            description: entry.undone_description(),
        });
        Ok(())
    }

    /// Withdraw the cross-account moves still open for `messages`; `None` when none started a saga.
    ///
    /// Only before the copy is confirmed. After that it refuses: un-hiding the source while the
    /// target keeps its copy would leave mail on two servers with nothing recording it (#531, ADR
    /// 0005 Q9).
    pub(super) async fn cancel_cross_account_moves(
        &self,
        messages: &[MessageId],
        events: &EventSink,
    ) -> Result<Option<String>, CommandError> {
        use postio_storage::repository::{CrossAccountMoveRepository, MovePhase};

        // `done` included: a finished move is the one most likely taken back (#531).
        const OPEN: [MovePhase; 4] = [
            MovePhase::Copying,
            MovePhase::Unconfirmed,
            MovePhase::Confirmed,
            MovePhase::Done,
        ];
        // Read turn first: nearly every undo has no saga, and taking the writer to find out made
        // each wait twice (#1607).
        {
            let reader = self.database.read().await.map_err(store_failure)?;
            let open = CrossAccountMoveRepository::new(&reader.checkout())
                .for_sources(messages, &OPEN)
                .await
                .map_err(store_failure)?;
            if open.is_empty() {
                return Ok(None);
            }
        }

        let (mut connection, _permit) = self.connect().await?;
        let sagas = CrossAccountMoveRepository::new(&connection)
            .for_sources(messages, &OPEN)
            .await
            .map_err(store_failure)?;
        if sagas.is_empty() {
            return Ok(None);
        }

        let mut undone = 0usize;
        let mut skipped = 0usize;
        let mut reloaded: BTreeSet<MailboxId> = BTreeSet::new();
        let mut accounts: BTreeSet<postio_model::ids::AccountId> = BTreeSet::new();
        let at = now();
        let transaction = connection.transaction().await.map_err(store_failure)?;
        {
            let repository = MessageRepository::new(&transaction);
            let queue = OperationQueueRepository::new(&transaction);
            let sagas_repository = CrossAccountMoveRepository::new(&transaction);
            for saga in &sagas {
                match saga.phase {
                    MovePhase::Copying => {
                        cancel_one(&repository, &queue, &sagas_repository, saga).await?;
                        undone += 1;
                    }
                    // ADR 0005 Q9: an unprovable copy means stop and ask; an inverse saga on it
                    // would guess. Left as is and counted.
                    MovePhase::Unconfirmed => skipped += 1,
                    // Abort the forward saga first: its pending source removal would delete the
                    // source after the inverse restored it.
                    MovePhase::Confirmed => {
                        withdraw_pending(&queue, saga.source_message).await?;
                        sagas_repository
                            .transition(saga.id, MovePhase::Aborted)
                            .await
                            .map_err(store_failure)?;
                        invert_one(&repository, &queue, &sagas_repository, saga, at).await?;
                        undone += 1;
                    }
                    MovePhase::Done => {
                        invert_one(&repository, &queue, &sagas_repository, saga, at).await?;
                        undone += 1;
                    }
                    MovePhase::Aborted => {}
                }
                for mailbox in [saga.source_mailbox, saga.target_mailbox]
                    .into_iter()
                    .flatten()
                {
                    reloaded.insert(mailbox);
                }
                for account in [saga.source_account, saga.target_account]
                    .into_iter()
                    .flatten()
                {
                    accounts.insert(account);
                }
            }
        }

        // Rolled back, not committed, so a partial undo and a refused one cannot be told apart in
        // the store.
        if undone == 0 {
            transaction.rollback().await.map_err(store_failure)?;
            return Err(CommandError::rejected(
                "That move reached the other account but Postio could not confirm it,                  so taking it back would be a guess. Nothing was changed.",
            ));
        }
        transaction.commit().await.map_err(store_failure)?;

        for account in accounts {
            for mailbox in &reloaded {
                events.emit(Event::MessageListChanged {
                    account,
                    mailbox: *mailbox,
                });
            }
        }

        let plural = if undone == 1 { "message" } else { "messages" };
        // One sentence whatever the phase (ADR 0005 Q9), except the skipped count: that mail is not
        // back.
        Ok(Some(match skipped {
            0 => format!("Moved {undone} {plural} back"),
            skipped => format!(
                "Moved {undone} {plural} back; {skipped} could not be confirmed and \
                 were left where they are"
            ),
        }))
    }
}

/// Withdraw every queue operation still pending for `message`; left in the queue they would reach a
/// server, and an undo at `confirmed` must stop the forward removal.
async fn withdraw_pending(
    queue: &OperationQueueRepository<'_>,
    message: Option<MessageId>,
) -> Result<(), CommandError> {
    let Some(message) = message else {
        return Ok(());
    };
    while let Some(operation) = queue
        .pending_for(postio_model::OperationTarget::Message(message))
        .await
        .map_err(store_failure)?
    {
        queue.delete(operation.id).await.map_err(store_failure)?;
    }
    Ok(())
}

/// Undo a saga nothing has left the machine for: pure bookkeeping.
async fn cancel_one(
    messages: &MessageRepository<'_>,
    queue: &OperationQueueRepository<'_>,
    sagas: &postio_storage::repository::CrossAccountMoveRepository<'_>,
    saga: &postio_storage::repository::CrossAccountMove,
) -> Result<(), CommandError> {
    // Queue rows first, so a crash cannot leave an operation pointing at a deleted row.
    withdraw_pending(queue, saga.source_message).await?;
    withdraw_pending(queue, saga.target_message).await?;
    if let Some(copy) = saga.target_message {
        messages.delete(&[copy]).await.map_err(store_failure)?;
    }
    if let Some(source) = saga.source_message {
        messages
            .set_deleted_locally(&[source], false)
            .await
            .map_err(store_failure)?;
    }
    sagas
        .transition(saga.id, postio_storage::repository::MovePhase::Aborted)
        .await
        .map_err(store_failure)?;
    Ok(())
}

/// Start the inverse of a saga whose copy is proven: the same machine with source and target
/// exchanged (ADR 0026, #531).
///
/// The original hidden row is restored rather than a new one created; phase 1 is idempotent by
/// Message-ID, so a source copy still on the server is found, not duplicated.
async fn invert_one(
    messages: &MessageRepository<'_>,
    queue: &OperationQueueRepository<'_>,
    sagas: &postio_storage::repository::CrossAccountMoveRepository<'_>,
    saga: &postio_storage::repository::CrossAccountMove,
    at: Timestamp,
) -> Result<(), CommandError> {
    let (Some(copy), Some(original)) = (saga.target_message, saga.source_message) else {
        // A saga that lost either end cannot be inverted; left alone rather than guessed at.
        return Ok(());
    };
    let (Some(from_account), Some(from_mailbox)) = (saga.target_account, saga.target_mailbox)
    else {
        return Ok(());
    };
    let (Some(to_account), Some(to_mailbox)) = (saga.source_account, saga.source_mailbox) else {
        return Ok(());
    };

    let row = messages
        .get(copy)
        .await
        .map_err(store_failure)?
        .ok_or_else(|| CommandError::rejected("That message is no longer in the store"))?;

    let inverse = sagas
        .create(&postio_storage::repository::NewCrossAccountMove {
            source_message: copy,
            source_account: from_account,
            source_mailbox: from_mailbox,
            target_account: to_account,
            target_mailbox: to_mailbox,
            target_message: Some(original),
            raw_blob_id: row
                .raw_blob_id
                .as_ref()
                .map(|blob| blob.as_str().to_owned()),
            rfc_message_id: row.rfc_message_id.as_ref().map(|id| id.as_str().to_owned()),
        })
        .await
        .map_err(store_failure)?;

    queue
        .enqueue(
            to_account,
            postio_model::OperationTarget::Message(original),
            &Operation::CrossAccountCopy { saga: inverse },
            at,
        )
        .await
        .map_err(store_failure)?;
    // Enqueue while the copy still carries the identity phase 2 wrote, which `source_remote_id`
    // snapshots (#289).
    queue
        .enqueue(
            from_account,
            postio_model::OperationTarget::Message(copy),
            &Operation::CrossAccountRemove { saga: inverse },
            at,
        )
        .await
        .map_err(store_failure)?;

    messages
        .set_deleted_locally(&[original], false)
        .await
        .map_err(store_failure)?;
    messages
        .set_deleted_locally(&[copy], true)
        .await
        .map_err(store_failure)?;
    Ok(())
}
