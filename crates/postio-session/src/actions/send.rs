//! Outbox send verbs: retry, cancel, and mark-as-sent.

use super::*;

impl Actions {
    /// Put a send that stopped back on the queue, through the path the composer uses so the draft
    /// state and `Send` operation commit together.
    pub(super) async fn retry_send(&self, draft: Option<DraftId>) -> Result<Applied, CommandError> {
        let (connection, _permit) = self.connect().await?;
        let drafts = DraftRepository::new(&connection);
        let mut draft = self.stopped_send(&connection, &drafts, draft).await?;

        // `Editing` belongs to the composer, and `Queued`/`Sending` are on their way: retrying
        // those would duplicate the message (ADR 0021).
        if !matches!(draft.state, DraftState::Failed | DraftState::Unconfirmed) {
            return Err(CommandError::rejected(
                "Only a send that stopped can be sent again",
            ));
        }
        if !draft.has_recipients() {
            return Err(CommandError::rejected("That draft has no recipients"));
        }

        let account = draft.account_id;
        drafts
            .queue_send(&mut draft, now())
            .await
            .map_err(store_failure)?;
        Ok(Applied {
            folder: None,
            rows: None,
            lasts: None,
            surfaced: false,
            account,
            kind: UndoKind::RetriedSend,
            mailboxes_changed: true,
            contacts_changed: None,
            count: 1,
            messages: Vec::new(),
            removed: Vec::new(),
            arrived: None,
            reloaded: drafts_folder(&connection, account).await?,
            changed: Vec::new(),
            // The way back is `CancelSend`, a command a person can reach.
            inverse: Vec::new(),
        })
    }

    /// Take a queued send back off the queue, leaving the draft editable. Refused once the drainer
    /// has it: ADR 0021's exactly-once never cancels a submission that may have reached the server.
    pub(super) async fn cancel_send(
        &self,
        draft: Option<DraftId>,
    ) -> Result<Applied, CommandError> {
        use postio_storage::repository::CancelSendOutcome;

        let (mut connection, _permit) = self.connect().await?;
        let draft = {
            let drafts = DraftRepository::new(&connection);
            self.stopped_send(&connection, &drafts, draft).await?
        };
        let account = draft.account_id;

        // One transaction: an answer to an invitation is withdrawn with its send or not at all, or
        // the due timer would finalise an answer nothing sent.
        let transaction = connection.transaction().await.map_err(store_failure)?;
        match DraftRepository::new(&transaction)
            .cancel_send(draft.id, now())
            .await
            .map_err(store_failure)?
        {
            CancelSendOutcome::Cancelled => {
                let changed = self.withdraw_answer(&transaction, &draft).await?;
                let reloaded = drafts_folder(&transaction, account).await?;
                transaction.commit().await.map_err(store_failure)?;
                Ok(Applied {
                    folder: None,
                    rows: None,
                    lasts: None,
                    surfaced: false,
                    account,
                    kind: UndoKind::CancelledSend,
                    mailboxes_changed: true,
                    contacts_changed: None,
                    count: 1,
                    messages: Vec::new(),
                    removed: Vec::new(),
                    arrived: None,
                    reloaded,
                    changed,
                    inverse: Vec::new(),
                })
            }
            CancelSendOutcome::NotQueued => Err(CommandError::rejected(
                "That message is not waiting to be sent",
            )),
            // Not a failure of ours: the message may already have arrived, and claiming otherwise
            // breaks exactly-once.
            CancelSendOutcome::AlreadyInFlight => Err(CommandError::rejected(
                "That message is already being sent, so it is too late to stop it",
            )),
        }
    }

    /// The draft `RetrySend` and `CancelSend` act on: the one named, or the one behind the row in
    /// view.
    pub(super) async fn stopped_send(
        &self,
        connection: &Checkout,
        drafts: &DraftRepository<'_>,
        draft: Option<DraftId>,
    ) -> Result<postio_model::Draft, CommandError> {
        match draft {
            Some(id) => drafts
                .get(id)
                .await
                .map_err(store_failure)?
                .ok_or_else(|| CommandError::rejected("That draft is no longer here")),
            None => {
                let rows = match self.aim(connection, &MessageTarget::Selection).await? {
                    Aim::Rows(rows) => rows,
                    Aim::Bulk { .. } => {
                        return Err(CommandError::rejected("Pick the message this is about"));
                    }
                };
                drafts
                    .by_message(rows[0].id)
                    .await
                    .map_err(store_failure)?
                    .ok_or_else(|| CommandError::rejected("That row is not a message being sent"))
            }
        }
    }

    pub(super) async fn mark_sent(&self, draft: Option<DraftId>) -> Result<Applied, CommandError> {
        let (connection, _permit) = self.connect().await?;
        let drafts = DraftRepository::new(&connection);

        let draft = match draft {
            Some(id) => drafts
                .get(id)
                .await
                .map_err(store_failure)?
                .ok_or_else(|| CommandError::rejected("That draft is no longer here"))?,
            None => {
                let rows = match self.aim(&connection, &MessageTarget::Selection).await? {
                    Aim::Rows(rows) => rows,
                    Aim::Bulk { .. } => {
                        return Err(CommandError::rejected("Pick the message this is about"));
                    }
                };
                drafts
                    .by_message(rows[0].id)
                    .await
                    .map_err(store_failure)?
                    .ok_or_else(|| {
                        CommandError::rejected("That row is not a draft Postio is unsure about")
                    })?
            }
        };

        // Only `Unconfirmed`: saying "it arrived" about a draft still edited or already sent would
        // lose the draft, since `Sent` stops it being offered for editing.
        if draft.state != DraftState::Unconfirmed {
            return Err(CommandError::rejected(
                "Only a send Postio could not confirm can be marked as sent",
            ));
        }

        drafts
            .set_state(draft.id, DraftState::Sent)
            .await
            .map_err(store_failure)?;
        Ok(Applied {
            folder: None,
            rows: None,
            lasts: None,
            surfaced: false,
            account: draft.account_id,
            kind: UndoKind::MarkedSent,
            count: 1,
            messages: Vec::new(),
            removed: Vec::new(),
            arrived: None,
            reloaded: drafts_folder(&connection, draft.account_id).await?,
            changed: Vec::new(),
            // No inverse: every `Command` needs a `CommandId` with a registry entry and key
            // binding, and this settles a claim about the world rather than changing it. A wrong
            // answer is corrected by sending again.
            mailboxes_changed: false,
            contacts_changed: None,
            inverse: Vec::new(),
        })
    }
}
