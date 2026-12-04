use postio_model::{AddressId, Contact, ContactId, ContactKind, ContactState, EmailAddress};

use super::super::{from_millis, to_millis};
use super::*;
use crate::error::{Error, Result};
use crate::sql::{self, bind};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedForm {
    pub person: ContactId,
    /// `None` for a person just made, whom undo deletes.
    pub prior: Option<postio_model::ContactForm>,
}

impl ContactRepository<'_> {
    pub async fn address_notes(&self, person: ContactId) -> Result<Vec<postio_model::AddressNote>> {
        sql::all(
            self.connection,
            "SELECT id, label, bounced_at FROM addresses WHERE contact_id = ?1 ORDER BY id",
            [person.get()],
            |row| {
                Ok(postio_model::AddressNote {
                    address: AddressId::new(row.col(0)?),
                    label: row
                        .col::<Option<String>>(1)?
                        .as_deref()
                        .and_then(postio_model::AddressLabel::from_name),
                    bounced: row.col::<Option<i64>>(2)?.is_some(),
                    bounced_at: row.col::<Option<i64>>(2)?.map(from_millis),
                })
            },
        )
        .await
    }

    pub async fn form_of(&self, person: ContactId) -> Result<Option<postio_model::ContactForm>> {
        let Some(detail) = self.detail(person).await? else {
            return Ok(None);
        };
        let notes = self.address_notes(person).await?;
        let card = postio_model::ContactCardRead {
            person: detail.person,
            groups: detail.groups,
            stats: postio_model::ContactStats::default(),
            open: Vec::new(),
            settings: postio_model::ContactSettings::default(),
            default_arrival: postio_model::ContactArrival::Inbox,
            files: Vec::new(),
            issues: Vec::new(),
            address_notes: notes.clone(),
            keys: Vec::new(),
        };
        Ok(Some(postio_model::ContactForm::of(&card, &notes)))
    }

    /// Everything is checked before anything is written: an address a live person owns refuses the
    /// whole save. The kind becomes the user's; an address the form no longer lists is let go,
    /// never deleted from the mail.
    pub async fn save_form(
        &self,
        person: Option<ContactId>,
        form: &postio_model::ContactForm,
    ) -> Result<SavedForm> {
        let form = form.tidy();
        if let Some(problem) = form.problem() {
            return Err(Error::ForbiddenTransition {
                what: "contact",
                reason: problem.text(),
            });
        }
        let wanted: Vec<EmailAddress> = form
            .addresses
            .iter()
            .map(|row| EmailAddress::new(None::<String>, row.address.clone()))
            .collect();
        let prior = match person {
            Some(person) => Some(self.form_of(person).await?.ok_or(Error::NotFound {
                entity: "contact",
                id: person.get(),
            })?),
            None => None,
        };
        let keeps = |address: &EmailAddress| {
            prior.as_ref().is_some_and(|prior| {
                prior
                    .addresses
                    .iter()
                    .any(|old| old.address.eq_ignore_ascii_case(&address.address))
            })
        };
        for address in wanted.iter().filter(|address| !keeps(address)) {
            if let Some(owner) = self.by_address(&address.address).await?
                && owner.state == ContactState::Live
                && Some(owner.id) != person
            {
                return Err(Error::AddressOwned {
                    address: owner
                        .addresses
                        .iter()
                        .find(|owned| owned.address.same_address(address))
                        .map_or(0, |owned| owned.id.get()),
                    owner: owner.id.get(),
                });
            }
        }
        let id = match person {
            Some(person) => {
                let held = self.get(person).await?.ok_or(Error::NotFound {
                    entity: "contact",
                    id: person.get(),
                })?;
                for owned in &held.addresses {
                    if !wanted
                        .iter()
                        .any(|address| address.same_address(&owned.address))
                    {
                        self.release_address(owned.id).await?;
                    }
                }
                for address in &wanted {
                    if !held
                        .addresses
                        .iter()
                        .any(|owned| owned.address.same_address(address))
                    {
                        self.add_address(person, address).await?;
                    }
                }
                person
            }
            None => self.create(Some(&form.full_name()), &wanted).await?,
        };
        let styled = form.shown_as(form.show_as);
        let now = to_millis(jiff::Timestamp::now());
        let primary = wanted.get(form.primary).cloned();
        let labels: Vec<(String, Option<&'static str>)> = form
            .addresses
            .iter()
            .map(|row| {
                (
                    row.address.clone(),
                    row.label.map(postio_model::AddressLabel::as_str),
                )
            })
            .collect();
        sql::in_scope(self.connection, |transaction| async move {
            let filled = |text: &str| {
                let text = text.trim();
                (!text.is_empty()).then(|| text.to_owned())
            };
            sql::execute(
                &transaction,
                "UPDATE contacts
                    SET name = ?2, given_name = ?3, family_name = ?4, show_as = ?5,
                        title = ?6, organization = ?7, updated_at = ?8
                  WHERE id = ?1",
                bind![
                    id.get(),
                    filled(&styled),
                    filled(&form.given),
                    filled(&form.family),
                    form.show_as.as_str(),
                    filled(&form.title),
                    filled(&form.company),
                    now
                ],
            )
            .await?;
            // The user's word on the kind wins from here on.
            sql::execute(
                &transaction,
                "UPDATE contacts SET kind = ?2, kind_source = 'user'
                  WHERE id = ?1 AND (kind <> ?2 OR kind_source <> 'user')",
                bind![id.get(), form.kind.as_str()],
            )
            .await?;
            for (address, label) in &labels {
                sql::execute(
                    &transaction,
                    "UPDATE addresses SET label = ?3
                      WHERE contact_id = ?1 AND address_normalized = ?2",
                    bind![id.get(), address.to_lowercase(), *label],
                )
                .await?;
            }
            if let Some(primary) = &primary {
                sql::execute(
                    &transaction,
                    "UPDATE contacts SET preferred_address =
                        (SELECT id FROM addresses
                          WHERE contact_id = ?1 AND address_normalized = ?2)
                      WHERE id = ?1
                        AND EXISTS (SELECT 1 FROM addresses
                                     WHERE contact_id = ?1 AND address_normalized = ?2)",
                    bind![id.get(), primary.normalized()],
                )
                .await?;
            }
            promote(&transaction, id).await?;
            sql::execute(
                &transaction,
                "UPDATE contacts SET saved_at = coalesce(saved_at, ?2) WHERE id = ?1",
                bind![id.get(), now],
            )
            .await?;
            let held: Vec<(i64, String)> = sql::all(
                &transaction,
                "SELECT g.id, g.name FROM contact_group_members m
                   JOIN contact_groups g ON g.id = m.group_id WHERE m.contact_id = ?1",
                [id.get()],
                |row| Ok((row.col(0)?, row.col(1)?)),
            )
            .await?;
            for (group, name) in &held {
                if !form
                    .groups
                    .iter()
                    .any(|wanted| wanted.eq_ignore_ascii_case(name))
                {
                    sql::execute(
                        &transaction,
                        "DELETE FROM contact_group_members WHERE group_id = ?1 AND contact_id = ?2",
                        bind![*group, id.get()],
                    )
                    .await?;
                }
            }
            for name in &form.groups {
                if held.iter().any(|(_, held)| held.eq_ignore_ascii_case(name)) {
                    continue;
                }
                let existing: Option<i64> = sql::first(
                    &transaction,
                    "SELECT id FROM contact_groups WHERE name = ?1 COLLATE NOCASE",
                    [name.clone()],
                    |row| row.col(0),
                )
                .await?;
                let group = match existing {
                    Some(group) => group,
                    None => {
                        sql::execute(
                            &transaction,
                            "INSERT INTO contact_groups (name, created_at) VALUES (?1, ?2)",
                            bind![name.clone(), now],
                        )
                        .await?;
                        transaction.last_insert_rowid()
                    }
                };
                sql::execute(
                    &transaction,
                    "INSERT OR IGNORE INTO contact_group_members (group_id, contact_id)
                     VALUES (?1, ?2)",
                    bind![group, id.get()],
                )
                .await?;
            }
            refresh(&transaction, id.get()).await
        })
        .await?;
        Ok(SavedForm { person: id, prior })
    }
}

/// Plain fields: the sync crate's types stop above the store.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BookPerson {
    /// A company when the record has an organisation and no name.
    pub kind: ContactKind,
    pub given: String,
    pub family: String,
    pub organization: String,
    pub title: String,
    pub emails: Vec<String>,
    pub phones: Vec<String>,
}

/// Absent fields stay as they are; nothing is ever taken away.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BookChanges {
    pub given: Option<String>,
    pub family: Option<String>,
    pub organization: Option<String>,
    pub title: Option<String>,
    pub emails: Vec<String>,
    pub phones: Vec<String>,
}

/// The fields as of the last sync make the next comparison three-way.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncLinkRow {
    pub contact: i64,
    pub external: String,
    pub base: BookPerson,
}

fn lines(values: &[String]) -> String {
    values.join("\n")
}

fn unlines(text: &str) -> Vec<String> {
    text.lines()
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

impl ContactRepository<'_> {
    /// Writes Postio's database only. Nobody owning its addresses makes a new person; one unsaved
    /// person (a sender seen in mail) is saved and takes the details; a saved person, or several,
    /// leaves the record (`None`), since that is a merge the user is offered.
    pub async fn bring_in(&self, record: &BookPerson) -> Result<Option<ContactId>> {
        let mut owners: Vec<Contact> = Vec::new();
        for address in &record.emails {
            if let Some(owner) = self.by_address(address).await?
                && owner.state == ContactState::Live
                && !owners.iter().any(|o| o.id == owner.id)
            {
                owners.push(owner);
            }
        }
        if owners.iter().any(Contact::is_saved) || owners.len() > 1 {
            return Ok(None);
        }
        let mut form = match owners.first() {
            Some(owner) => self.form_of(owner.id).await?.ok_or(Error::NotFound {
                entity: "contact",
                id: owner.id.get(),
            })?,
            None => postio_model::ContactForm::blank(),
        };
        form.kind = record.kind;
        form.given.clone_from(&record.given);
        form.family.clone_from(&record.family);
        form.company.clone_from(&record.organization);
        form.title.clone_from(&record.title);
        form.addresses.retain(|row| !row.address.trim().is_empty());
        for address in &record.emails {
            if !form
                .addresses
                .iter()
                .any(|row| row.address.eq_ignore_ascii_case(address))
            {
                form.addresses.push(postio_model::FormAddress {
                    address: address.clone(),
                    ..postio_model::FormAddress::blank()
                });
            }
        }
        let saved = self.save_form(owners.first().map(|o| o.id), &form).await?;
        for phone in &record.phones {
            self.set_detail(
                saved.person,
                postio_model::DetailKind::Phone,
                phone,
                Some(true),
            )
            .await?;
        }
        Ok(Some(saved.person))
    }

    pub async fn take_from_book(&self, person: ContactId, changes: &BookChanges) -> Result<()> {
        let mut form = self.form_of(person).await?.ok_or(Error::NotFound {
            entity: "contact",
            id: person.get(),
        })?;
        if let Some(given) = &changes.given {
            form.given.clone_from(given);
        }
        if let Some(family) = &changes.family {
            form.family.clone_from(family);
        }
        if let Some(organization) = &changes.organization {
            form.company.clone_from(organization);
        }
        if let Some(title) = &changes.title {
            form.title.clone_from(title);
        }
        for address in &changes.emails {
            if let Some(owner) = self.by_address(address).await?
                && owner.state == ContactState::Live
                && owner.id != person
            {
                continue;
            }
            if !form
                .addresses
                .iter()
                .any(|row| row.address.eq_ignore_ascii_case(address))
            {
                form.addresses.push(postio_model::FormAddress {
                    address: address.clone(),
                    ..postio_model::FormAddress::blank()
                });
            }
        }
        self.save_form(Some(person), &form).await?;
        for phone in &changes.phones {
            self.set_detail(person, postio_model::DetailKind::Phone, phone, Some(true))
                .await?;
        }
        Ok(())
    }

    pub async fn sync_links(&self) -> Result<Vec<SyncLinkRow>> {
        sql::all_unbounded(
            self.connection,
            "SELECT contact_id, external_id, given, family, organization, title, emails, phones
               FROM contact_sync_links ORDER BY contact_id",
            (),
            |row| {
                Ok(SyncLinkRow {
                    contact: row.col(0)?,
                    external: row.col(1)?,
                    base: BookPerson {
                        kind: ContactKind::Person,
                        given: row.col(2)?,
                        family: row.col(3)?,
                        organization: row.col(4)?,
                        title: row.col(5)?,
                        emails: unlines(&row.col::<String>(6)?),
                        phones: unlines(&row.col::<String>(7)?),
                    },
                })
            },
        )
        .await
    }

    /// Each side has at most one partner.
    pub async fn put_sync_link(&self, link: &SyncLinkRow) -> Result<()> {
        let link = link.clone();
        sql::in_scope(self.connection, |transaction| async move {
            sql::execute(
                &transaction,
                "DELETE FROM contact_sync_links WHERE contact_id = ?1 OR external_id = ?2",
                bind![link.contact, link.external.clone()],
            )
            .await?;
            sql::execute(
                &transaction,
                "INSERT INTO contact_sync_links
                   (contact_id, external_id, given, family, organization, title, emails, phones)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                bind![
                    link.contact,
                    link.external.clone(),
                    link.base.given.clone(),
                    link.base.family.clone(),
                    link.base.organization.clone(),
                    link.base.title.clone(),
                    lines(&link.base.emails),
                    lines(&link.base.phones)
                ],
            )
            .await?;
            Ok(())
        })
        .await
    }
}

impl ContactRepository<'_> {
    pub async fn details(&self, person: ContactId) -> Result<Vec<postio_model::KeptDetail>> {
        sql::all(
            self.connection,
            "SELECT kind, value, state FROM contact_details WHERE contact_id = ?1 ORDER BY id",
            [person.get()],
            |row| {
                let kind: String = row.col(0)?;
                Ok(postio_model::KeptDetail {
                    kind: postio_model::DetailKind::from_name(&kind).ok_or_else(|| {
                        Error::UnknownEnum {
                            column: "contact_details.kind",
                            value: kind.clone(),
                        }
                    })?,
                    value: row.col(1)?,
                    added: row.col::<String>(2)? == "added",
                })
            },
        )
        .await
    }

    pub async fn set_detail(
        &self,
        person: ContactId,
        kind: postio_model::DetailKind,
        value: &str,
        keep: Option<bool>,
    ) -> Result<()> {
        match keep {
            None => {
                sql::execute(
                    self.connection,
                    "DELETE FROM contact_details WHERE contact_id = ?1 AND kind = ?2 AND value = ?3",
                    bind![person.get(), kind.as_str(), value],
                )
                .await?;
            }
            Some(added) => {
                sql::execute(
                    self.connection,
                    "INSERT INTO contact_details (contact_id, kind, value, state)
                     VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT (contact_id, kind, value) DO UPDATE SET state = excluded.state",
                    bind![
                        person.get(),
                        kind.as_str(),
                        value,
                        if added { "added" } else { "ignored" }
                    ],
                )
                .await?;
            }
        }
        Ok(())
    }

    pub async fn introduction_facts(
        &self,
        person: &postio_model::Contact,
    ) -> Result<Option<(postio_model::MessageId, jiff::Timestamp, Vec<String>)>> {
        let ids: Vec<i64> = person.addresses.iter().map(|a| a.id.get()).collect();
        if ids.is_empty() {
            return Ok(None);
        }
        let marks = vec!["?"; ids.len()].join(", ");
        let newest: Option<(i64, i64)> = sql::first(
            self.connection,
            &format!(
                "SELECT m.id, m.received_at FROM recipients r
                   JOIN messages m ON m.id = r.message_id
                  WHERE r.kind = 'from' AND r.address_id IN ({marks}) AND m.deleted_locally = 0
                  ORDER BY m.received_at DESC, m.id DESC LIMIT 1"
            ),
            ids.iter()
                .map(|id| turso::Value::Integer(*id))
                .collect::<Vec<_>>(),
            |row| Ok((row.col::<i64>(0)?, row.col::<i64>(1)?)),
        )
        .await?;
        let Some((message, received)) = newest else {
            return Ok(None);
        };
        let with: Vec<String> = sql::all(
            self.connection,
            "SELECT DISTINCT coalesce(c.name, c.seen_name, a.address) FROM recipients r
               JOIN addresses a ON a.id = r.address_id
               JOIN contacts c ON c.id = a.contact_id AND c.state = 'live'
              WHERE r.message_id = ?1 AND r.kind IN ('to', 'cc')
                AND c.id <> ?2 AND (c.saved_at IS NOT NULL OR c.source <> 'mail')
              LIMIT 3",
            [message, person.id.get()],
            |row| row.col::<String>(0),
        )
        .await?;
        Ok(Some((
            postio_model::MessageId::new(message),
            from_millis(received),
            with,
        )))
    }

    /// The person is saved and their signature's title, company, phones and websites become theirs
    /// where they had none. Returns what undo needs.
    pub async fn add_sender(
        &self,
        person: ContactId,
        details: &postio_model::SignatureDetails,
    ) -> Result<postio_model::SenderPrior> {
        use postio_model::DetailKind;
        let now = to_millis(jiff::Timestamp::now());
        type Held = (Option<i64>, Option<String>, Option<String>);
        let held: Held = sql::first(
            self.connection,
            "SELECT saved_at, title, organization FROM contacts WHERE id = ?1",
            [person.get()],
            |row| Ok((row.col(0)?, row.col(1)?, row.col(2)?)),
        )
        .await?
        .ok_or(Error::NotFound {
            entity: "contact",
            id: person.get(),
        })?;
        let mut added = Vec::new();
        for (kind, value) in details
            .phones
            .iter()
            .map(|v| (DetailKind::Phone, v))
            .chain(details.websites.iter().map(|v| (DetailKind::Url, v)))
        {
            let known = self
                .details(person)
                .await?
                .iter()
                .any(|d| d.kind == kind && &d.value == value);
            if !known {
                self.set_detail(person, kind, value, Some(true)).await?;
                added.push((kind, value.clone()));
            }
        }
        sql::in_scope(self.connection, |transaction| async move {
            sql::execute(
                &transaction,
                "UPDATE contacts
                    SET saved_at = coalesce(saved_at, ?2),
                        title = coalesce(title, ?3),
                        organization = coalesce(organization, ?4),
                        listed = 1, updated_at = ?2
                  WHERE id = ?1",
                bind![
                    person.get(),
                    now,
                    details.title.clone(),
                    details.company.clone()
                ],
            )
            .await?;
            promote(&transaction, person).await
        })
        .await?;
        Ok(postio_model::SenderPrior {
            saved_at: held.0.map(from_millis),
            title: held.1,
            organization: held.2,
            added,
        })
    }

    pub async fn restore_sender(
        &self,
        person: ContactId,
        prior: &postio_model::SenderPrior,
    ) -> Result<()> {
        for (kind, value) in &prior.added {
            self.set_detail(person, *kind, value, None).await?;
        }
        sql::execute(
            self.connection,
            "UPDATE contacts SET saved_at = ?2, title = ?3, organization = ?4, updated_at = ?5
              WHERE id = ?1",
            bind![
                person.get(),
                prior.saved_at.map(|at| at.as_millisecond()),
                prior.title.clone(),
                prior.organization.clone(),
                to_millis(jiff::Timestamp::now())
            ],
        )
        .await?;
        Ok(())
    }
}
