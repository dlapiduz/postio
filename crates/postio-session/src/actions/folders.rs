//! Folder management verbs: role mapping, create, rename, delete, and restore.

use super::*;

impl Actions {
    /// Settle a draft whose send could not be confirmed: it did arrive (ADR 0021 Decision 3, #674).
    ///
    /// `None` means the draft the list is on.
    /// Point one of `account`'s roles at the folder at `path`, or back to automatic (ADR 0035).
    ///
    /// One transaction: the chosen row takes the role and every other row wearing it goes back to
    /// `Regular` (#964). Back to automatic clears the map and leaves the rows as they are. Mail is
    /// never moved (#164).
    pub(super) async fn map_mailbox_role(
        &self,
        account: Option<AccountId>,
        role: Option<MailboxRole>,
        path: Option<&str>,
    ) -> Result<Applied, CommandError> {
        let Some(account) = account else {
            return Err(CommandError::rejected("Pick an account first"));
        };
        let Some(role) = role else {
            return Err(CommandError::rejected("Pick a role to map"));
        };
        if !role.is_special() || matches!(role, MailboxRole::Inbox | MailboxRole::Flagged) {
            return Err(CommandError::rejected(
                "That is not a role a folder can be mapped to",
            ));
        }

        let (mut connection, _permit) = self.connect().await?;
        let previous = MailboxRoleRepository::new(&connection)
            .for_account(account)
            .await
            .map_err(store_failure)?
            .into_iter()
            .find(|(mapped, _)| *mapped == role)
            .map(|(_, path)| path);
        if previous.as_deref() == path {
            return Err(CommandError::rejected("Already mapped there"));
        }

        let transaction = connection.transaction().await.map_err(store_failure)?;
        let roles = MailboxRoleRepository::new(&transaction);
        let mailboxes = MailboxRepository::new(&transaction);
        match path {
            Some(path) => {
                let chosen = mailboxes
                    .by_path(account, path)
                    .await
                    .map_err(store_failure)?
                    .filter(|mailbox| mailbox.selectable)
                    .ok_or_else(|| CommandError::rejected("This account has no such folder"))?;
                roles
                    .set(account, role, path)
                    .await
                    .map_err(store_failure)?;
                for mut mailbox in mailboxes
                    .list_for_account(account)
                    .await
                    .map_err(store_failure)?
                {
                    let wanted = if mailbox.id == chosen.id {
                        role
                    } else if mailbox.role == role {
                        MailboxRole::Regular
                    } else {
                        continue;
                    };
                    if mailbox.role != wanted {
                        mailbox.role = wanted;
                        mailboxes.update(&mailbox).await.map_err(store_failure)?;
                    }
                }
            }
            None => roles.clear(account, role).await.map_err(store_failure)?,
        }
        transaction.commit().await.map_err(store_failure)?;

        Ok(Applied {
            folder: None,
            rows: None,
            lasts: None,
            surfaced: false,
            account,
            kind: UndoKind::MapMailboxRole,
            count: 1,
            messages: Vec::new(),
            removed: Vec::new(),
            arrived: None,
            reloaded: Vec::new(),
            changed: Vec::new(),
            mailboxes_changed: true,
            contacts_changed: None,
            inverse: vec![Command::MapMailboxRole {
                account: Some(account),
                role: Some(role),
                path: previous,
            }],
        })
    }

    pub(super) async fn create_folder(
        &self,
        account: Option<AccountId>,
        parent: Option<MailboxId>,
        name: Option<&str>,
    ) -> Result<Applied, CommandError> {
        let Some(account) = account else {
            return Err(CommandError::rejected("Pick an account first"));
        };
        let Some(name) = name.map(str::trim).filter(|name| !name.is_empty()) else {
            return Err(CommandError::rejected("A new folder needs a name"));
        };
        let (mut connection, _permit) = self.connect().await?;
        let transaction = connection.transaction().await.map_err(store_failure)?;
        let mailboxes = MailboxRepository::new(&transaction);
        let existing = mailboxes
            .list_for_account(account)
            .await
            .map_err(store_failure)?;
        let parent_row = match parent {
            None => None,
            Some(id) => Some(
                existing
                    .iter()
                    .find(|mailbox| mailbox.id == id)
                    .ok_or_else(|| CommandError::rejected("This account has no such folder"))?,
            ),
        };
        let delimiter = parent_row
            .and_then(|parent| parent.delimiter)
            .or_else(|| {
                existing
                    .iter()
                    .find(|mailbox| mailbox.role == MailboxRole::Inbox)
                    .and_then(|inbox| inbox.delimiter)
            })
            .unwrap_or('/');
        if name.contains(delimiter) {
            return Err(CommandError::rejected(format!(
                "A folder's name cannot hold \"{delimiter}\""
            )));
        }
        if parent_row.is_none() && MailboxRole::guess_from_name(name).is_special() {
            return Err(CommandError::rejected("That name is a special folder's"));
        }
        let path = match parent_row {
            Some(parent) => format!("{}{delimiter}{name}", parent.path),
            None => name.to_owned(),
        };
        if existing
            .iter()
            .any(|mailbox| mailbox.path.eq_ignore_ascii_case(&path))
        {
            return Err(CommandError::rejected("There is a folder by that name"));
        }
        let mut folder = postio_model::Mailbox::new(account, &path, Some(delimiter));
        folder.role = MailboxRole::Regular;
        folder.parent_id = parent;
        folder.pending_create = true;
        let id = mailboxes.create(&mut folder).await.map_err(store_failure)?;
        OperationQueueRepository::new(&transaction)
            .enqueue(
                account,
                OperationTarget::Mailbox(id),
                &Operation::CreateMailbox { mailbox: id },
                now(),
            )
            .await
            .map_err(store_failure)?;
        transaction.commit().await.map_err(store_failure)?;
        Ok(Applied {
            folder: None,
            rows: None,
            lasts: None,
            surfaced: false,
            account,
            kind: UndoKind::CreateFolder,
            count: 1,
            messages: Vec::new(),
            removed: Vec::new(),
            arrived: None,
            reloaded: Vec::new(),
            changed: Vec::new(),
            mailboxes_changed: true,
            contacts_changed: None,
            inverse: vec![Command::DeleteFolder { mailbox: Some(id) }],
        })
    }

    pub(super) async fn rename_folder(
        &self,
        mailbox: Option<MailboxId>,
        name: Option<&str>,
    ) -> Result<Applied, CommandError> {
        let Some(mailbox) = mailbox else {
            return Err(CommandError::rejected("Pick a folder first"));
        };
        let Some(name) = name.map(str::trim).filter(|name| !name.is_empty()) else {
            return Err(CommandError::rejected("A folder needs a name"));
        };
        let (mut connection, _permit) = self.connect().await?;
        let transaction = connection.transaction().await.map_err(store_failure)?;
        let mailboxes = MailboxRepository::new(&transaction);
        let folder = mailboxes
            .get(mailbox)
            .await
            .map_err(store_failure)?
            .ok_or_else(|| CommandError::rejected("That folder is gone already"))?;
        let existing = mailboxes
            .list_for_account(folder.account_id)
            .await
            .map_err(store_failure)?;
        if folder.role != MailboxRole::Regular {
            return Err(CommandError::rejected("A special folder keeps its name"));
        }
        let mut ancestor = folder.parent_id;
        while let Some(parent) = ancestor.and_then(|id| existing.iter().find(|row| row.id == id)) {
            if matches!(parent.role, MailboxRole::Trash | MailboxRole::Junk) {
                return Err(CommandError::rejected(
                    "A folder in Trash or Junk keeps its name",
                ));
            }
            ancestor = parent.parent_id;
        }
        let delimiter = folder.delimiter.unwrap_or('/');
        if name.contains(delimiter) {
            return Err(CommandError::rejected(format!(
                "A folder's name cannot hold \"{delimiter}\""
            )));
        }
        let parent_path = folder
            .path
            .rsplit_once(delimiter)
            .map(|(parent, _)| parent.to_owned());
        if parent_path.is_none() && MailboxRole::guess_from_name(name).is_special() {
            return Err(CommandError::rejected("That name is a special folder's"));
        }
        let path = match &parent_path {
            Some(parent) => format!("{parent}{delimiter}{name}"),
            None => name.to_owned(),
        };
        if path == folder.path {
            return Err(CommandError::rejected("That is its name already"));
        }
        if existing
            .iter()
            .any(|row| row.id != folder.id && row.path.eq_ignore_ascii_case(&path))
        {
            return Err(CommandError::rejected("There is a folder by that name"));
        }

        let queue = OperationQueueRepository::new(&transaction);
        let queued = match &folder.pending_rename {
            Some(_) => match queue
                .pending_for(OperationTarget::Mailbox(mailbox))
                .await
                .map_err(store_failure)?
            {
                Some(row)
                    if row.state == OperationState::Pending
                        && matches!(row.operation, Operation::RenameMailbox { .. }) =>
                {
                    Some(row.id)
                }
                _ => {
                    return Err(CommandError::rejected(
                        "The server is renaming it now; try again in a moment",
                    ));
                }
            },
            None => None,
        };
        let inside = format!("{}{delimiter}", folder.path);
        for row in existing
            .iter()
            .filter(|row| row.id == folder.id || row.path.starts_with(&inside))
        {
            let mut renamed = row.clone();
            renamed.path = format!("{path}{}", &row.path[folder.path.len()..]);
            if row.id == folder.id {
                renamed.name = name.to_owned();
            }
            renamed.pending_rename = match (&row.pending_rename, row.pending_create) {
                (_, true) => None,
                (Some(server), false) => Some(server.clone()),
                (None, false) => Some(row.path.clone()),
            }
            .filter(|server| *server != renamed.path);
            mailboxes.update(&renamed).await.map_err(store_failure)?;
        }
        match queued {
            Some(id) if folder.pending_rename.as_deref() == Some(path.as_str()) => {
                queue.delete(id).await.map_err(store_failure)?;
            }
            Some(_) => {}
            None if folder.pending_create => {}
            None => {
                queue
                    .enqueue(
                        folder.account_id,
                        OperationTarget::Mailbox(mailbox),
                        &Operation::RenameMailbox {
                            mailbox,
                            from: folder.path.clone(),
                        },
                        now(),
                    )
                    .await
                    .map_err(store_failure)?;
            }
        }
        transaction.commit().await.map_err(store_failure)?;
        Ok(Applied {
            folder: None,
            rows: None,
            lasts: None,
            surfaced: false,
            account: folder.account_id,
            kind: UndoKind::RenameFolder,
            count: 1,
            messages: Vec::new(),
            removed: Vec::new(),
            arrived: None,
            reloaded: Vec::new(),
            changed: Vec::new(),
            mailboxes_changed: true,
            contacts_changed: None,
            inverse: vec![Command::RenameFolder {
                mailbox: Some(mailbox),
                name: Some(folder.name),
            }],
        })
    }

    pub(super) async fn delete_folder(
        &self,
        mailbox: Option<MailboxId>,
    ) -> Result<Applied, CommandError> {
        let Some(mailbox) = mailbox else {
            return Err(CommandError::rejected("Pick a folder first"));
        };
        let (mut connection, _permit) = self.connect().await?;
        let transaction = connection.transaction().await.map_err(store_failure)?;
        let mailboxes = MailboxRepository::new(&transaction);
        let mut folder = mailboxes
            .get(mailbox)
            .await
            .map_err(store_failure)?
            .filter(|folder| !folder.pending_delete)
            .ok_or_else(|| CommandError::rejected("That folder is gone already"))?;
        if folder.role.is_special() {
            return Err(CommandError::rejected("A special folder stays"));
        }
        if folder.pending_rename.is_some() {
            return Err(CommandError::rejected(
                "The server is renaming it now; try again in a moment",
            ));
        }
        let queue = OperationQueueRepository::new(&transaction);
        let under = format!("{}{}", folder.path, folder.delimiter.unwrap_or('/'));
        let has_subfolders = mailboxes
            .list_for_account(folder.account_id)
            .await
            .map_err(store_failure)?
            .iter()
            .any(|other| other.parent_id == Some(mailbox) || other.path.starts_with(&under));
        let far = now() + jiff::SignedDuration::from_hours(24 * 365);
        let queued_into = queue
            .pending(folder.account_id, far)
            .await
            .map_err(store_failure)?
            .iter()
            .any(|row| lands_in(&row.operation, mailbox));
        if has_subfolders
            || queued_into
            || mailboxes
                .holds_messages(mailbox)
                .await
                .map_err(store_failure)?
        {
            return Err(CommandError::rejected(postio_ui::places::NOT_EMPTY));
        }
        let inverse = Command::RestoreFolder {
            mailbox,
            account: folder.account_id,
            path: folder.path.clone(),
            delimiter: folder.delimiter,
            parent: folder.parent_id,
        };
        if folder.pending_create {
            mailboxes.delete(mailbox).await.map_err(store_failure)?;
        } else {
            folder.pending_delete = true;
            mailboxes.update(&folder).await.map_err(store_failure)?;
            queue
                .enqueue(
                    folder.account_id,
                    OperationTarget::Mailbox(mailbox),
                    &Operation::DeleteMailbox { mailbox },
                    now(),
                )
                .await
                .map_err(store_failure)?;
        }
        transaction.commit().await.map_err(store_failure)?;
        Ok(folder_changed(
            folder.account_id,
            UndoKind::DeleteFolder,
            vec![inverse],
        ))
    }

    pub(super) async fn restore_folder(
        &self,
        mailbox: MailboxId,
        account: AccountId,
        path: &str,
        delimiter: Option<char>,
        parent: Option<MailboxId>,
    ) -> Result<Applied, CommandError> {
        let (mut connection, _permit) = self.connect().await?;
        let transaction = connection.transaction().await.map_err(store_failure)?;
        let mailboxes = MailboxRepository::new(&transaction);
        let queue = OperationQueueRepository::new(&transaction);
        match mailboxes.get(mailbox).await.map_err(store_failure)? {
            Some(mut folder) => {
                if let Some(queued) = queue
                    .pending_for(OperationTarget::Mailbox(mailbox))
                    .await
                    .map_err(store_failure)?
                    .filter(|queued| matches!(queued.operation, Operation::DeleteMailbox { .. }))
                {
                    queue.delete(queued.id).await.map_err(store_failure)?;
                }
                folder.pending_delete = false;
                mailboxes.update(&folder).await.map_err(store_failure)?;
            }
            None => {
                if mailboxes
                    .by_path(account, path)
                    .await
                    .map_err(store_failure)?
                    .is_some()
                {
                    return Err(CommandError::rejected("There is a folder by that name"));
                }
                let mut folder = postio_model::Mailbox::new(account, path, delimiter);
                folder.id = mailbox;
                folder.role = MailboxRole::Regular;
                folder.parent_id = parent;
                folder.pending_create = true;
                mailboxes
                    .recreate(&mut folder)
                    .await
                    .map_err(store_failure)?;
                queue
                    .enqueue(
                        account,
                        OperationTarget::Mailbox(mailbox),
                        &Operation::CreateMailbox { mailbox },
                        now(),
                    )
                    .await
                    .map_err(store_failure)?;
            }
        }
        transaction.commit().await.map_err(store_failure)?;
        Ok(folder_changed(
            account,
            UndoKind::DeleteFolder,
            vec![Command::DeleteFolder {
                mailbox: Some(mailbox),
            }],
        ))
    }
}

pub(super) async fn account_of(
    connection: &Checkout,
    mailbox: MailboxId,
) -> Result<AccountId, CommandError> {
    Ok(MailboxRepository::new(connection)
        .get(mailbox)
        .await
        .map_err(store_failure)?
        .ok_or_else(|| CommandError::rejected("That folder is no longer here"))?
        .account_id)
}

fn lands_in(operation: &Operation, folder: MailboxId) -> bool {
    match operation {
        Operation::Move { to, .. } => *to == folder,
        Operation::Delete { trash, .. } => *trash == folder,
        Operation::Append { mailbox, .. } | Operation::SaveDraft { mailbox } => *mailbox == folder,
        _ => false,
    }
}

fn folder_changed(account: AccountId, kind: UndoKind, inverse: Vec<Command>) -> Applied {
    Applied {
        folder: None,
        rows: None,
        lasts: None,
        surfaced: false,
        account,
        kind,
        count: 1,
        messages: Vec::new(),
        removed: Vec::new(),
        arrived: None,
        reloaded: Vec::new(),
        changed: Vec::new(),
        mailboxes_changed: true,
        contacts_changed: None,
        inverse,
    }
}
