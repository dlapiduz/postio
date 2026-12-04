//! People, the addresses they own, and what the mail says about them (specs/005-contacts).
//! `addresses.contact_id` is the single owner; `contact_sightings` is per-(address, account)
//! evidence that never moves when people are joined or split.
//! An address is suppressed exactly when its owner is not `live`, so a later message from a deleted
//! person's address does not bring them back.

use std::collections::{BTreeMap, BTreeSet};

const CARD_KEY_ROWS: u32 = 64;

use postio_model::{
    AccountId, AddressId, Contact, ContactAddress, ContactId, ContactKind, ContactListRow,
    ContactSource, ContactState, ContactView, EmailAddress, KindSignals, KindSource, Message,
    MessageId, ShowAs,
};

use super::{from_millis, to_millis};

use crate::error::{Error, Result};
use crate::sql::{self, RowExt as _, bind};
use crate::store::Connection;
use turso::Row;

#[derive(Debug)]
pub struct ContactRepository<'a> {
    connection: &'a Connection,
}

pub(super) const PERSON_COLUMNS: &str = "id, name, organization, note, source, state, \
     preferred_address, seen_name, times_seen, last_seen_at, written, kind, kind_source, \
     saved_at, given_name, family_name, show_as, title";

pub(super) const PERSON_COLUMNS_C: &str = "c.id, c.name, c.organization, c.note, c.source, \
     c.state, c.preferred_address, c.seen_name, c.times_seen, c.last_seen_at, c.written, \
     c.kind, c.kind_source, c.saved_at, c.given_name, c.family_name, c.show_as, c.title";

const PERSON_WIDTH: usize = 18;

pub const KIND_WINDOW: i64 = 50;

/// Spelled exactly as `idx_contacts_rank` declares it: the planner reads an expression index only
/// through the identical expression.
pub(super) const RANK_ORDER: &str = "CASE WHEN source = 'mail' THEN 1 ELSE 0 END, \
     last_seen_at DESC, times_seen DESC, id";

/// Needs `a` (addresses) and a `LEFT JOIN`ed `s` (contact_sightings), grouped by `a.id`.
const ADDRESS_COLUMNS: &str = "a.id, a.address,
       (SELECT s2.last_name FROM contact_sightings s2
         WHERE s2.address_id = a.id AND s2.last_name IS NOT NULL
         ORDER BY s2.last_seen_at DESC LIMIT 1),
       coalesce(sum(s.times_seen), 0), max(s.last_seen_at), coalesce(sum(s.times_written), 0)";

struct Seen<'m> {
    address: &'m EmailAddress,
    written: bool,
    sender: bool,
}

struct Recording<'m> {
    account: i64,
    at: i64,
    own: &'m [String],
    /// 0 for a message never stored (no ring entry).
    message: i64,
    read: bool,
}

impl<'a> ContactRepository<'a> {
    pub fn new(connection: &'a Connection) -> Self {
        Self { connection }
    }

    /// `own` addresses are never recorded, but decide "written to": when `From` is one of them,
    /// every `To`/`Cc`/`Bcc` was written to by the user.
    ///
    /// Returns how many distinct correspondents were recorded; one appearing twice in a message is
    /// one sighting. Call once per message, on first insert, so re-enumeration does not double
    /// count.
    pub async fn record_message(&self, message: &Message, own: &[EmailAddress]) -> Result<usize> {
        let at = (message.best_date()).as_millisecond();
        let account = message.account_id.get();
        let is_own = |address: &EmailAddress| own.iter().any(|mine| mine.same_address(address));
        let from_user = message.from.iter().any(is_own);
        let written: BTreeSet<String> = if from_user {
            message
                .all_recipients()
                .map(EmailAddress::normalized)
                .collect()
        } else {
            BTreeSet::new()
        };

        let own_normalized: Vec<String> = own.iter().map(EmailAddress::normalized).collect();
        let mut seen: Vec<Seen<'_>> = Vec::new();
        for address in message
            .from
            .iter()
            .chain(&message.sender)
            .chain(&message.reply_to)
            .chain(message.all_recipients())
        {
            if address.address.trim().is_empty() || is_own(address) {
                continue;
            }
            let normalized = address.normalized();
            if seen.iter().any(|s| s.address.normalized() == normalized) {
                continue;
            }
            seen.push(Seen {
                address,
                written: written.contains(&normalized),
                sender: message.from.iter().any(|from| from.same_address(address)),
            });
        }

        let recording = Recording {
            account,
            at,
            own: &own_normalized,
            message: message.id.get(),
            read: message.flags.contains(&postio_model::Flag::Seen),
        };
        let recording = &recording;
        sql::in_scope(self.connection, |transaction| async move {
            for one in &seen {
                record_in(&transaction, recording, one).await?;
            }
            Ok(seen.len())
        })
        .await
    }

    pub async fn get(&self, id: ContactId) -> Result<Option<Contact>> {
        let person = sql::first(
            self.connection,
            &format!("SELECT {PERSON_COLUMNS} FROM contacts WHERE id = ?1"),
            [id.get()],
            read_person,
        )
        .await?;
        match person {
            Some(person) => Ok(self.with_addresses(vec![person]).await?.pop()),
            None => Ok(None),
        }
    }

    pub async fn by_address(&self, address: &str) -> Result<Option<Contact>> {
        let person = sql::first(
            self.connection,
            &format!(
                "SELECT {PERSON_COLUMNS_C} FROM addresses a
                   JOIN contacts c ON c.id = a.contact_id
                  WHERE a.address_normalized = ?1"
            ),
            [address.to_lowercase()],
            read_person,
        )
        .await?;
        match person {
            Some(person) => Ok(self.with_addresses(vec![person]).await?.pop()),
            None => Ok(None),
        }
    }

    pub async fn inbox_mail_from(
        &self,
        person: ContactId,
    ) -> Result<BTreeMap<AccountId, Vec<MessageId>>> {
        let rows = sql::all_unbounded(
            self.connection,
            "SELECT m.account_id, m.id FROM addresses a
               JOIN recipients r ON r.address_id = a.id AND r.kind = 'from'
               JOIN messages m ON m.id = r.message_id
               JOIN mailboxes b ON b.id = m.mailbox_id
              WHERE a.contact_id = ?1 AND b.role = 'inbox' AND m.deleted_locally = 0
              ORDER BY m.account_id, m.id",
            [person.get()],
            |row| Ok((AccountId::new(row.int(0)?), MessageId::new(row.int(1)?))),
        )
        .await?;
        let mut by_account: BTreeMap<AccountId, Vec<MessageId>> = BTreeMap::new();
        for (account, message) in rows {
            by_account.entry(account).or_default().push(message);
        }
        Ok(by_account)
    }

    /// Banded, never ranked across: a person the user made or imported outranks every person known
    /// only from mail, since frequency is not evidence the user wants to write back. Within a band,
    /// most recent leads, then frequency (#424, #476).
    ///
    /// Runs on the UI thread: two statements, neither a full scan.
    pub async fn complete(&self, prefix: &str, limit: u32) -> Result<Vec<Contact>> {
        let prefix = prefix.trim().to_lowercase();
        let people = if prefix.is_empty() {
            sql::all(
                self.connection,
                &format!(
                    "SELECT {PERSON_COLUMNS} FROM contacts WHERE state = 'live'
                      ORDER BY {RANK_ORDER} LIMIT ?1"
                ),
                [i64::from(limit)],
                read_person,
            )
            .await?
        } else {
            let upper = term_upper_bound(&prefix);
            sql::all(
                self.connection,
                &format!(
                    "SELECT {PERSON_COLUMNS} FROM contacts
                      WHERE state = 'live'
                        AND id IN (SELECT contact_id FROM contact_terms
                                    WHERE term >= ?1 AND term < ?2)
                      ORDER BY {RANK_ORDER} LIMIT ?3"
                ),
                bind![prefix, upper, i64::from(limit)],
                read_person,
            )
            .await?
        };
        self.with_addresses(people).await
    }

    /// One statement; `limit` caps the addresses so the `@` finder's in-memory scoring stays
    /// bounded.
    pub async fn people(&self, limit: u32) -> Result<Vec<Contact>> {
        let rows = sql::all(
            self.connection,
            &format!(
                "SELECT {PERSON_COLUMNS_C}, {ADDRESS_COLUMNS}
                   FROM contacts c
                   JOIN addresses a ON a.contact_id = c.id
                   LEFT JOIN contact_sightings s ON s.address_id = a.id
                  WHERE c.state = 'live'
                  GROUP BY a.id
                  ORDER BY CASE WHEN c.source = 'mail' THEN 1 ELSE 0 END,
                           c.last_seen_at DESC, c.times_seen DESC, c.id, a.id
                  LIMIT ?1"
            ),
            [i64::from(limit)],
            |row| Ok((read_person(row)?, read_address(row, PERSON_WIDTH)?)),
        )
        .await?;

        let mut people: Vec<Contact> = Vec::new();
        for (person, address) in rows {
            match people.last_mut() {
                Some(last) if last.id == person.id => last.addresses.push(address),
                _ => {
                    let mut person = person;
                    person.addresses.push(address);
                    people.push(person);
                }
            }
        }
        for person in &mut people {
            put_preferred_first(person);
        }
        Ok(people)
    }

    /// An address nobody owns, or a deleted person owns, becomes this person's and keeps its
    /// sighting history; one a live person owns is refused with [`Error::AddressOwned`], since
    /// taking it is the user's decision.
    pub async fn create(
        &self,
        name: Option<&str>,
        addresses: &[EmailAddress],
    ) -> Result<ContactId> {
        let name = name
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(str::to_owned);
        let now = to_millis(jiff::Timestamp::now());
        sql::in_scope(self.connection, |transaction| async move {
            let mut claimed: Vec<(i64, Option<i64>)> = Vec::new();
            for address in addresses {
                refuse_own(&transaction, address).await?;
                let (id, owner) = address_and_owner(&transaction, address).await?;
                if let Some((owner, state)) = &owner
                    && state == "live"
                {
                    return Err(Error::AddressOwned {
                        address: id,
                        owner: *owner,
                    });
                }
                claimed.push((id, owner.map(|(id, _)| id)));
            }
            let Some(&(first, _)) = claimed.first() else {
                return Err(Error::ForbiddenTransition {
                    what: "contact",
                    reason: "a person owns at least one address".into(),
                });
            };
            sql::execute(
                &transaction,
                "INSERT INTO contacts (name, source, state, preferred_address, sort_key,
                                       name_key, listed, created_at, updated_at)
                 VALUES (?1, 'user', 'live', ?2, '', '', 1, ?3, ?3)",
                bind![name, first, now],
            )
            .await?;
            let person = transaction.last_insert_rowid();
            let mut previous: BTreeSet<i64> = BTreeSet::new();
            for (address, owner) in &claimed {
                sql::execute(
                    &transaction,
                    "UPDATE addresses SET contact_id = ?2 WHERE id = ?1",
                    bind![*address, person],
                )
                .await?;
                previous.extend(*owner);
            }
            refresh(&transaction, person).await?;
            for owner in previous {
                settle_after_losing_addresses(&transaction, owner, Some(person)).await?;
            }
            Ok(ContactId::new(person))
        })
        .await
    }

    /// For mail stored before contacts existed. Sightings are folded in SQL per account, so cost
    /// does not follow the message count. The user's own addresses are refused.
    pub async fn ensure_for_address(&self, address: AddressId) -> Result<ContactId> {
        sql::in_scope(self.connection, |transaction| async move {
            match adopt(&transaction, address.get()).await? {
                Some(person) => Ok(ContactId::new(person)),
                None => Err(Error::ForbiddenTransition {
                    what: "contact",
                    reason: "that address is one of yours".into(),
                }),
            }
        })
        .await
    }

    /// Never saved, so the setting does not put them in the Contacts list. Refuses the user's own
    /// address.
    pub async fn person_for_email(&self, email: &EmailAddress) -> Result<ContactId> {
        let email = email.clone();
        sql::in_scope(self.connection, |transaction| async move {
            refuse_own(&transaction, &email).await?;
            let (address, owner) = address_and_owner(&transaction, &email).await?;
            if let Some((owner, _)) = owner {
                return Ok(ContactId::new(owner));
            }
            match adopt(&transaction, address).await? {
                Some(person) => Ok(ContactId::new(person)),
                None => Err(Error::ForbiddenTransition {
                    what: "contact",
                    reason: "that address is one of yours".into(),
                }),
            }
        })
        .await
    }

    /// At most four reads, by key over the person's addresses: cost follows their addresses, never
    /// their mail. `since_month` is a [`postio_model::month_key`].
    pub async fn stats(
        &self,
        person: ContactId,
        since_month: i64,
    ) -> Result<postio_model::ContactStats> {
        let owned: Vec<i64> = sql::all(
            self.connection,
            &Self::explain_stats(1)[0],
            [person.get()],
            |row| row.col(0),
        )
        .await?;
        if owned.is_empty() {
            return Ok(postio_model::ContactStats::default());
        }
        let queries = Self::explain_stats(owned.len());
        let ids =
            || -> Vec<turso::Value> { owned.iter().map(|id| turso::Value::Integer(*id)).collect() };

        let (messages, from_you, opened, last): (i64, i64, i64, Option<i64>) =
            sql::one(self.connection, &queries[1], ids(), |row| {
                Ok((row.col(0)?, row.col(1)?, row.col(2)?, row.col(3)?))
            })
            .await?;

        let mut bound = ids();
        bound.push(turso::Value::Integer(since_month));
        let months: Vec<(i64, u32)> =
            sql::all_unbounded(self.connection, &queries[2], bound, |row| {
                Ok((
                    row.col(0)?,
                    u32::try_from(row.col::<i64>(1)?.max(0)).unwrap_or(u32::MAX),
                ))
            })
            .await?;

        let recent: Vec<postio_model::RecentMessage> =
            sql::all_unbounded(self.connection, &queries[3], ids(), |row| {
                Ok(postio_model::RecentMessage {
                    message: postio_model::MessageId::new(row.col(0)?),
                    at: from_millis(row.col(1)?),
                    outgoing: row.col::<String>(2)? == "out",
                })
            })
            .await?;

        let count = |n: i64| u32::try_from(n.max(0)).unwrap_or(u32::MAX);
        Ok(postio_model::ContactStats {
            messages: count(messages),
            from_you: count(from_you),
            opened: count(opened),
            last: last.map(from_millis),
            months,
            recent,
        })
    }

    pub fn explain_stats(addresses: usize) -> [String; 4] {
        let ids = (1..=addresses.max(1))
            .map(|n| format!("?{n}"))
            .collect::<Vec<_>>()
            .join(", ");
        let since = addresses.max(1) + 1;
        [
            "SELECT id FROM addresses WHERE contact_id = ?1 ORDER BY id LIMIT 1000".to_owned(),
            format!(
                "SELECT coalesce(sum(times_seen), 0), coalesce(sum(times_written), 0),
                        coalesce(sum(seen_count), 0), max(last_seen_at)
                   FROM contact_sightings WHERE address_id IN ({ids})"
            ),
            format!(
                "SELECT month, sum(n) FROM address_months
                  WHERE address_id IN ({ids}) AND month >= ?{since}
                  GROUP BY month ORDER BY month"
            ),
            format!(
                "SELECT message_id, at, direction FROM address_recent
                  WHERE address_id IN ({ids})
                  ORDER BY at DESC, message_id DESC LIMIT {}",
                postio_model::RECENT
            ),
        ]
    }

    /// Waiting-on-user items first. Found through each address's ring of newest messages, so the
    /// read is bounded by that, not by the person's mail.
    pub async fn open_items(
        &self,
        person: ContactId,
        limit: u32,
    ) -> Result<Vec<postio_model::OpenItem>> {
        use postio_model::{OpenItem, OpenSide};
        let owned: Vec<i64> = sql::all(
            self.connection,
            &Self::explain_stats(1)[0],
            [person.get()],
            |row| row.col(0),
        )
        .await?;
        if owned.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        let queries = Self::explain_open_items(owned.len());
        let mut bound: Vec<turso::Value> =
            owned.iter().map(|id| turso::Value::Integer(*id)).collect();
        bound.push(turso::Value::Integer(i64::from(limit)));
        let you: Vec<(i64, String)> =
            sql::all_unbounded(self.connection, &queries[0], bound.clone(), |row| {
                Ok((row.col(0)?, row.col(1)?))
            })
            .await?;
        let them: Vec<(i64, String)> =
            sql::all_unbounded(self.connection, &queries[1], bound, |row| {
                Ok((row.col(0)?, row.col(1)?))
            })
            .await?;
        let item = |side, (message, text): (i64, String)| OpenItem {
            side,
            text,
            message: postio_model::MessageId::new(message),
        };
        // One of each first, so neither side crowds the other out.
        let (mut you, mut them) = (you.into_iter(), them.into_iter());
        let mut items = Vec::new();
        while items.len() < limit as usize {
            let before = items.len();
            if let Some(next) = you.next() {
                items.push(item(OpenSide::WaitingOnYou, next));
            }
            if items.len() < limit as usize
                && let Some(next) = them.next()
            {
                items.push(item(OpenSide::WaitingOnThem, next));
            }
            if items.len() == before {
                break;
            }
        }
        Ok(items)
    }

    /// Filtered when filed away and not restored, Digest when a digest rule holds it, Inbox
    /// otherwise or with no mail.
    pub async fn default_arrival(&self, person: ContactId) -> Result<postio_model::ContactArrival> {
        use postio_model::ContactArrival;
        let owned: Vec<i64> = sql::all(
            self.connection,
            &Self::explain_stats(1)[0],
            [person.get()],
            |row| row.col(0),
        )
        .await?;
        if owned.is_empty() {
            return Ok(ContactArrival::Inbox);
        }
        let bound: Vec<turso::Value> = owned.iter().map(|id| turso::Value::Integer(*id)).collect();
        let found: Vec<String> = sql::all_unbounded(
            self.connection,
            &Self::explain_default_arrival(owned.len())[0],
            bound,
            |row| row.col(0),
        )
        .await?;
        Ok(found
            .first()
            .and_then(|name| ContactArrival::from_name(name))
            .unwrap_or(ContactArrival::Inbox))
    }

    pub fn explain_default_arrival(addresses: usize) -> [String; 1] {
        let ids = (1..=addresses.max(1))
            .map(|n| format!("?{n}"))
            .collect::<Vec<_>>()
            .join(", ");
        [format!(
            "SELECT CASE WHEN f.message_id IS NOT NULL THEN 'filtered'
                        WHEN h.message_id IS NOT NULL THEN 'digest'
                        ELSE 'inbox' END
               FROM address_recent r
               LEFT JOIN filter_decisions f ON f.message_id = r.message_id AND f.restored_at IS NULL
               LEFT JOIN digest_holds h ON h.message_id = r.message_id
              WHERE r.address_id IN ({ids}) AND r.direction = 'in'
              ORDER BY r.at DESC, r.message_id DESC LIMIT 1"
        )]
    }

    pub fn explain_open_items(addresses: usize) -> [String; 2] {
        let ids = (1..=addresses.max(1))
            .map(|n| format!("?{n}"))
            .collect::<Vec<_>>()
            .join(", ");
        let limit = addresses.max(1) + 1;
        [
            format!(
                "SELECT r.message_id, coalesce(k.excerpt, 'An invitation') FROM address_recent r
                   JOIN markers k ON k.message_id = r.message_id AND k.dismissed_at IS NULL
                  WHERE r.address_id IN ({ids}) AND r.direction = 'in'
                  ORDER BY r.at DESC, r.message_id DESC LIMIT ?{limit}"
            ),
            format!(
                "SELECT r.message_id, coalesce(m.subject, '(no subject)') FROM address_recent r
                   JOIN reminders d ON d.anchor_message_id = r.message_id
                    AND d.cancelled_at IS NULL AND d.settled_at IS NULL
                   JOIN messages m ON m.id = r.message_id
                  WHERE r.address_id IN ({ids}) AND r.direction = 'out'
                  ORDER BY r.at DESC, r.message_id DESC LIMIT ?{limit}"
            ),
        ]
    }

    /// Read from a handful of rows the triggers keep.
    pub async fn kind_counts(&self) -> Result<Vec<(ContactKind, u32, u32)>> {
        let rows: Vec<(String, i64, i64)> = sql::all_unbounded(
            self.connection,
            "SELECT kind, total, saved FROM contact_counts WHERE total > 0 ORDER BY kind",
            (),
            |row| Ok((row.col(0)?, row.col(1)?, row.col(2)?)),
        )
        .await?;
        let count = |n: i64| u32::try_from(n.max(0)).unwrap_or(u32::MAX);
        rows.into_iter()
            .map(|(kind, total, saved)| {
                ContactKind::from_name(&kind)
                    .map(|kind| (kind, count(total), count(saved)))
                    .ok_or(Error::UnknownEnum {
                        column: "contact_counts.kind",
                        value: kind,
                    })
            })
            .collect()
    }

    /// Newest first, strictly below `before`. `last` is where the next batch starts; `done` says
    /// this one reached the end. Safe beside live sync: an address with a person is not in the
    /// walk.
    pub async fn catch_up_batch(&self, before: Option<AddressId>, limit: u32) -> Result<CatchUp> {
        let before = before.map_or(i64::MAX, AddressId::get);
        sql::in_scope(self.connection, |transaction| async move {
            let walk: Vec<i64> = sql::all(
                &transaction,
                Self::explain_unowned(),
                bind![before, i64::from(limit)],
                |row| row.col(0),
            )
            .await?;
            let mut made = 0;
            for address in &walk {
                if adopt(&transaction, *address).await?.is_some() {
                    made += 1;
                }
            }
            Ok(CatchUp {
                made,
                last: walk.last().copied().map(AddressId::new),
                done: walk.len() < limit as usize,
            })
        })
        .await
    }

    pub async fn unowned_count(&self) -> Result<u64> {
        let count = sql::scalar(
            self.connection,
            "SELECT count(*) FROM addresses a
              WHERE a.contact_id IS NULL
                AND a.address_normalized NOT IN (SELECT lower(address) FROM accounts)
                AND a.address_normalized NOT IN (SELECT lower(address) FROM identities)
                AND EXISTS (SELECT 1 FROM recipients r
                             WHERE r.address_id = a.id AND r.message_id IS NOT NULL)",
            (),
        )
        .await?;
        Ok(count.max(0) as u64)
    }

    pub fn explain_unowned() -> &'static str {
        "SELECT a.id FROM addresses a
          WHERE a.contact_id IS NULL AND a.id < ?1
            AND a.address_normalized NOT IN (SELECT lower(address) FROM accounts)
            AND a.address_normalized NOT IN (SELECT lower(address) FROM identities)
            AND EXISTS (SELECT 1 FROM recipients r
                         WHERE r.address_id = a.id AND r.message_id IS NOT NULL)
          ORDER BY a.id DESC
          LIMIT ?2"
    }

    /// Counted over the newest [`KIND_WINDOW`] messages from their preferred address, so cost is
    /// the same for one message or ten thousand. `None` for someone not live.
    pub async fn kind_signals(&self, person: ContactId) -> Result<Option<KindSignals>> {
        type Head = (Option<String>, Option<String>, Option<String>, i64, i64);
        let head: Option<Head> = sql::first(
            self.connection,
            "SELECT a.address, c.name, c.seen_name, c.written, a.id
               FROM contacts c JOIN addresses a ON a.id = c.preferred_address
              WHERE c.id = ?1 AND c.state = 'live'",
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
        let Some((address, name, seen_name, written, preferred)) = head else {
            return Ok(None);
        };
        let address = address.unwrap_or_default();
        let window: (i64, i64, i64, i64, i64, i64, i64, i64) = sql::one(
            self.connection,
            Self::explain_kind_window(),
            bind![preferred, KIND_WINDOW],
            |row| {
                Ok((
                    row.col(0)?,
                    row.col(1)?,
                    row.col(2)?,
                    row.col(3)?,
                    row.col(4)?,
                    row.col(5)?,
                    row.col(6)?,
                    row.col(7)?,
                ))
            },
        )
        .await?;
        let domain = address.rsplit_once('@').map(|(_, d)| d.to_lowercase());
        let people_at_domain =
            match domain {
                Some(domain) => sql::scalar(
                    self.connection,
                    "SELECT count(*) FROM contact_terms t JOIN contacts c ON c.id = t.contact_id
                      WHERE t.term = ?1 AND c.state = 'live' AND c.kind = 'person' AND c.id <> ?2",
                    bind![domain, person.get()],
                )
                .await?,
                None => 0,
            };
        let count = |n: i64| u32::try_from(n.max(0)).unwrap_or(u32::MAX);
        Ok(Some(KindSignals {
            address,
            name: name.or(seen_name),
            messages: count(window.0),
            with_list_id: count(window.1),
            with_list_precedence: count(window.2),
            with_unsubscribe: count(window.3),
            with_bulk: count(window.4),
            with_junk: count(window.5),
            with_auto_generated: count(window.6),
            with_auto_replied: count(window.7),
            written_to: count(written),
            people_at_domain: count(people_at_domain),
        }))
    }

    /// `?1` is the address, `?2` the window size. Walks `idx_recipients_address` newest first, so
    /// it reads the window and no more.
    pub fn explain_kind_window() -> &'static str {
        "SELECT count(*),
                coalesce(sum(CASE WHEN m.list_id IS NOT NULL THEN 1 ELSE 0 END), 0),
                coalesce(sum(CASE WHEN (m.automation & 2) <> 0 THEN 1 ELSE 0 END), 0),
                coalesce(sum(CASE WHEN m.unsubscribe_offered = 1 THEN 1 ELSE 0 END), 0),
                coalesce(sum(CASE WHEN (m.automation & 1) <> 0 THEN 1 ELSE 0 END), 0),
                coalesce(sum(CASE WHEN (m.automation & 4) <> 0 THEN 1 ELSE 0 END), 0),
                coalesce(sum(CASE WHEN (m.automation & 8) <> 0 THEN 1 ELSE 0 END), 0),
                coalesce(sum(CASE WHEN (m.automation & 16) <> 0 THEN 1 ELSE 0 END), 0)
           FROM (SELECT message_id FROM recipients
                  WHERE address_id = ?1 AND kind = 'from' AND message_id IS NOT NULL
                  ORDER BY id DESC LIMIT ?2) w
           JOIN messages m ON m.id = w.message_id"
    }

    /// No cursor: deciding someone takes them out of the walk, and a start where everyone is
    /// decided is one seek finding nothing. A kind the user chose is excluded.
    pub async fn pending_kinds(&self, version: u32, limit: u32) -> Result<Vec<ContactId>> {
        sql::all(
            self.connection,
            Self::explain_pending_kinds(),
            bind![i64::from(version), i64::from(limit)],
            |row| Ok(ContactId::new(row.col(0)?)),
        )
        .await
    }

    pub fn explain_pending_kinds() -> &'static str {
        "SELECT id FROM contacts
          WHERE state = 'live' AND kind_source = 'detected' AND kind_version < ?1
          LIMIT ?2"
    }

    pub async fn set_detected_kind(
        &self,
        person: ContactId,
        kind: ContactKind,
        version: u32,
    ) -> Result<()> {
        sql::execute(
            self.connection,
            "UPDATE contacts SET kind = ?2, kind_version = ?3
              WHERE id = ?1 AND kind_source = 'detected'",
            bind![person.get(), kind.as_str(), i64::from(version)],
        )
        .await?;
        Ok(())
    }

    /// One statement whatever the number of people.
    pub(super) async fn with_addresses(&self, mut people: Vec<Contact>) -> Result<Vec<Contact>> {
        if people.is_empty() {
            return Ok(people);
        }
        let placeholders = (1..=people.len())
            .map(|i| format!("?{i}"))
            .collect::<Vec<_>>()
            .join(", ");
        let ids: Vec<turso::Value> = people
            .iter()
            .map(|p| turso::Value::Integer(p.id.get()))
            .collect();
        let rows = sql::all_unbounded(
            self.connection,
            &format!(
                "SELECT a.contact_id, {ADDRESS_COLUMNS}
                   FROM addresses a
                   LEFT JOIN contact_sightings s ON s.address_id = a.id
                  WHERE a.contact_id IN ({placeholders})
                  GROUP BY a.id
                  ORDER BY a.id"
            ),
            ids,
            |row| Ok((row.col::<i64>(0)?, read_address(row, 1)?)),
        )
        .await?;
        let mut by_person: BTreeMap<i64, Vec<ContactAddress>> = BTreeMap::new();
        for (person, address) in rows {
            by_person.entry(person).or_default().push(address);
        }
        for person in &mut people {
            person.addresses = by_person.remove(&person.id.get()).unwrap_or_default();
            put_preferred_first(person);
        }
        Ok(people)
    }
}

fn kind_first_sql() -> String {
    format!(
        "SELECT {LIST_COLUMNS} FROM contacts c
           {LIST_JOINS}
          WHERE c.state = 'live' AND c.kind = ?1
          ORDER BY c.sort_key, c.id LIMIT ?2"
    )
}

fn kind_next_sql() -> String {
    format!(
        "SELECT {LIST_COLUMNS} FROM contacts c
           {LIST_JOINS}
          WHERE c.state = 'live' AND c.kind = ?1
            AND c.sort_key >= ?2 AND (c.sort_key > ?2 OR c.id > ?3)
          ORDER BY c.sort_key, c.id LIMIT ?4"
    )
}

impl ContactRepository<'_> {
    /// One seek over the kind index per kind, each at most `skip + limit` rows, merged in name
    /// order.
    pub async fn page_kinds(
        &self,
        kinds: &[ContactKind],
        after: Option<&ContactCursor>,
        skip: u32,
        limit: u32,
    ) -> Result<Vec<ContactListRow>> {
        let wanted = i64::from(skip) + i64::from(limit);
        let mut rows: Vec<ContactListRow> = Vec::new();
        for kind in kinds {
            let found = match after {
                None => {
                    sql::all(
                        self.connection,
                        &kind_first_sql(),
                        bind![kind.as_str(), wanted],
                        read_list_row,
                    )
                    .await?
                }
                Some(cursor) => {
                    sql::all(
                        self.connection,
                        &kind_next_sql(),
                        bind![kind.as_str(), cursor.sort_key, cursor.id.get(), wanted],
                        read_list_row,
                    )
                    .await?
                }
            };
            rows.extend(found);
        }
        rows.sort_by(|a, b| (&a.sort_key, a.id.get()).cmp(&(&b.sort_key, b.id.get())));
        Ok(rows
            .into_iter()
            .skip(skip as usize)
            .take(limit as usize)
            .collect())
    }

    /// `None` for someone not in the list (another kind, deleted, or no one).
    pub async fn position_in(
        &self,
        kinds: &[ContactKind],
        person: ContactId,
    ) -> Result<Option<u32>> {
        let found: Option<(String, String)> = sql::first(
            self.connection,
            "SELECT sort_key, kind FROM contacts WHERE id = ?1 AND state = 'live'",
            [person.get()],
            |row| Ok((row.col(0)?, row.col(1)?)),
        )
        .await?;
        let Some((key, kind)) = found else {
            return Ok(None);
        };
        if !kinds.iter().any(|k| k.as_str() == kind) {
            return Ok(None);
        }
        let mut before = 0_i64;
        for kind in kinds {
            before += sql::scalar(
                self.connection,
                "SELECT count(*) FROM contacts
                  WHERE state = 'live' AND kind = ?1
                    AND (sort_key < ?2 OR (sort_key = ?2 AND id < ?3))",
                bind![kind.as_str(), key.clone(), person.get()],
            )
            .await?;
        }
        Ok(Some(u32::try_from(before).unwrap_or(u32::MAX)))
    }

    pub async fn filtered_kinds(
        &self,
        kinds: &[ContactKind],
        text: &str,
        cap: u32,
    ) -> Result<Vec<ContactListRow>> {
        self.filtered_in(ContactView::Everyone, kinds, text, cap)
            .await
    }

    /// A handful of rows and three capped counts. With `look_for_duplicates` false the pairs are
    /// not counted.
    pub async fn overview(
        &self,
        look_for_duplicates: bool,
    ) -> Result<postio_model::ContactsOverview> {
        use postio_model::{ContactTab, ContactsOverview, REVIEW_CAP, ReviewSummary};
        let counts = self.kind_counts().await?;
        let of = |kinds: &[ContactKind]| -> u32 {
            counts
                .iter()
                .filter(|(kind, _, _)| kinds.contains(kind))
                .map(|(_, total, _)| *total)
                .sum()
        };
        let saved: u32 = counts.iter().map(|(_, _, saved)| *saved).sum();
        let capped = |count: i64| {
            u32::try_from(count.max(0))
                .unwrap_or(u32::MAX)
                .min(REVIEW_CAP)
        };
        let duplicates = if !look_for_duplicates {
            0
        } else {
            let pairs: Vec<i64> = sql::all_unbounded(
                self.connection,
                &format!("SELECT count(*) FROM ({SUGGESTION_PAIRS})"),
                bind![i64::from(REVIEW_CAP)],
                |row| row.col(0),
            )
            .await?;
            capped(pairs.first().copied().unwrap_or(0))
        };
        let frequent = sql::scalar(
            self.connection,
            Self::explain_review()[0],
            bind![i64::from(REVIEW_CAP)],
        )
        .await?;
        let waiting = self.unowned_count().await?;
        let people = u64::from(of(&ContactKind::ALL));
        Ok(ContactsOverview {
            total: of(&ContactKind::ALL),
            saved,
            tabs: ContactTab::ALL
                .iter()
                .map(|tab| (*tab, of(tab.kinds())))
                .collect(),
            review: ReviewSummary {
                duplicates,
                bounced: capped(
                    sql::scalar(
                        self.connection,
                        "SELECT count(*) FROM (SELECT 1 FROM addresses
                          WHERE bounced_at > ?1 AND contact_id IS NOT NULL LIMIT ?2)",
                        bind![
                            to_millis(
                                jiff::Timestamp::now()
                                    - jiff::SignedDuration::from_hours(24 * (BOUNCE_RECENT_DAYS))
                            ),
                            i64::from(REVIEW_CAP)
                        ],
                    )
                    .await?,
                ),
                frequent_unsaved: capped(frequent),
            },
            building: (waiting > 0).then(|| {
                (
                    u32::try_from(people).unwrap_or(u32::MAX),
                    u32::try_from(people + waiting).unwrap_or(u32::MAX),
                )
            }),
        })
    }

    pub fn explain_review() -> [&'static str; 1] {
        ["SELECT count(*) FROM (SELECT 1 FROM contacts
           WHERE saved_at IS NULL AND kind = 'person' AND written >= 3
             AND ignored_at IS NULL AND state = 'live' LIMIT ?1)"]
    }

    /// A fixed number of statements over the person's addresses. `None` for someone not there.
    pub async fn card(
        &self,
        person: ContactId,
        since_month: i64,
    ) -> Result<Option<postio_model::ContactCardRead>> {
        use postio_model::{CARD_RECENT, FileChip, IssueRead};
        let Some(detail) = self.detail(person).await? else {
            return Ok(None);
        };
        let stats = self.stats(person, since_month).await?;
        let open = self.open_items(person, CARD_RECENT).await?;
        let settings = super::ContactSettingsRepository::new(self.connection)
            .get(person)
            .await?;
        let default_arrival = self.default_arrival(person).await?;
        let owned: Vec<i64> = sql::all(
            self.connection,
            &Self::explain_stats(1)[0],
            [person.get()],
            |row| row.col(0),
        )
        .await?;
        let (mut files, mut issues) = (Vec::new(), Vec::new());
        if !owned.is_empty() {
            let queries = Self::explain_card_recent(owned.len());
            let mut bound: Vec<turso::Value> =
                owned.iter().map(|id| turso::Value::Integer(*id)).collect();
            bound.push(turso::Value::Integer(i64::from(CARD_RECENT)));
            files = sql::all_unbounded(self.connection, &queries[0], bound.clone(), |row| {
                Ok(FileChip {
                    name: row.col::<Option<String>>(0)?.unwrap_or_default(),
                    mime: row.col(1)?,
                })
            })
            .await?;
            issues = sql::all_unbounded(self.connection, &queries[1], bound, |row| {
                Ok(IssueRead {
                    message: postio_model::MessageId::new(row.col(0)?),
                    subject: row.col(1)?,
                    at: from_millis(row.col(2)?),
                    opened: row.col::<i64>(3)? != 0,
                })
            })
            .await?;
        }
        Ok(Some(postio_model::ContactCardRead {
            person: detail.person,
            groups: detail.groups,
            stats,
            open,
            settings,
            default_arrival,
            files,
            issues,
            address_notes: self.address_notes(person).await?,
            keys: self.card_keys(&owned).await?,
        }))
    }

    async fn card_keys(&self, owned: &[i64]) -> Result<Vec<postio_model::CardKey>> {
        if owned.is_empty() {
            return Ok(Vec::new());
        }
        let mut bound: Vec<turso::Value> =
            owned.iter().map(|id| turso::Value::Integer(*id)).collect();
        bound.push(turso::Value::Integer(i64::from(CARD_KEY_ROWS)));
        let rows: Vec<(String, String, Option<String>, i64, bool, bool)> = sql::all_unbounded(
            self.connection,
            &Self::explain_card_keys(owned.len()),
            bound,
            |row| {
                Ok((
                    row.col(0)?,
                    row.col(1)?,
                    row.col(2)?,
                    row.col(3)?,
                    row.col::<i64>(4)? != 0,
                    row.col::<Option<i64>>(5)?.is_some(),
                ))
            },
        )
        .await?;
        let mut keys: Vec<postio_model::CardKey> = Vec::new();
        for (fingerprint, address, source, first_seen, revoked, accepted) in rows {
            let same = keys
                .last_mut()
                .filter(|key| key.fingerprint == fingerprint && key.address == address);
            match same {
                Some(key) => key.sources.extend(source),
                None => keys.push(postio_model::CardKey {
                    fingerprint,
                    sources: source.into_iter().collect(),
                    address,
                    first_seen,
                    revoked,
                    accepted,
                }),
            }
        }
        Ok(keys)
    }

    pub fn explain_card_keys(addresses: usize) -> String {
        let ids = (1..=addresses.max(1))
            .map(|n| format!("?{n}"))
            .collect::<Vec<_>>()
            .join(", ");
        let limit = addresses.max(1) + 1;
        format!(
            "SELECT k.fingerprint, a.address, s.source, k.first_seen, k.revoked, c.accepted_at
               FROM public_key_addresses pa
               JOIN public_keys k ON k.fingerprint = pa.fingerprint
               JOIN addresses a ON a.id = pa.address_id
               LEFT JOIN public_key_sources s ON s.fingerprint = pa.fingerprint
               LEFT JOIN contact_accepted_keys c ON c.address_id = pa.address_id
                                                AND c.fingerprint = pa.fingerprint
              WHERE pa.address_id IN ({ids})
              ORDER BY k.first_seen, k.fingerprint, a.address, s.source
              LIMIT ?{limit}"
        )
    }

    pub fn explain_card_recent(addresses: usize) -> [String; 2] {
        let ids = (1..=addresses.max(1))
            .map(|n| format!("?{n}"))
            .collect::<Vec<_>>()
            .join(", ");
        let limit = addresses.max(1) + 1;
        [
            format!(
                "SELECT t.filename, t.mime_type FROM address_recent r
                   JOIN attachments t ON t.message_id = r.message_id
                                     AND t.disposition = 'attachment'
                  WHERE r.address_id IN ({ids})
                  ORDER BY r.at DESC, r.message_id DESC LIMIT ?{limit}"
            ),
            format!(
                "SELECT r.message_id, coalesce(m.subject, '(no subject)'), r.at, m.seen
                   FROM address_recent r
                   JOIN messages m ON m.id = r.message_id
                  WHERE r.address_id IN ({ids}) AND r.direction = 'in'
                  ORDER BY r.at DESC, r.message_id DESC LIMIT ?{limit}"
            ),
        ]
    }
}

mod edit;
mod evidence;
mod form_and_sync;
mod import_export;
mod ingest;
mod list;

pub use form_and_sync::{BookChanges, BookPerson, SavedForm, SyncLinkRow};
pub use import_export::{ExportRow, GroupExport};
pub use ingest::CatchUp;
pub use list::ContactCursor;

use evidence::BOUNCE_RECENT_DAYS;
pub(crate) use ingest::{term_upper_bound, words};
pub(crate) use list::release_own_address;
use list::{LIST_COLUMNS, LIST_JOINS, SUGGESTION_PAIRS, read_list_row, view_predicate};
#[cfg(feature = "test-support")]
pub(crate) use list::{list_statements, suggestion_statements};

use edit::{promote, refuse_own};
pub(super) use ingest::{address_and_owner, refresh, settle_after_losing_addresses};
use ingest::{adopt, put_preferred_first, read_settings, record_in, write_settings};

pub(super) fn read_person(row: &Row) -> Result<Contact> {
    let source: String = row.col(4)?;
    let state: String = row.col(5)?;
    let kind: String = row.col(11)?;
    let kind_source: String = row.col(12)?;
    let show_as: String = row.col(16)?;
    Ok(Contact {
        id: ContactId::new(row.col(0)?),
        name: row.col(1)?,
        organization: row.col(2)?,
        note: row.col(3)?,
        source: ContactSource::from_name(&source).ok_or_else(|| Error::UnknownEnum {
            column: "contacts.source",
            value: source.clone(),
        })?,
        state: ContactState::from_name(&state).ok_or_else(|| Error::UnknownEnum {
            column: "contacts.state",
            value: state.clone(),
        })?,
        preferred: AddressId::new(row.col::<Option<i64>>(6)?.unwrap_or(0)),
        addresses: Vec::new(),
        seen_name: row.col(7)?,
        times_seen: row.col(8)?,
        last_seen_at: row.col::<Option<i64>>(9)?.map(from_millis),
        written: row.col(10)?,
        kind: ContactKind::from_name(&kind).ok_or_else(|| Error::UnknownEnum {
            column: "contacts.kind",
            value: kind.clone(),
        })?,
        kind_source: KindSource::from_name(&kind_source).ok_or_else(|| Error::UnknownEnum {
            column: "contacts.kind_source",
            value: kind_source.clone(),
        })?,
        saved_at: row.col::<Option<i64>>(13)?.map(from_millis),
        given_name: row.col(14)?,
        family_name: row.col(15)?,
        show_as: ShowAs::from_name(&show_as).ok_or_else(|| Error::UnknownEnum {
            column: "contacts.show_as",
            value: show_as.clone(),
        })?,
        title: row.col(17)?,
    })
}

fn read_address(row: &Row, at: usize) -> Result<ContactAddress> {
    Ok(ContactAddress {
        id: AddressId::new(row.col(at)?),
        address: EmailAddress::new(
            row.col::<Option<String>>(at + 2)?,
            row.col::<String>(at + 1)?,
        ),
        times_seen: row.col(at + 3)?,
        last_seen_at: row.col::<Option<i64>>(at + 4)?.map(from_millis),
        written: row.col(at + 5)?,
    })
}

#[cfg(test)]
mod tests {
    use super::ingest::{address_terms, name_key, sort_key};
    use super::*;

    #[test]
    fn an_address_is_found_by_its_whole_self_its_parts_and_their_words() {
        let terms = address_terms(&EmailAddress::new(
            None::<String>,
            "Ada.Lovelace@Mail.Example",
        ));
        for expected in [
            "ada.lovelace@mail.example",
            "ada.lovelace",
            "ada",
            "lovelace",
            "mail.example",
            "mail",
            "example",
        ] {
            assert!(
                terms.contains(expected),
                "{expected} missing from {terms:?}"
            );
        }
    }

    #[test]
    fn the_upper_bound_sorts_after_every_extension_of_the_prefix() {
        let bound = term_upper_bound("ada");
        for term in ["ada", "adam", "ada.lovelace@example.com", "adaz\u{10ffff}"] {
            assert!(term < bound.as_str(), "{term} must fall inside the range");
        }
        assert!("adb" > bound.as_str());
    }

    #[test]
    fn names_fold_to_the_same_key_whatever_their_case_and_spacing() {
        assert_eq!(name_key("  Ada   Lovelace "), name_key("ada lovelace"));
        assert_eq!(sort_key(" Ada Lovelace"), "ada lovelace");
    }
}
