//! Mail verbs: move, archive, delete, snooze, labels, and flags.

use super::*;

impl Actions {
    /// Move messages between folders. The source mailbox is read per message: a unified selection
    /// can span folders, and undo must restore each.
    pub(super) async fn folder_said(&self, id: MailboxId) -> Result<Option<String>, CommandError> {
        let (connection, _permit) = self.connect().await?;
        let mailbox = MailboxRepository::new(&connection)
            .get(id)
            .await
            .map_err(store_failure)?;
        Ok(mailbox.map(|mailbox| {
            postio_ui::sidebar::role_name(mailbox.role).map_or(mailbox.name, str::to_owned)
        }))
    }

    pub(super) async fn relocate(
        &self,
        target: &MessageTarget,
        to: Destination,
        kind: UndoKind,
    ) -> Result<Vec<Applied>, CommandError> {
        let (mut connection, _permit) = self.connect().await?;
        match self.aim(&connection, target).await? {
            // One unit per account: a role destination resolves per account, and filing mail into
            // another account's Archive would move it on the wrong server (#182).
            Aim::Rows(rows) => {
                let mut by_account: BTreeMap<AccountId, Vec<Message>> = BTreeMap::new();
                for row in rows {
                    by_account.entry(row.account_id).or_default().push(row);
                }
                // Resolve every destination before writing: each account commits its own
                // transaction, so a failure half way would leave part of the selection moved.
                for account in by_account.keys() {
                    mailbox_for(&connection, *account, to).await?;
                }

                let mut units = Vec::with_capacity(by_account.len());
                let mut nothing_to_do = None;
                for (_, rows) in by_account {
                    match self.relocate_rows(&mut connection, rows, to, kind).await {
                        Ok(unit) => units.push(unit),
                        // Nothing to do in one account is not a failure unless no account had
                        // anything to do.
                        Err(CommandError::Rejected(reason)) => nothing_to_do = Some(reason),
                        Err(error) => return Err(error),
                    }
                }
                match (units.is_empty(), nothing_to_do) {
                    (true, Some(reason)) => Err(CommandError::Rejected(reason)),
                    _ => Ok(units),
                }
            }
            Aim::Bulk(units) => {
                for unit in &units {
                    mailbox_for(&connection, unit.account, to).await?;
                }
                let mut applied = Vec::with_capacity(units.len());
                let mut nothing_to_do = None;
                for unit in units {
                    match self
                        .relocate_set(&mut connection, unit.set, unit.account, unit.from, to, kind)
                        .await
                    {
                        Ok(one) => applied.push(one),
                        Err(CommandError::Rejected(reason)) => nothing_to_do = Some(reason),
                        Err(error) => return Err(error),
                    }
                }
                match (applied.is_empty(), nothing_to_do) {
                    (true, Some(reason)) => Err(CommandError::Rejected(reason)),
                    _ => Ok(applied),
                }
            }
        }
    }

    /// Move a whole mailbox's worth of messages in four statements, never naming them; one `u`
    /// suffices because of the run of queue rows (`OperationRange`).
    pub(super) async fn relocate_set(
        &self,
        connection: &mut Checkout,
        set: MessageSet,
        account: AccountId,
        from: Option<MailboxId>,
        to: Destination,
        kind: UndoKind,
    ) -> Result<Applied, CommandError> {
        let destination = mailbox_for(connection, account, to).await?;
        if from == Some(destination) {
            return Err(CommandError::rejected("Already there"));
        }

        // A smart folder's rows span folders and the queue payload carries one `from` per run,
        // so enqueue a source folder at a time. One `SELECT DISTINCT` over the same index.
        let sources = match from {
            Some(from) => vec![from],
            None => {
                let mut sources = MessageRepository::new(connection)
                    .mailboxes_of_set(&set)
                    .await
                    .map_err(store_failure)?;
                // Rows already at the destination are not moving; enqueueing them would put them in
                // the run `u` takes back.
                sources.retain(|mailbox| *mailbox != destination);
                sources
            }
        };
        if sources.is_empty() {
            return Err(CommandError::rejected("There is nothing here to move"));
        }

        let at = now();
        let transaction = connection.transaction().await.map_err(store_failure)?;
        let mut count = 0usize;
        let mut inverse = Vec::new();
        let mut reloaded = vec![destination];
        for source in sources {
            let group = set.clone().within(source);
            let operation = match kind {
                UndoKind::Delete => Operation::Delete {
                    from: source,
                    trash: destination,
                },
                _ => Operation::Move {
                    from: source,
                    to: destination,
                },
            };
            // Enqueue before moving: the predicate for a whole-view selection
            // names the rows as they are now, and after the move it does not.
            let Some(range) = OperationQueueRepository::new(&transaction)
                .enqueue_set(account, &group, &operation, at)
                .await
                .map_err(store_failure)?
            else {
                continue;
            };
            let messages = MessageRepository::new(&transaction);
            if matches!(kind, UndoKind::Archive | UndoKind::Move) {
                let inbox = MailboxRepository::new(&transaction)
                    .by_role(account, MailboxRole::Inbox)
                    .await
                    .map_err(store_failure)?
                    .map(|mailbox| mailbox.id);
                messages
                    .set_validation_user_moved_in(&group, inbox != Some(destination))
                    .await
                    .map_err(store_failure)?;
            }
            count += messages
                .move_set(&group, destination)
                .await
                .map_err(store_failure)?;
            reloaded.push(source);
            inverse.push(Command::Move {
                target: MessageTarget::Batch {
                    range,
                    account,
                    from: Some(destination),
                },
                to: Some(source),
            });
        }
        if count == 0 {
            return Err(CommandError::rejected("There is nothing here to move"));
        }
        transaction.commit().await.map_err(store_failure)?;

        Ok(Applied {
            folder: None,
            rows: None,
            lasts: None,
            surfaced: false,
            account,
            kind,
            messages: Vec::new(),
            count,
            removed: Vec::new(),
            arrived: None,
            reloaded,
            changed: Vec::new(),
            mailboxes_changed: false,
            contacts_changed: None,
            inverse,
        })
    }

    pub(super) async fn relocate_rows(
        &self,
        connection: &mut Checkout,
        rows: Vec<Message>,
        to: Destination,
        kind: UndoKind,
    ) -> Result<Applied, CommandError> {
        // `relocate` grouped by account, so the role resolves against this account's folders
        // (#182).
        let account = rows[0].account_id;
        debug_assert!(
            rows.iter().all(|row| row.account_id == account),
            "relocate_rows is single-account by construction; `relocate` groups"
        );
        // A destination in another account becomes the three-phase saga of ADR 0005 Q9; this row is
        // its local-first half.
        if let Destination::Mailbox(mailbox) = to {
            let target = MailboxRepository::new(connection)
                .get(mailbox)
                .await
                .map_err(store_failure)?
                .ok_or_else(|| CommandError::rejected("That folder no longer exists"))?;
            if target.account_id != account {
                return self
                    .cross_account_relocate(connection, rows, &target, kind)
                    .await;
            }
        }
        let destination = mailbox_for(connection, account, to).await?;

        let mut by_source: BTreeMap<MailboxId, Vec<MessageId>> = BTreeMap::new();
        // The toast counts the rows chosen, including those already there (#2086).
        let chosen_rows = conversations(rows.iter());
        for message in &rows {
            if message.mailbox_id == destination {
                continue;
            }
            by_source
                .entry(message.mailbox_id)
                .or_default()
                .push(message.id);
        }
        if by_source.is_empty() {
            return Err(CommandError::rejected("Already there"));
        }

        let at = now();
        // Rows and queue rows are `postio-storage`'s half (ADR 0028); this side owns the
        // transaction, and sync hands over its own (ADR 0008 Q3).
        let transaction = connection.transaction().await.map_err(store_failure)?;
        postio_storage::actions::relocate(
            &transaction,
            account,
            &by_source,
            destination,
            match kind {
                UndoKind::Delete => postio_storage::actions::Relocation::Trash,
                _ => postio_storage::actions::Relocation::Move,
            },
            at,
        )
        .await
        .map_err(store_failure)?;
        if matches!(kind, UndoKind::Archive | UndoKind::Move) {
            let moved: Vec<MessageId> = by_source.values().flatten().copied().collect();
            let inbox = MailboxRepository::new(&transaction)
                .by_role(account, MailboxRole::Inbox)
                .await
                .map_err(store_failure)?
                .map(|mailbox| mailbox.id);
            MessageRepository::new(&transaction)
                .set_validation_user_moved_many(&moved, inbox != Some(destination))
                .await
                .map_err(store_failure)?;
        }
        transaction.commit().await.map_err(store_failure)?;

        let removed: Vec<(MailboxId, Vec<MessageId>)> = by_source.into_iter().collect();
        let messages: Vec<MessageId> = removed
            .iter()
            .flat_map(|(_, ids)| ids.iter().copied())
            .collect();
        Ok(Applied {
            folder: None,
            rows: Some(chosen_rows),
            lasts: None,
            surfaced: false,
            account,
            kind,
            count: messages.len(),
            messages,
            mailboxes_changed: false,
            contacts_changed: None,
            inverse: removed
                .iter()
                .map(|(source, ids)| Command::Move {
                    target: MessageTarget::Messages(ids.clone()),
                    to: Some(*source),
                })
                .collect(),
            arrived: Some(destination),
            reloaded: Vec::new(),
            changed: Vec::new(),
            removed,
        })
    }

    /// Local-first half of a cross-account move (#188, ADR 0005 Q9): one saga per message; the
    /// remove waits for the copy's confirmation, which the saga table enforces.
    ///
    /// No undo entry yet: the inverse is an inverse saga, which the servers cannot do yet.
    pub(super) async fn cross_account_relocate(
        &self,
        connection: &mut Checkout,
        rows: Vec<Message>,
        target: &postio_model::Mailbox,
        kind: UndoKind,
    ) -> Result<Applied, CommandError> {
        let account = rows[0].account_id;
        let at = now();
        let transaction = connection.transaction().await.map_err(store_failure)?;
        let mut moved: Vec<MessageId> = Vec::new();
        let mut by_source: BTreeMap<MailboxId, Vec<MessageId>> = BTreeMap::new();
        {
            let messages = MessageRepository::new(&transaction);
            let queue = OperationQueueRepository::new(&transaction);
            let sagas = postio_storage::repository::CrossAccountMoveRepository::new(&transaction);
            let ids: Vec<MessageId> = rows.iter().map(|row| row.id).collect();
            let states = messages
                .validation_filing_states(&ids)
                .await
                .map_err(store_failure)?;
            let target_inbox = MailboxRepository::new(&transaction)
                .by_role(target.account_id, MailboxRole::Inbox)
                .await
                .map_err(store_failure)?
                .map(|mailbox| mailbox.id);
            for row in &rows {
                // The raw `.eml` and payloads are content-addressed, so the copy shares them; the
                // body text is copied since ADR 0020 put it in the row.
                let mut copy = row.clone();
                copy.id = MessageId::UNASSIGNED;
                copy.account_id = target.account_id;
                copy.mailbox_id = target.id;
                copy.thread_id = None;
                // Reset all server identity at once: clearing fields one by one left the copy
                // claiming account A's `remote_id` and `mod_seq` (#940).
                copy.server = postio_model::ServerIdentifiers::default();
                let copy_id = messages.create(&mut copy).await.map_err(store_failure)?;
                if let Some(body) = messages.body(row.id).await.map_err(store_failure)? {
                    messages
                        .set_body(copy_id, &body, row.sync.body_state)
                        .await
                        .map_err(store_failure)?;
                }

                let saga = sagas
                    .create(&postio_storage::repository::NewCrossAccountMove {
                        source_message: row.id,
                        source_account: account,
                        source_mailbox: row.mailbox_id,
                        target_account: target.account_id,
                        target_mailbox: target.id,
                        target_message: Some(copy_id),
                        raw_blob_id: row
                            .raw_blob_id
                            .as_ref()
                            .map(|blob| blob.as_str().to_owned()),
                        rfc_message_id: row
                            .rfc_message_id
                            .as_ref()
                            .map(|id| id.as_str().to_owned()),
                    })
                    .await
                    .map_err(store_failure)?;

                queue
                    .enqueue(
                        target.account_id,
                        postio_model::OperationTarget::Message(copy_id),
                        &Operation::CrossAccountCopy { saga },
                        at,
                    )
                    .await
                    .map_err(store_failure)?;
                queue
                    .enqueue(
                        account,
                        postio_model::OperationTarget::Message(row.id),
                        &Operation::CrossAccountRemove { saga },
                        at,
                    )
                    .await
                    .map_err(store_failure)?;
                messages
                    .set_deleted_locally(&[row.id], true)
                    .await
                    .map_err(store_failure)?;
                if let Some(state) = states.get(&row.id) {
                    if let Some(checked_at) = state.checked_at {
                        messages
                            .set_validation_code(
                                copy_id,
                                state.validation_code.as_deref(),
                                checked_at,
                            )
                            .await
                            .map_err(store_failure)?;
                    }
                    if state.auto_filing_pending {
                        messages
                            .set_auto_filing_pending(copy_id, true)
                            .await
                            .map_err(store_failure)?;
                    }
                }
                if matches!(kind, UndoKind::Archive | UndoKind::Move) {
                    messages
                        .set_validation_user_moved(copy_id, target_inbox != Some(target.id))
                        .await
                        .map_err(store_failure)?;
                }

                moved.push(row.id);
                by_source.entry(row.mailbox_id).or_default().push(row.id);
            }
        }
        transaction.commit().await.map_err(store_failure)?;

        Ok(Applied {
            folder: None,
            rows: None,
            lasts: None,
            surfaced: false,
            account,
            kind,
            count: moved.len(),
            messages: moved,
            // Deliberately empty: see the doc comment. `u` says "nothing to
            // undo" rather than pretending a saga is a move.
            mailboxes_changed: false,
            contacts_changed: None,
            inverse: Vec::new(),
            arrived: None,
            reloaded: Vec::new(),
            changed: Vec::new(),
            removed: by_source.into_iter().collect(),
        })
    }

    /// Hide the targeted messages from every ordinary list until `until`. Row selection only.
    ///
    /// Local only: no queue row, the server never hears of a snooze. Reports `removed` rather than
    /// `changed` because the row leaves the list.
    pub(super) async fn snooze(
        &self,
        target: &MessageTarget,
        until: Timestamp,
    ) -> Result<Applied, CommandError> {
        let (connection, _permit) = self.connect().await?;
        let rows = match self.aim(&connection, target).await? {
            Aim::Rows(rows) => rows,
            Aim::Bulk(_) => {
                return Err(CommandError::rejected("Select the messages to snooze"));
            }
        };
        let account = rows[0].account_id;
        let ids: Vec<MessageId> = rows.iter().map(|message| message.id).collect();
        MessageRepository::new(&connection)
            .snooze(&ids, until)
            .await
            .map_err(store_failure)?;

        let mut removed: BTreeMap<MailboxId, Vec<MessageId>> = BTreeMap::new();
        for message in &rows {
            removed
                .entry(message.mailbox_id)
                .or_default()
                .push(message.id);
        }
        Ok(Applied {
            folder: None,
            rows: None,
            lasts: None,
            surfaced: false,
            account,
            kind: UndoKind::Snooze,
            count: ids.len(),
            messages: ids.clone(),
            removed: removed.into_iter().collect(),
            arrived: None,
            reloaded: Vec::new(),
            changed: Vec::new(),
            mailboxes_changed: false,
            contacts_changed: None,
            inverse: vec![Command::Unsnooze {
                target: MessageTarget::Messages(ids),
            }],
        })
    }

    /// Cancel a snooze now. Reports `reloaded` rather than `arrived`: nothing moved, the rows
    /// reappear in the folders they were already filed in.
    pub(super) async fn unsnooze(&self, target: &MessageTarget) -> Result<Applied, CommandError> {
        let (connection, _permit) = self.connect().await?;
        // A conversation row in Snoozed stands for the asleep messages, which a thread's visible
        // members leave out.
        let threads = match self.state.read(|app| app.resolve(target)) {
            Some(Resolved::Thread(thread)) => Some(vec![thread]),
            Some(Resolved::Threads(threads)) => Some(threads),
            _ => None,
        };
        let aimed = match threads {
            Some(threads) => {
                let mut ids = Vec::new();
                for thread in threads {
                    let asleep = ThreadRepository::new(&connection)
                        .snoozed_messages(thread)
                        .await
                        .map_err(store_failure)?;
                    ids.extend(asleep.into_iter().map(|row| row.id));
                }
                if ids.is_empty() {
                    return Err(CommandError::rejected("Nothing there is snoozed"));
                }
                Aim::Rows(self.rows(&connection, ids).await?)
            }
            None => self.aim(&connection, target).await?,
        };
        let rows = match aimed {
            Aim::Rows(rows) => rows,
            Aim::Bulk(_) => {
                return Err(CommandError::rejected("Select the messages to unsnooze"));
            }
        };
        let account = rows[0].account_id;
        let ids: Vec<MessageId> = rows.iter().map(|message| message.id).collect();
        MessageRepository::new(&connection)
            .unsnooze(&ids)
            .await
            .map_err(store_failure)?;

        let reloaded: Vec<MailboxId> = rows
            .iter()
            .map(|message| message.mailbox_id)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        // The way back re-snoozes each message until the time it had, grouped by that time; a
        // message that was not asleep stays awake.
        let mut asleep: BTreeMap<Timestamp, Vec<MessageId>> = BTreeMap::new();
        for message in &rows {
            if let Some(until) = message.snoozed_until {
                asleep.entry(until).or_default().push(message.id);
            }
        }
        Ok(Applied {
            folder: None,
            rows: None,
            lasts: None,
            surfaced: false,
            account,
            kind: UndoKind::Unsnooze,
            count: ids.len(),
            messages: ids,
            removed: Vec::new(),
            arrived: None,
            reloaded,
            changed: Vec::new(),
            mailboxes_changed: false,
            contacts_changed: None,
            inverse: asleep
                .into_iter()
                .map(|(until, ids)| Command::Snooze {
                    target: MessageTarget::Messages(ids),
                    until: Some(until),
                })
                .collect(),
        })
    }

    /// Put a label on the selection, or take it off (#780).
    ///
    /// Writes both the `message_labels` row the UI renders and the IMAP keyword the queue carries;
    /// either alone would be invisible to other clients or have no name or colour.
    /// `want` of `None` toggles, as `Flag` does.
    pub(super) async fn set_label(
        &self,
        target: &MessageTarget,
        label: LabelId,
        want: Option<bool>,
    ) -> Result<Applied, CommandError> {
        let (mut connection, _permit) = self.connect().await?;
        let rows = match self.aim(&connection, target).await? {
            Aim::Rows(rows) => rows,
            // A whole mailbox would need the counted shape `set_flag_set` has; nothing asks for it
            // yet.
            Aim::Bulk { .. } => {
                return Err(CommandError::rejected(
                    "Labelling a whole mailbox at once is not supported yet",
                ));
            }
        };
        let account = rows[0].account_id;

        let name = {
            let repository = LabelRepository::new(&connection);
            repository
                .get(label)
                .await
                .map_err(store_failure)?
                .ok_or_else(|| CommandError::rejected("That label no longer exists"))?
                .name
        };
        let keyword = Flag::Keyword(name);

        // A loop, not `map().collect()`: the read awaits.
        let carried: Vec<bool> = {
            let repository = LabelRepository::new(&connection);
            let mut carried = Vec::with_capacity(rows.len());
            for message in rows.iter() {
                let labels = repository
                    .for_message(message.id)
                    .await
                    .map_err(store_failure)?;
                carried.push(labels.contains(&label));
            }
            carried
        };
        let wanted = want.unwrap_or_else(|| !carried.iter().all(|has| *has));

        let touched: Vec<&Message> = rows
            .iter()
            .zip(&carried)
            .filter(|(_, has)| **has != wanted)
            .map(|(message, _)| message)
            .collect();
        if touched.is_empty() {
            return Err(CommandError::rejected("Already set"));
        }

        let one: FlagSet = std::iter::once(keyword.clone()).collect();
        let at = now();
        let transaction = connection.transaction().await.map_err(store_failure)?;
        {
            let labels = LabelRepository::new(&transaction);
            let messages = MessageRepository::new(&transaction);
            let queue = OperationQueueRepository::new(&transaction);
            for message in &touched {
                if wanted {
                    labels
                        .attach(message.id, label)
                        .await
                        .map_err(store_failure)?;
                } else {
                    labels
                        .detach(message.id, label)
                        .await
                        .map_err(store_failure)?;
                }
                let mut flags = message.flags.clone();
                if wanted {
                    flags.insert(keyword.clone());
                } else {
                    flags.remove(&keyword);
                }
                messages
                    .set_flags(message.id, &flags, FlagSource::Local)
                    .await
                    .map_err(store_failure)?;
                let operation = if wanted {
                    Operation::SetFlags { flags: one.clone() }
                } else {
                    Operation::ClearFlags { flags: one.clone() }
                };
                queue
                    .enqueue(
                        account,
                        OperationTarget::Message(message.id),
                        &operation,
                        at,
                    )
                    .await
                    .map_err(store_failure)?;
            }
        }
        transaction.commit().await.map_err(store_failure)?;

        let changed: Vec<MessageId> = touched.iter().map(|message| message.id).collect();
        // Every touched row held the opposite value, so one command takes all back.
        let inverse = Command::AddLabel {
            target: MessageTarget::Messages(changed.clone()),
            label: Some(label),
            on: Some(!wanted),
        };
        Ok(Applied {
            folder: None,
            rows: None,
            lasts: None,
            surfaced: false,
            account,
            kind: UndoKind::Label,
            count: changed.len(),
            messages: changed.clone(),
            removed: Vec::new(),
            arrived: None,
            reloaded: Vec::new(),
            changed,
            // A label is a keyword, not a move: no folder gained or lost a row.
            mailboxes_changed: false,
            contacts_changed: None,
            inverse: vec![inverse],
        })
    }

    /// Set or clear one flag across the target. `want` of `None` toggles, and over several rows
    /// that means make them agree.
    ///
    /// Across accounts it is still one decision: a unified selection arrives as one unit per
    /// account, and deciding per unit could flag one account while unflagging another (#811).
    pub(super) async fn set_flag(
        &self,
        target: &MessageTarget,
        flag: Flag,
        want: Option<bool>,
    ) -> Result<Vec<Applied>, CommandError> {
        let (mut connection, _permit) = self.connect().await?;
        match self.aim(&connection, target).await? {
            Aim::Rows(rows) => self
                .set_flag_rows(&mut connection, rows, flag, want)
                .await
                .map(|one| vec![one]),
            Aim::Bulk(units) => {
                let wanted = match want {
                    Some(wanted) => wanted,
                    None => self.agreeing_on(&connection, &units, &flag).await?,
                };
                let mut applied = Vec::with_capacity(units.len());
                let mut nothing_to_do = None;
                for unit in units {
                    match self
                        .set_flag_set(
                            &mut connection,
                            unit.set,
                            unit.account,
                            unit.from,
                            flag.clone(),
                            Some(wanted),
                        )
                        .await
                    {
                        Ok(one) => applied.push(one),
                        // This account already agreed; that is a failure only if no account had
                        // anything to do.
                        Err(CommandError::Rejected(reason)) => nothing_to_do = Some(reason),
                        Err(error) => return Err(error),
                    }
                }
                match (applied.is_empty(), nothing_to_do) {
                    (true, Some(reason)) => Err(CommandError::Rejected(reason)),
                    _ => Ok(applied),
                }
            }
        }
    }

    /// Which way a toggle over `units` goes: on, unless they all carry it. One indexed `count(*)`
    /// per unit, never a read.
    pub(super) async fn agreeing_on(
        &self,
        connection: &Checkout,
        units: &[BulkUnit],
        flag: &Flag,
    ) -> Result<bool, CommandError> {
        let column = ColumnFlag::of(flag)
            .ok_or_else(|| CommandError::rejected("That flag does not work on a whole mailbox"))?;
        let repository = MessageRepository::new(connection);
        for unit in units {
            let disagreeing = repository
                .count_set(&unit.set.clone().with_flag(column, false))
                .await
                .map_err(store_failure)?;
            if disagreeing > 0 {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Set or clear one flag across a whole mailbox without naming a row: two indexed counts and
    /// three statements.
    ///
    /// Both sides are counted: the toggle needs the disagreeing count, the toast needs the other,
    /// and together they tell an empty mailbox from one that already agrees.
    /// The queue rows are written only over the disagreeing rows, because the queue run is the undo
    /// set and `u` must not clear a flag this action never set.
    pub(super) async fn set_flag_set(
        &self,
        connection: &mut Checkout,
        set: MessageSet,
        account: AccountId,
        from: Option<MailboxId>,
        flag: Flag,
        want: Option<bool>,
    ) -> Result<Applied, CommandError> {
        // Only the two flags with a column of their own; `Flag` and `ToggleRead` are the only
        // flagging verbs.
        let column = ColumnFlag::of(&flag)
            .ok_or_else(|| CommandError::rejected("That flag does not work on a whole mailbox"))?;
        let repository = MessageRepository::new(connection);
        let carrying = |present: bool| set.clone().with_flag(column, present);
        let without = repository
            .count_set(&carrying(false))
            .await
            .map_err(store_failure)? as usize;
        let with = repository
            .count_set(&carrying(true))
            .await
            .map_err(store_failure)? as usize;
        if without + with == 0 {
            return Err(CommandError::rejected("There is nothing here to change"));
        }

        let wanted = want.unwrap_or(without > 0);
        let changing = carrying(!wanted);
        let count = if wanted { without } else { with };
        if count == 0 {
            return Err(CommandError::rejected("Already set"));
        }

        // Which folders to reload, answered now: a bulk unflag over Flagged empties its own
        // predicate, so a query after the commit would answer "no folders".
        let reloaded = match from {
            Some(from) => vec![from],
            None => MessageRepository::new(connection)
                .mailboxes_of_set(&changing)
                .await
                .map_err(store_failure)?,
        };

        let one: FlagSet = std::iter::once(flag.clone()).collect();
        let operation = if wanted {
            Operation::SetFlags { flags: one }
        } else {
            Operation::ClearFlags { flags: one }
        };
        let at = now();
        let transaction = connection.transaction().await.map_err(store_failure)?;
        // Enqueue before writing: the predicate is "the rows that disagree", and after the write
        // none do.
        let range = OperationQueueRepository::new(&transaction)
            .enqueue_set(account, &changing, &operation, at)
            .await
            .map_err(store_failure)?
            .ok_or_else(|| CommandError::rejected("Already set"))?;
        MessageRepository::new(&transaction)
            .set_flag_on_set(&changing, column, wanted)
            .await
            .map_err(store_failure)?;
        transaction.commit().await.map_err(store_failure)?;

        let target = MessageTarget::Batch {
            range,
            account,
            from,
        };
        let inverse = match flag {
            Flag::Seen => Command::ToggleRead {
                target,
                unread: Some(wanted),
            },
            _ => Command::Flag {
                target,
                flagged: Some(!wanted),
            },
        };
        Ok(Applied {
            folder: None,
            rows: None,
            lasts: None,
            surfaced: false,
            account,
            kind: kind_for(&flag, wanted).await,
            messages: Vec::new(),
            count,
            removed: Vec::new(),
            arrived: None,
            reloaded,
            changed: Vec::new(),
            mailboxes_changed: false,
            contacts_changed: None,
            inverse: vec![inverse],
        })
    }

    pub(super) async fn set_flag_rows(
        &self,
        connection: &mut Checkout,
        rows: Vec<Message>,
        flag: Flag,
        want: Option<bool>,
    ) -> Result<Applied, CommandError> {
        let account = rows[0].account_id;
        let wanted =
            want.unwrap_or_else(|| !rows.iter().all(|message| message.flags.contains(&flag)));

        let touched: Vec<&Message> = rows
            .iter()
            .filter(|message| message.flags.contains(&flag) != wanted)
            .collect();
        if touched.is_empty() {
            return Err(CommandError::rejected("Already set"));
        }

        let at = now();
        // Rows, queue entries and thread recompute are `postio-storage`'s half (ADR 0028); this
        // side owns the transaction.
        let transaction = connection.transaction().await.map_err(store_failure)?;
        let siblings =
            postio_storage::actions::set_flag(&transaction, account, &touched, &flag, wanted, at)
                .await
                .map_err(store_failure)?;
        transaction.commit().await.map_err(store_failure)?;

        let changed: Vec<MessageId> = touched.iter().map(|message| message.id).collect();
        // Repaint wider than the change: a list row is its conversation's representative and
        // `pages_holding` matches row ids, so a sibling marked read left the row unread (#754). The
        // inverse and queue stay as wide as the touch.
        let mut repaint = changed.clone();
        repaint.extend(siblings);
        repaint.sort_unstable();
        repaint.dedup();
        let inverse = match flag {
            Flag::Seen => Command::ToggleRead {
                target: MessageTarget::Messages(changed.clone()),
                unread: Some(wanted),
            },
            _ => Command::Flag {
                target: MessageTarget::Messages(changed.clone()),
                flagged: Some(!wanted),
            },
        };
        Ok(Applied {
            folder: None,
            rows: Some(conversations(touched.iter().copied())),
            lasts: None,
            surfaced: false,
            account,
            kind: kind_for(&flag, wanted).await,
            count: changed.len(),
            messages: changed,
            removed: Vec::new(),
            arrived: None,
            reloaded: Vec::new(),
            changed: repaint,
            mailboxes_changed: false,
            contacts_changed: None,
            inverse: vec![inverse],
        })
    }
}

async fn kind_for(flag: &Flag, wanted: bool) -> UndoKind {
    match (flag, wanted) {
        (Flag::Seen, true) => UndoKind::MarkRead,
        (Flag::Seen, false) => UndoKind::MarkUnread,
        (_, true) => UndoKind::Flag,
        (_, false) => UndoKind::Unflag,
    }
}
