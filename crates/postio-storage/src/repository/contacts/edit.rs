use postio_model::{
    AddressId, AddressMove, Contact, ContactId, ContactListRow, ContactSource, ContactState,
    EmailAddress, JoinReceipt, JoinSuggestion, Message, PersonEdit, PersonFields, SuggestionReason,
};

use super::super::to_millis;
use super::*;
use crate::error::{Error, Result};
use crate::sql::{self, bind};
use crate::store::Connection;

impl ContactRepository<'_> {
    /// `name` is the user's pick; `organization` falls back from survivor to first absorbed.
    /// Absorbed rows become `merged`, not deleted, so [`unjoin`](Self::unjoin) restores them from
    /// the [`JoinReceipt`].
    pub async fn join(
        &self,
        into: ContactId,
        others: &[ContactId],
        name: &str,
        organization: Option<&str>,
    ) -> Result<JoinReceipt> {
        let name = name.trim().to_owned();
        let organization = organization
            .map(str::trim)
            .filter(|o| !o.is_empty())
            .map(str::to_owned);
        let others: Vec<ContactId> = others.iter().copied().filter(|o| *o != into).collect();
        sql::in_scope(self.connection, |transaction| async move {
            let survivor = fields(&transaction, into).await?;
            let prior_settings = read_settings(&transaction, into.get()).await?;
            let mut settings = prior_settings.clone();
            let into_groups = groups_of(&transaction, into).await?;
            let mut restore = Vec::new();
            let mut added: Vec<postio_model::ContactGroupId> = Vec::new();
            let mut notes: Vec<String> = survivor.note.iter().cloned().collect();
            let mut fallback_organization = survivor.organization.clone();
            let prior_title = title_of(&transaction, into).await?;
            let mut fallback_title = prior_title.clone();
            for other in &others {
                let absorbed = fields(&transaction, *other).await?;
                let owned: Vec<i64> = sql::all(
                    &transaction,
                    "SELECT id FROM addresses WHERE contact_id = ?1 ORDER BY id LIMIT 10000",
                    [other.get()],
                    |row| row.col(0),
                )
                .await?;
                restore.push((*other, owned.iter().map(|a| AddressId::new(*a)).collect()));
                sql::execute(
                    &transaction,
                    "UPDATE addresses SET contact_id = ?2 WHERE contact_id = ?1",
                    bind![other.get(), into.get()],
                )
                .await?;
                for group in groups_of(&transaction, *other).await? {
                    if !into_groups.contains(&group) && !added.contains(&group) {
                        sql::execute(
                            &transaction,
                            "INSERT OR IGNORE INTO contact_group_members (group_id, contact_id)
                             VALUES (?1, ?2)",
                            bind![group.get(), into.get()],
                        )
                        .await?;
                        added.push(group);
                    }
                }
                settings.absorb(&read_settings(&transaction, other.get()).await?);
                notes.extend(absorbed.note.into_iter().filter(|n| !n.trim().is_empty()));
                if fallback_organization.is_none() {
                    fallback_organization = absorbed.organization;
                }
                if fallback_title.is_none() {
                    fallback_title = title_of(&transaction, *other).await?;
                }
                sql::execute(
                    &transaction,
                    "UPDATE contacts SET state = 'merged', merged_into = ?2 WHERE id = ?1",
                    bind![other.get(), into.get()],
                )
                .await?;
                sql::execute(
                    &transaction,
                    "DELETE FROM contact_terms WHERE contact_id = ?1",
                    [other.get()],
                )
                .await?;
            }
            let note = (!notes.is_empty()).then(|| notes.join("\n\n"));
            sql::execute(
                &transaction,
                "UPDATE contacts
                    SET name = ?2, organization = ?3, note = ?4, source = 'user',
                        updated_at = ?5, title = ?6
                  WHERE id = ?1",
                bind![
                    into.get(),
                    name,
                    organization.or(fallback_organization),
                    note,
                    to_millis(jiff::Timestamp::now()),
                    fallback_title
                ],
            )
            .await?;
            refresh(&transaction, into.get()).await?;
            if settings != prior_settings {
                write_settings(&transaction, into.get(), &settings).await?;
            }
            Ok(JoinReceipt {
                into,
                restore,
                prior: survivor,
                prior_title,
                added_memberships: added,
                prior_settings: Box::new(prior_settings),
            })
        })
        .await
    }

    pub async fn unjoin(&self, receipt: &JoinReceipt) -> Result<()> {
        sql::in_scope(self.connection, |transaction| async move {
            for (person, owned) in &receipt.restore {
                for address in owned {
                    sql::execute(
                        &transaction,
                        "UPDATE addresses SET contact_id = ?2 WHERE id = ?1",
                        bind![address.get(), person.get()],
                    )
                    .await?;
                }
                sql::execute(
                    &transaction,
                    "UPDATE contacts SET state = 'live', merged_into = NULL WHERE id = ?1",
                    [person.get()],
                )
                .await?;
                refresh(&transaction, person.get()).await?;
            }
            for group in &receipt.added_memberships {
                sql::execute(
                    &transaction,
                    "DELETE FROM contact_group_members WHERE group_id = ?1 AND contact_id = ?2",
                    bind![group.get(), receipt.into.get()],
                )
                .await?;
            }
            let prior = &receipt.prior;
            sql::execute(
                &transaction,
                "UPDATE contacts
                    SET name = ?2, organization = ?3, note = ?4, source = ?5,
                        preferred_address = ?6, title = ?7
                  WHERE id = ?1",
                bind![
                    receipt.into.get(),
                    prior.name,
                    prior.organization,
                    prior.note,
                    prior.source.as_str(),
                    prior.preferred.get(),
                    receipt.prior_title.clone()
                ],
            )
            .await?;
            write_settings(&transaction, receipt.into.get(), &receipt.prior_settings).await?;
            refresh(&transaction, receipt.into.get()).await?;
            Ok(())
        })
        .await
    }

    /// Refused for a person's last address; deleting is how a person goes.
    pub async fn detach_address(&self, address: AddressId) -> Result<ContactId> {
        sql::in_scope(self.connection, |transaction| async move {
            let owner: Option<Option<i64>> = sql::first(
                &transaction,
                "SELECT contact_id FROM addresses WHERE id = ?1",
                [address.get()],
                |row| row.col(0),
            )
            .await?;
            let Some(Some(owner)) = owner else {
                return Err(Error::NotFound {
                    entity: "address",
                    id: address.get(),
                });
            };
            let owned = sql::scalar(
                &transaction,
                "SELECT count(*) FROM addresses WHERE contact_id = ?1",
                [owner],
            )
            .await?;
            if owned <= 1 {
                return Err(Error::ForbiddenTransition {
                    what: "contact",
                    reason: "a person keeps at least one address; delete them instead".into(),
                });
            }
            let seen = sql::scalar(
                &transaction,
                "SELECT coalesce(sum(times_seen), 0) FROM contact_sightings WHERE address_id = ?1",
                [address.get()],
            )
            .await?;
            let source = if seen > 0 { "mail" } else { "user" };
            let now = to_millis(jiff::Timestamp::now());
            sql::execute(
                &transaction,
                "INSERT INTO contacts (source, state, preferred_address, sort_key, name_key,
                                       created_at, updated_at)
                 VALUES (?1, 'live', ?2, '', '', ?3, ?3)",
                bind![source, address.get(), now],
            )
            .await?;
            let person = transaction.last_insert_rowid();
            sql::execute(
                &transaction,
                "UPDATE addresses SET contact_id = ?2 WHERE id = ?1",
                bind![address.get(), person],
            )
            .await?;
            refresh(&transaction, person).await?;
            refresh(&transaction, owner).await?;
            Ok(ContactId::new(person))
        })
        .await
    }

    /// One a live person owns is refused with [`Error::AddressOwned`], naming who, so the caller
    /// can offer to move it.
    pub async fn add_address(
        &self,
        person: ContactId,
        address: &EmailAddress,
    ) -> Result<AddressId> {
        sql::in_scope(self.connection, |transaction| async move {
            refuse_own(&transaction, address).await?;
            let (id, owner) = address_and_owner(&transaction, address).await?;
            match &owner {
                Some((owner, _)) if *owner == person.get() => return Ok(AddressId::new(id)),
                Some((owner, state)) if state == "live" => {
                    return Err(Error::AddressOwned {
                        address: id,
                        owner: *owner,
                    });
                }
                _ => {}
            }
            sql::execute(
                &transaction,
                "UPDATE addresses SET contact_id = ?2 WHERE id = ?1",
                bind![id, person.get()],
            )
            .await?;
            promote(&transaction, person).await?;
            refresh(&transaction, person.get()).await?;
            if let Some((previous, _)) = owner {
                settle_after_losing_addresses(&transaction, previous, Some(person.get())).await?;
            }
            Ok(AddressId::new(id))
        })
        .await
    }

    /// The "move it" answer to [`Error::AddressOwned`], and what undoes a detach or add. `revive`
    /// is the state `person` had before an earlier move left them with nothing. The returned
    /// [`AddressMove`] is what the same undo needs.
    pub async fn move_address(
        &self,
        address: AddressId,
        person: ContactId,
        revive: Option<ContactState>,
    ) -> Result<AddressMove> {
        sql::in_scope(self.connection, |transaction| async move {
            let previous = owner_of(&transaction, address).await?;
            if previous == Some(person.get()) && revive.is_none() {
                return Ok(AddressMove {
                    previous: previous.map(ContactId::new),
                    emptied: None,
                });
            }
            sql::execute(
                &transaction,
                "UPDATE addresses SET contact_id = ?2 WHERE id = ?1",
                bind![address.get(), person.get()],
            )
            .await?;
            if let Some(state) = revive {
                sql::execute(
                    &transaction,
                    "UPDATE contacts SET state = ?2, merged_into = NULL WHERE id = ?1",
                    bind![person.get(), state.as_str()],
                )
                .await?;
            }
            refresh(&transaction, person.get()).await?;
            let emptied = match previous {
                Some(previous) if previous != person.get() => {
                    settle_after_losing_addresses(&transaction, previous, Some(person.get()))
                        .await?
                }
                _ => None,
            };
            Ok(AddressMove {
                previous: previous.map(ContactId::new),
                emptied,
            })
        })
        .await
    }

    /// Keyed by normalised address; an address nobody live owns, or whose owner was never named, is
    /// absent.
    pub async fn user_names(
        &self,
        addresses: &[String],
    ) -> Result<std::collections::HashMap<String, String>> {
        if addresses.is_empty() {
            return Ok(std::collections::HashMap::new());
        }
        let placeholders = (1..=addresses.len())
            .map(|i| format!("?{i}"))
            .collect::<Vec<_>>()
            .join(", ");
        let wanted: Vec<turso::Value> = addresses
            .iter()
            .map(|a| turso::Value::Text(a.to_lowercase()))
            .collect();
        let rows = sql::all_unbounded(
            self.connection,
            &format!(
                "SELECT a.address_normalized, {shown}
                   FROM addresses a
                   JOIN contacts c ON c.id = a.contact_id
                  WHERE a.address_normalized IN ({placeholders})
                    AND c.state = 'live' AND {shown} IS NOT NULL",
                shown = crate::shown_name!("c")
            ),
            wanted,
            |row| Ok((row.col::<String>(0)?, row.col::<String>(1)?)),
        )
        .await?;
        Ok(rows.into_iter().collect())
    }

    /// Makes the person the user's if they were only the mail's. Returns the replaced fields for
    /// [`put_fields`](Self::put_fields).
    pub async fn edit(&self, person: ContactId, edit: &PersonEdit) -> Result<PersonFields> {
        let filled = |value: &Option<String>| {
            value
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_owned)
        };
        let (name, organization, note) = (
            filled(&edit.name),
            filled(&edit.organization),
            filled(&edit.note),
        );
        sql::in_scope(self.connection, |transaction| async move {
            let prior = fields(&transaction, person).await?;
            sql::execute(
                &transaction,
                "UPDATE contacts SET name = ?2, organization = ?3, note = ?4, updated_at = ?5
                  WHERE id = ?1",
                bind![
                    person.get(),
                    name,
                    organization,
                    note,
                    to_millis(jiff::Timestamp::now())
                ],
            )
            .await?;
            promote(&transaction, person).await?;
            refresh(&transaction, person.get()).await?;
            Ok(prior)
        })
        .await
    }

    pub async fn put_fields(&self, person: ContactId, fields: &PersonFields) -> Result<()> {
        let fields = fields.clone();
        sql::in_scope(self.connection, |transaction| async move {
            sql::execute(
                &transaction,
                "UPDATE contacts
                    SET name = ?2, organization = ?3, note = ?4, source = ?5,
                        preferred_address = ?6, updated_at = ?7
                  WHERE id = ?1",
                bind![
                    person.get(),
                    fields.name,
                    fields.organization,
                    fields.note,
                    fields.source.as_str(),
                    fields.preferred.get(),
                    to_millis(jiff::Timestamp::now())
                ],
            )
            .await?;
            // `refresh` keeps the preferred address only if it is still one
            // of theirs, which is the guard a stale inverse needs.
            refresh(&transaction, person.get()).await
        })
        .await
    }

    /// Listed only in the Deleted view, still counting their addresses' mail. Returns their prior
    /// state.
    pub async fn delete(&self, person: ContactId) -> Result<ContactState> {
        sql::in_scope(self.connection, |transaction| async move {
            let state = state_of(&transaction, person).await?;
            if state != ContactState::Live {
                return Err(Error::ForbiddenTransition {
                    what: "contact",
                    reason: "only someone in the address book can be deleted".into(),
                });
            }
            sql::execute(
                &transaction,
                "UPDATE contacts SET state = 'deleted', updated_at = ?2 WHERE id = ?1",
                bind![person.get(), to_millis(jiff::Timestamp::now())],
            )
            .await?;
            Ok(state)
        })
        .await
    }

    pub async fn restore(&self, person: ContactId, state: ContactState) -> Result<()> {
        sql::in_scope(self.connection, |transaction| async move {
            if state_of(&transaction, person).await? != ContactState::Deleted {
                return Err(Error::ForbiddenTransition {
                    what: "contact",
                    reason: "only a deleted contact can be restored".into(),
                });
            }
            sql::execute(
                &transaction,
                "UPDATE contacts SET state = ?2, merged_into = NULL, updated_at = ?3
                  WHERE id = ?1",
                bind![
                    person.get(),
                    state.as_str(),
                    to_millis(jiff::Timestamp::now())
                ],
            )
            .await?;
            Ok(())
        })
        .await
    }

    pub async fn group_rows(
        &self,
        group: postio_model::ContactGroupId,
        cap: u32,
    ) -> Result<Vec<ContactListRow>> {
        sql::all_unbounded(
            self.connection,
            &format!(
                "SELECT {LIST_COLUMNS} FROM contact_group_members m
                   JOIN contacts c ON c.id = m.contact_id
                   {LIST_JOINS}
                  WHERE m.group_id = ?1 AND c.state = 'live'
                  ORDER BY c.sort_key, c.id LIMIT ?2"
            ),
            bind![group.get(), i64::from(cap)],
            read_list_row,
        )
        .await
    }

    /// Reads only; a suggestion joins nobody. Answered-from-another-address pairs come before name
    /// matches.
    pub async fn suggestions(&self, limit: u32) -> Result<Vec<JoinSuggestion>> {
        let pairs: Vec<(i64, i64, Option<i64>)> = sql::all_unbounded(
            self.connection,
            SUGGESTION_PAIRS,
            [i64::from(limit) * 2],
            |row| Ok((row.col(0)?, row.col(1)?, row.col(2)?)),
        )
        .await?;
        // A pair can be both a name match and an answer; the answer is the
        // stronger evidence, so it is the one kept.
        let mut kept: Vec<(i64, i64, SuggestionReason)> = Vec::new();
        for (a, b, replies) in pairs {
            let reason = match replies {
                Some(replies) => SuggestionReason::Replied {
                    replies: u32::try_from(replies).unwrap_or(u32::MAX),
                },
                None => SuggestionReason::SameName,
            };
            match kept.iter_mut().find(|(x, y, _)| (*x, *y) == (a, b)) {
                Some(existing) if matches!(reason, SuggestionReason::Replied { .. }) => {
                    existing.2 = reason;
                }
                Some(_) => {}
                None => kept.push((a, b, reason)),
            }
        }
        kept.sort_by_key(|(a, b, reason)| {
            let replies = match reason {
                SuggestionReason::Replied { replies } => *replies,
                SuggestionReason::SameName => 0,
            };
            (std::cmp::Reverse(replies), *a, *b)
        });
        kept.truncate(limit as usize);
        let mut ids: Vec<i64> = kept.iter().flat_map(|(a, b, _)| [*a, *b]).collect();
        ids.sort_unstable();
        ids.dedup();
        let people = self.people_by_ids(&ids).await?;
        let find = |id: i64| people.iter().find(|p| p.id.get() == id).cloned();
        Ok(kept
            .into_iter()
            .filter_map(|(a, b, reason)| {
                Some(JoinSuggestion {
                    people: [find(a)?, find(b)?],
                    reason,
                })
            })
            .collect())
    }

    pub(super) async fn people_by_ids(&self, ids: &[i64]) -> Result<Vec<Contact>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let placeholders = (1..=ids.len())
            .map(|i| format!("?{i}"))
            .collect::<Vec<_>>()
            .join(", ");
        let people = sql::all_unbounded(
            self.connection,
            &format!("SELECT {PERSON_COLUMNS} FROM contacts WHERE id IN ({placeholders})"),
            ids.iter()
                .map(|id| turso::Value::Integer(*id))
                .collect::<Vec<_>>(),
            read_person,
        )
        .await?;
        self.with_addresses(people).await
    }

    /// Kept as the pair of preferred addresses, so it outlives a join on either side.
    pub async fn dismiss(&self, pairs: &[(ContactId, ContactId)]) -> Result<()> {
        self.dismissals(
            pairs,
            "INSERT INTO contact_join_dismissals (address_low, address_high)
             VALUES (?1, ?2) ON CONFLICT DO NOTHING",
        )
        .await
    }

    pub async fn undismiss(&self, pairs: &[(ContactId, ContactId)]) -> Result<()> {
        self.dismissals(
            pairs,
            "DELETE FROM contact_join_dismissals WHERE address_low = ?1 AND address_high = ?2",
        )
        .await
    }

    async fn dismissals(&self, pairs: &[(ContactId, ContactId)], statement: &str) -> Result<()> {
        sql::in_scope(self.connection, |transaction| async move {
            for (a, b) in pairs {
                let pa = fields(&transaction, *a).await?.preferred.get();
                let pb = fields(&transaction, *b).await?.preferred.get();
                sql::execute(&transaction, statement, bind![pa.min(pb), pa.max(pb)]).await?;
            }
            Ok(())
        })
        .await
    }

    /// Evidence the two addresses may be one person. Nothing when either is unknown or one person
    /// owns both.
    pub async fn note_reply(&self, asked: &str, answered: &str) -> Result<()> {
        let (asked, answered) = (asked.to_lowercase(), answered.to_lowercase());
        if asked == answered {
            return Ok(());
        }
        sql::in_scope(self.connection, |transaction| async move {
            let lookup = async |address: &str| -> Result<Option<(i64, Option<i64>)>> {
                sql::first(
                    &transaction,
                    "SELECT id, contact_id FROM addresses WHERE address_normalized = ?1",
                    [address],
                    |row| Ok((row.col(0)?, row.col(1)?)),
                )
                .await
            };
            let (Some((x, px)), Some((y, py))) = (lookup(&asked).await?, lookup(&answered).await?)
            else {
                return Ok(());
            };
            if px.is_some() && px == py {
                return Ok(());
            }
            sql::execute(
                &transaction,
                "INSERT INTO contact_join_candidates (address_low, address_high, replies)
                 VALUES (?1, ?2, 1)
                 ON CONFLICT (address_low, address_high) DO UPDATE SET replies = replies + 1",
                bind![x.min(y), x.max(y)],
            )
            .await?;
            Ok(())
        })
        .await
    }

    /// One read, and only for a reply that is not the user's own.
    pub async fn record_reply(&self, message: &Message, own: &[EmailAddress]) -> Result<()> {
        let (Some(parent), Some(from)) = (&message.in_reply_to, message.from.first()) else {
            return Ok(());
        };
        let is_own = |address: &str| own.iter().any(|o| o.normalized() == address);
        let answered = from.normalized();
        if is_own(&answered) {
            return Ok(());
        }
        let rows: Vec<(String, String)> = sql::all(
            self.connection,
            "SELECT r.kind, a.address_normalized
               FROM messages p
               JOIN recipients r ON r.message_id = p.id
               JOIN addresses a ON a.id = r.address_id
              WHERE p.account_id = ?1 AND p.rfc_message_id = ?2
                AND r.kind IN ('from', 'to', 'cc')
              LIMIT 64",
            bind![message.account_id.get(), parent.as_str()],
            |row| Ok((row.col(0)?, row.col(1)?)),
        )
        .await?;
        let sent_by_user = rows
            .iter()
            .any(|(kind, address)| kind == "from" && is_own(address));
        let asked: Vec<&String> = rows
            .iter()
            .filter(|(kind, address)| kind != "from" && !is_own(address))
            .map(|(_, address)| address)
            .collect();
        match asked.as_slice() {
            [asked] if sent_by_user && **asked != answered => {
                self.note_reply(asked, &answered).await
            }
            _ => Ok(()),
        }
    }
}

impl ContactRepository<'_> {
    pub async fn owner_of_address(&self, address: AddressId) -> Result<Option<ContactId>> {
        Ok(owner_of(self.connection, address)
            .await?
            .map(ContactId::new))
    }

    pub async fn release_address(&self, address: AddressId) -> Result<AddressMove> {
        sql::in_scope(self.connection, |transaction| async move {
            let previous = owner_of(&transaction, address).await?;
            sql::execute(
                &transaction,
                "UPDATE addresses SET contact_id = NULL WHERE id = ?1",
                [address.get()],
            )
            .await?;
            let emptied = match previous {
                Some(previous) => {
                    settle_after_losing_addresses(&transaction, previous, None).await?
                }
                None => None,
            };
            Ok(AddressMove {
                previous: previous.map(ContactId::new),
                emptied,
            })
        })
        .await
    }

    /// Returns the preferred address it replaced; refused for an address that is not the person's.
    pub async fn set_preferred(&self, person: ContactId, address: AddressId) -> Result<AddressId> {
        sql::in_scope(self.connection, |transaction| async move {
            let owns = sql::exists(
                &transaction,
                "SELECT 1 FROM addresses WHERE id = ?1 AND contact_id = ?2",
                bind![address.get(), person.get()],
            )
            .await?;
            if !owns {
                return Err(Error::ForbiddenTransition {
                    what: "contact",
                    reason: "a person's preferred address is one of their own".into(),
                });
            }
            let previous = fields(&transaction, person).await?.preferred;
            sql::execute(
                &transaction,
                "UPDATE contacts SET preferred_address = ?2 WHERE id = ?1",
                bind![person.get(), address.get()],
            )
            .await?;
            refresh(&transaction, person.get()).await?;
            Ok(previous)
        })
        .await
    }
}

/// An address the store does not have is an error.
pub(super) async fn owner_of(connection: &Connection, address: AddressId) -> Result<Option<i64>> {
    let found: Option<Option<i64>> = sql::first(
        connection,
        "SELECT contact_id FROM addresses WHERE id = ?1",
        [address.get()],
        |row| row.col(0),
    )
    .await?;
    found.ok_or(Error::NotFound {
        entity: "address",
        id: address.get(),
    })
}

pub(super) async fn state_of(connection: &Connection, person: ContactId) -> Result<ContactState> {
    let state: Option<String> = sql::first(
        connection,
        "SELECT state FROM contacts WHERE id = ?1",
        [person.get()],
        |row| row.col(0),
    )
    .await?;
    let state = state.ok_or(Error::NotFound {
        entity: "contact",
        id: person.get(),
    })?;
    ContactState::from_name(&state).ok_or(Error::UnknownEnum {
        column: "contacts.state",
        value: state,
    })
}

pub(super) async fn refuse_own(connection: &Connection, address: &EmailAddress) -> Result<()> {
    let own = sql::scalar(
        connection,
        "SELECT (SELECT count(*) FROM accounts WHERE lower(address) = ?1)
              + (SELECT count(*) FROM identities WHERE lower(address) = ?1)",
        bind![address.normalized()],
    )
    .await?;
    if own > 0 {
        return Err(Error::ForbiddenTransition {
            what: "contact",
            reason: "that address is one of yours".into(),
        });
    }
    Ok(())
}

pub(super) async fn fields(connection: &Connection, person: ContactId) -> Result<PersonFields> {
    type Row = (
        Option<String>,
        Option<String>,
        Option<String>,
        String,
        Option<i64>,
    );
    let row: Option<Row> = sql::first(
        connection,
        "SELECT name, organization, note, source, preferred_address FROM contacts WHERE id = ?1",
        [person.get()],
        |row| {
            Ok((
                row.col(0)?,
                row.col(1)?,
                row.col(2)?,
                row.col(3)?,
                row.col(4)?,
            ))
        },
    )
    .await?;
    let Some((name, organization, note, source, preferred)) = row else {
        return Err(Error::NotFound {
            entity: "contact",
            id: person.get(),
        });
    };
    Ok(PersonFields {
        name,
        organization,
        note,
        source: ContactSource::from_name(&source).ok_or_else(|| Error::UnknownEnum {
            column: "contacts.source",
            value: source.clone(),
        })?,
        preferred: AddressId::new(preferred.unwrap_or(0)),
    })
}

pub(super) async fn title_of(connection: &Connection, person: ContactId) -> Result<Option<String>> {
    let title: Option<Option<String>> = sql::first(
        connection,
        "SELECT title FROM contacts WHERE id = ?1",
        [person.get()],
        |row| row.col(0),
    )
    .await?;
    Ok(title.flatten().filter(|t| !t.trim().is_empty()))
}

pub(super) async fn groups_of(
    connection: &Connection,
    person: ContactId,
) -> Result<Vec<postio_model::ContactGroupId>> {
    sql::all(
        connection,
        "SELECT group_id FROM contact_group_members WHERE contact_id = ?1 LIMIT 10000",
        [person.get()],
        |row| Ok(postio_model::ContactGroupId::new(row.col(0)?)),
    )
    .await
}

pub(super) async fn promote(connection: &Connection, person: ContactId) -> Result<()> {
    sql::execute(
        connection,
        "UPDATE contacts SET source = 'user' WHERE id = ?1 AND source = 'mail'",
        [person.get()],
    )
    .await?;
    Ok(())
}
