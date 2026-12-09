//! Contact, address, arrival rule, and group verbs.

use super::*;

impl Actions {
    /// A join, split, deletion or new person changes which addresses people own: tell the filing
    /// pass and Focus's tasks again (ADR 0048).
    pub(super) async fn rules_follow_people(&self) {
        if self.focus.is_on()
            && let Err(reason) = self.focus.refresh(&self.database).await
        {
            tracing::warn!(%reason, "could not follow a change to who owns what: {reason}");
        }
    }

    /// Join people, or take a join back. The store's receipt is the inverse, so taking it back is
    /// exact.
    pub(super) async fn join_contacts(
        &self,
        action: &ContactJoinAction,
    ) -> Result<Applied, CommandError> {
        let (connection, _permit) = self.connect().await?;
        let contacts = ContactRepository::new(&connection);
        match action {
            ContactJoinAction::Ask => Err(CommandError::rejected("Pick the people to join")),
            ContactJoinAction::Join {
                into,
                others,
                name,
                organization,
            } => {
                if others.is_empty() {
                    return Err(CommandError::rejected("Pick at least two people to join"));
                }
                if name.trim().is_empty() {
                    return Err(CommandError::rejected("A joined contact needs a name"));
                }
                let receipt = contacts
                    .join(*into, others, name.trim(), organization.as_deref())
                    .await
                    .map_err(contact_failure)?;
                Ok(contacts_applied(
                    UndoKind::JoinContacts,
                    true,
                    vec![Command::ContactJoin {
                        action: ContactJoinAction::Unjoin(receipt),
                    }],
                ))
            }
            ContactJoinAction::Unjoin(receipt) => {
                contacts.unjoin(receipt).await.map_err(contact_failure)?;
                Ok(contacts_applied(UndoKind::JoinContacts, true, Vec::new()))
            }
        }
    }

    pub(super) async fn contact_address(
        &self,
        action: &ContactAddressAction,
    ) -> Result<Applied, CommandError> {
        let (connection, _permit) = self.connect().await?;
        let contacts = ContactRepository::new(&connection);
        match action {
            ContactAddressAction::Ask => Err(CommandError::rejected("Type the address to add")),
            ContactAddressAction::Add { person, address } => {
                // A deleted person's address moves without asking, and undo gives it back.
                let before = contacts
                    .by_address(&address.address)
                    .await
                    .map_err(store_failure)?
                    .map(|owner| (owner.id, owner.state));
                let added = contacts
                    .add_address(*person, address)
                    .await
                    .map_err(contact_failure)?;
                let back = match before {
                    Some((owner, state)) => {
                        let emptied = contacts
                            .get(owner)
                            .await
                            .map_err(store_failure)?
                            .filter(|now| now.addresses.is_empty())
                            .map(|_| state);
                        Command::ContactAddAddress {
                            action: ContactAddressAction::Put {
                                address: added,
                                to: Some(owner),
                                revive: emptied,
                            },
                        }
                    }
                    None => Command::ContactAddAddress {
                        action: ContactAddressAction::Put {
                            address: added,
                            to: None,
                            revive: None,
                        },
                    },
                };
                Ok(contacts_applied(UndoKind::ContactAddress, true, vec![back]))
            }
            ContactAddressAction::Put {
                address,
                to,
                revive,
            } => {
                let moved = match to {
                    Some(to) => contacts.move_address(*address, *to, *revive).await,
                    None => contacts.release_address(*address).await,
                }
                .map_err(contact_failure)?;
                let back = Command::ContactAddAddress {
                    action: ContactAddressAction::Put {
                        address: *address,
                        to: moved.previous,
                        revive: moved.emptied,
                    },
                };
                Ok(contacts_applied(UndoKind::ContactAddress, true, vec![back]))
            }
        }
    }

    pub(super) async fn detach_address(&self, address: AddressId) -> Result<Applied, CommandError> {
        let (connection, _permit) = self.connect().await?;
        let contacts = ContactRepository::new(&connection);
        let original = contacts
            .owner_of_address(address)
            .await
            .map_err(contact_failure)?
            .ok_or_else(|| CommandError::rejected("That address belongs to nobody"))?;
        contacts
            .detach_address(address)
            .await
            .map_err(contact_failure)?;
        Ok(contacts_applied(
            UndoKind::DetachAddress,
            true,
            vec![Command::ContactAddAddress {
                action: ContactAddressAction::Put {
                    address,
                    to: Some(original),
                    revive: None,
                },
            }],
        ))
    }

    pub(super) async fn set_preferred(
        &self,
        person: ContactId,
        address: AddressId,
    ) -> Result<Applied, CommandError> {
        let (connection, _permit) = self.connect().await?;
        let previous = ContactRepository::new(&connection)
            .set_preferred(person, address)
            .await
            .map_err(contact_failure)?;
        Ok(contacts_applied(
            UndoKind::PreferredAddress,
            false,
            vec![Command::ContactSetPreferred {
                person: Some(person),
                address: Some(previous),
            }],
        ))
    }

    /// Make a person the user typed in. Undo gives each address back to whoever had it.
    pub(super) async fn new_contact(
        &self,
        action: &ContactNewAction,
    ) -> Result<Applied, CommandError> {
        let ContactNewAction::Create { name, addresses } = action else {
            return Err(CommandError::rejected("Type a name and an address"));
        };
        if addresses.is_empty() {
            return Err(CommandError::rejected("A contact needs an address"));
        }
        let (connection, _permit) = self.connect().await?;
        let contacts = ContactRepository::new(&connection);
        let mut before = Vec::with_capacity(addresses.len());
        for address in addresses {
            before.push(
                contacts
                    .by_address(&address.address)
                    .await
                    .map_err(store_failure)?
                    .map(|owner| (owner.id, owner.state)),
            );
        }
        let person = contacts
            .create(name.as_deref(), addresses)
            .await
            .map_err(contact_failure)?;
        let mut inverse = Vec::with_capacity(addresses.len());
        for (address, before) in addresses.iter().zip(before) {
            let Some(id) = contacts
                .get(person)
                .await
                .map_err(store_failure)?
                .and_then(|made| {
                    made.addresses
                        .iter()
                        .find(|a| a.address.address.eq_ignore_ascii_case(&address.address))
                        .map(|a| a.id)
                })
            else {
                continue;
            };
            let back = match before {
                Some((owner, state)) => {
                    let emptied = contacts
                        .get(owner)
                        .await
                        .map_err(store_failure)?
                        .filter(|now| now.addresses.is_empty())
                        .map(|_| state);
                    ContactAddressAction::Put {
                        address: id,
                        to: Some(owner),
                        revive: emptied,
                    }
                }
                None => ContactAddressAction::Put {
                    address: id,
                    to: None,
                    revive: None,
                },
            };
            inverse.push(Command::ContactAddAddress { action: back });
        }
        Ok(contacts_applied(UndoKind::CreateContact, true, inverse))
    }

    pub(super) async fn edit_contact(
        &self,
        action: &ContactEditAction,
    ) -> Result<Applied, CommandError> {
        let (connection, _permit) = self.connect().await?;
        let contacts = ContactRepository::new(&connection);
        match action {
            ContactEditAction::Ask => Err(CommandError::rejected("Choose someone to edit")),
            ContactEditAction::Edit { person, edit } => {
                let prior = contacts
                    .edit(*person, edit)
                    .await
                    .map_err(contact_failure)?;
                Ok(contacts_applied(
                    UndoKind::EditContact,
                    true,
                    vec![Command::ContactEdit {
                        action: ContactEditAction::Put {
                            person: *person,
                            fields: prior,
                        },
                    }],
                ))
            }
            ContactEditAction::Switch {
                address,
                switch,
                on,
            } => {
                use postio_storage::repository::ContactSettingsRepository;
                let person = contacts
                    .by_address(address.trim())
                    .await
                    .map_err(contact_failure)?
                    .ok_or_else(|| CommandError::rejected("That is not someone in your mail"))?
                    .id;
                let settings = ContactSettingsRepository::new(&connection);
                let mut held = settings.get(person).await.map_err(contact_failure)?;
                let was = switch.is_on(&held);
                switch.set(&mut held, *on);
                settings.put(person, &held).await.map_err(contact_failure)?;
                Ok(contacts_applied(
                    UndoKind::ContactArrival,
                    false,
                    vec![Command::ContactEdit {
                        action: ContactEditAction::Switch {
                            address: address.clone(),
                            switch: *switch,
                            on: was,
                        },
                    }],
                ))
            }
            ContactEditAction::AddSender { address, details } => {
                let person = contacts
                    .by_address(address.trim())
                    .await
                    .map_err(contact_failure)?
                    .ok_or_else(|| CommandError::rejected("That is not someone in your mail"))?
                    .id;
                let prior = contacts
                    .add_sender(person, details)
                    .await
                    .map_err(contact_failure)?;
                Ok(contacts_applied(
                    UndoKind::CreateContact,
                    true,
                    vec![Command::ContactEdit {
                        action: ContactEditAction::RestoreSender { person, prior },
                    }],
                ))
            }
            ContactEditAction::RestoreSender { person, prior } => {
                contacts
                    .restore_sender(*person, prior)
                    .await
                    .map_err(contact_failure)?;
                Ok(contacts_applied(UndoKind::EditContact, true, Vec::new()))
            }
            ContactEditAction::Detail {
                address,
                kind,
                value,
                keep,
            } => {
                let person = contacts
                    .by_address(address.trim())
                    .await
                    .map_err(contact_failure)?
                    .ok_or_else(|| CommandError::rejected("That is not someone in your mail"))?
                    .id;
                let was = contacts
                    .details(person)
                    .await
                    .map_err(contact_failure)?
                    .into_iter()
                    .find(|d| d.kind == *kind && &d.value == value)
                    .map(|d| d.added);
                contacts
                    .set_detail(person, *kind, value, *keep)
                    .await
                    .map_err(contact_failure)?;
                Ok(contacts_applied(
                    UndoKind::EditContact,
                    false,
                    vec![Command::ContactEdit {
                        action: ContactEditAction::Detail {
                            address: address.clone(),
                            kind: *kind,
                            value: value.clone(),
                            keep: was,
                        },
                    }],
                ))
            }
            ContactEditAction::Ignore { address, ignored } => {
                use postio_storage::repository::ContactSettingsRepository;
                let person = contacts
                    .by_address(address.trim())
                    .await
                    .map_err(contact_failure)?
                    .ok_or_else(|| CommandError::rejected("That is not someone in your mail"))?
                    .id;
                let settings = ContactSettingsRepository::new(&connection);
                let mut held = settings.get(person).await.map_err(contact_failure)?;
                let was = std::mem::replace(&mut held.ignored, *ignored);
                settings.put(person, &held).await.map_err(contact_failure)?;
                Ok(contacts_applied(
                    UndoKind::ContactArrival,
                    false,
                    vec![Command::ContactEdit {
                        action: ContactEditAction::Ignore {
                            address: address.clone(),
                            ignored: was,
                        },
                    }],
                ))
            }
            ContactEditAction::Save { person, form } => {
                let saved = contacts
                    .save_form(*person, form)
                    .await
                    .map_err(contact_failure)?;
                let (kind, inverse) = match saved.prior {
                    Some(prior) => (
                        UndoKind::EditContact,
                        Command::ContactEdit {
                            action: ContactEditAction::Save {
                                person: Some(saved.person),
                                form: Box::new(prior),
                            },
                        },
                    ),
                    None => (
                        UndoKind::CreateContact,
                        Command::ContactDelete {
                            person: Some(saved.person),
                            group: None,
                        },
                    ),
                };
                Ok(contacts_applied(kind, true, vec![inverse]))
            }
            ContactEditAction::Put { person, fields } => {
                contacts
                    .put_fields(*person, fields)
                    .await
                    .map_err(contact_failure)?;
                Ok(contacts_applied(UndoKind::EditContact, true, Vec::new()))
            }
        }
    }

    pub(super) async fn set_arrival(
        &self,
        address: &str,
        arrival: Option<postio_model::ContactArrival>,
    ) -> Result<Applied, CommandError> {
        use postio_storage::repository::ContactSettingsRepository;
        let (connection, _permit) = self.connect().await?;
        let person = ContactRepository::new(&connection)
            .by_address(address.trim())
            .await
            .map_err(contact_failure)?
            .ok_or_else(|| CommandError::rejected("That is not someone in your mail"))?
            .id;
        let settings = ContactSettingsRepository::new(&connection);
        let mut held = settings.get(person).await.map_err(contact_failure)?;
        let prior = std::mem::replace(&mut held.arrival, arrival);
        settings.put(person, &held).await.map_err(contact_failure)?;
        Ok(contacts_applied(
            UndoKind::ContactArrival,
            false,
            vec![Command::ContactSetArrival {
                address: address.to_owned(),
                arrival: prior,
            }],
        ))
    }

    pub(super) async fn block_sweep(&self, address: &str) -> Result<Vec<Applied>, CommandError> {
        let by_account = {
            let (connection, _permit) = self.connect().await?;
            let contacts = ContactRepository::new(&connection);
            let person = contacts
                .by_address(address.trim())
                .await
                .map_err(contact_failure)?
                .ok_or_else(|| CommandError::rejected("That is not someone in your mail"))?
                .id;
            contacts
                .inbox_mail_from(person)
                .await
                .map_err(store_failure)?
        };
        let mut applied = Vec::new();
        for (account, messages) in by_account {
            let folder = {
                let (mut connection, _permit) = self.connect().await?;
                let transaction = connection.transaction().await.map_err(store_failure)?;
                let folder = postio_storage::actions::blocked_folder(&transaction, account, now())
                    .await
                    .map_err(store_failure)?;
                transaction.commit().await.map_err(store_failure)?;
                folder
            };
            let mut moved = self
                .relocate(
                    &MessageTarget::Messages(messages),
                    Destination::Mailbox(folder),
                    UndoKind::Move,
                )
                .await?;
            for one in &mut moved {
                one.mailboxes_changed = true;
            }
            applied.extend(moved);
        }
        if applied.is_empty() {
            return Err(CommandError::rejected("Nothing from them is in the inbox"));
        }
        Ok(applied)
    }

    pub(super) async fn delete_contact(&self, person: ContactId) -> Result<Applied, CommandError> {
        let (connection, _permit) = self.connect().await?;
        let was = ContactRepository::new(&connection)
            .delete(person)
            .await
            .map_err(contact_failure)?;
        Ok(contacts_applied(
            UndoKind::DeleteContact,
            true,
            vec![Command::ContactRestore {
                person: Some(person),
                state: Some(was),
            }],
        ))
    }

    pub(super) async fn restore_contact(
        &self,
        person: ContactId,
        state: ContactState,
    ) -> Result<Applied, CommandError> {
        let (connection, _permit) = self.connect().await?;
        ContactRepository::new(&connection)
            .restore(person, state)
            .await
            .map_err(contact_failure)?;
        Ok(contacts_applied(
            UndoKind::RestoreContact,
            true,
            vec![Command::ContactDelete {
                person: Some(person),
                group: None,
            }],
        ))
    }

    pub(super) async fn new_group(
        &self,
        action: &ContactGroupNewAction,
    ) -> Result<Applied, CommandError> {
        let (connection, _permit) = self.connect().await?;
        let groups = ContactGroupRepository::new(&connection);
        let id = match action {
            ContactGroupNewAction::Ask => return Err(CommandError::rejected("Name the group")),
            ContactGroupNewAction::Create { name, members } => {
                let name = name.trim();
                if name.is_empty() {
                    return Err(CommandError::rejected("A group needs a name"));
                }
                let mut group = postio_model::ContactGroup::new(name, Timestamp::now());
                let id = groups.create(&mut group).await.map_err(contact_failure)?;
                groups
                    .add_members(id, members)
                    .await
                    .map_err(store_failure)?;
                id
            }
            ContactGroupNewAction::Restore { group, members } => {
                groups
                    .restore(group, members)
                    .await
                    .map_err(contact_failure)?;
                group.id
            }
        };
        Ok(contacts_applied(
            UndoKind::CreateGroup,
            false,
            vec![Command::ContactDelete {
                person: None,
                group: Some(id),
            }],
        ))
    }

    pub(super) async fn rename_group(
        &self,
        group: ContactGroupId,
        name: &str,
    ) -> Result<Applied, CommandError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(CommandError::rejected("A group needs a name"));
        }
        let (connection, _permit) = self.connect().await?;
        let groups = ContactGroupRepository::new(&connection);
        let before = groups
            .get(group)
            .await
            .map_err(store_failure)?
            .ok_or_else(|| CommandError::rejected("That group is no longer here"))?;
        groups
            .set_name(group, name)
            .await
            .map_err(contact_failure)?;
        Ok(contacts_applied(
            UndoKind::RenameGroup,
            false,
            vec![Command::ContactGroupRename {
                group: Some(group),
                name: Some(before.name),
            }],
        ))
    }

    pub(super) async fn delete_group(
        &self,
        group: ContactGroupId,
    ) -> Result<Applied, CommandError> {
        let (connection, _permit) = self.connect().await?;
        let (group, members) = ContactGroupRepository::new(&connection)
            .remove(group)
            .await
            .map_err(store_failure)?
            .ok_or_else(|| CommandError::rejected("That group is no longer here"))?;
        Ok(contacts_applied(
            UndoKind::DeleteGroup,
            false,
            vec![Command::ContactGroupNew {
                action: ContactGroupNewAction::Restore { group, members },
            }],
        ))
    }

    pub(super) async fn group_members(
        &self,
        group: ContactGroupId,
        people: &[ContactId],
        add: bool,
    ) -> Result<Applied, CommandError> {
        if people.is_empty() {
            return Err(CommandError::rejected("Choose someone first"));
        }
        let (connection, _permit) = self.connect().await?;
        let groups = ContactGroupRepository::new(&connection);
        let changed = if add {
            groups.add_members(group, people).await
        } else {
            groups.remove_members(group, people).await
        }
        .map_err(store_failure)?;
        let inverse = if add {
            Command::ContactGroupRemove {
                group: Some(group),
                people: changed,
            }
        } else {
            Command::ContactGroupAdd {
                group: Some(group),
                people: changed,
            }
        };
        Ok(contacts_applied(
            UndoKind::GroupMembers,
            false,
            vec![inverse],
        ))
    }
}

/// A change to the address book, as a unit undo can hold. Recorded as a bulk unit of one so two in
/// a burst never coalesce: joins depend on one another and replaying both inverses together would
/// reorder them.
pub(super) fn contacts_applied(
    kind: UndoKind,
    names_changed: bool,
    inverse: Vec<Command>,
) -> Applied {
    Applied {
        folder: None,
        kind,
        account: AccountId::UNASSIGNED,
        messages: Vec::new(),
        count: 1,
        removed: Vec::new(),
        arrived: None,
        reloaded: Vec::new(),
        changed: Vec::new(),
        mailboxes_changed: false,
        contacts_changed: Some(names_changed),
        inverse,
        lasts: None,
        rows: None,
        surfaced: false,
    }
}

pub(super) fn contact_failure(error: postio_storage::Error) -> CommandError {
    match error {
        postio_storage::Error::AddressOwned { .. } => {
            CommandError::rejected("That address belongs to someone else")
        }
        postio_storage::Error::NotFound { .. } => {
            CommandError::rejected("That contact is no longer here")
        }
        postio_storage::Error::ForbiddenTransition { reason, .. } => CommandError::rejected(reason),
        other => store_failure(other),
    }
}
