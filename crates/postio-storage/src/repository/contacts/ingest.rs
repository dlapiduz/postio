use std::collections::BTreeSet;

use postio_model::{AddressId, Contact, ContactId, ContactState, EmailAddress};

use super::super::{from_millis, to_millis};
use super::*;
use crate::error::{Error, Result};
use crate::sql::{self, bind};
use crate::store::Connection;

/// Three statements when the address has an owner and its name is unchanged (almost every call); a
/// first sighting adds two more, and a new display name adds its words to the filter index. Every
/// statement is a literal so it compiles once per connection (#728).
pub(super) async fn record_in(
    connection: &Connection,
    now: &Recording<'_>,
    seen: &Seen<'_>,
) -> Result<()> {
    let Recording {
        account, at, own, ..
    } = *now;
    type Found = (
        i64,
        Option<i64>,
        Option<String>,
        Option<String>,
        Option<i64>,
    );
    let address = seen.address;
    let normalized = address.normalized();
    let found: Option<Found> = sql::first(
        connection,
        "SELECT a.id, a.contact_id, c.name, c.seen_name, c.last_seen_at
           FROM addresses a LEFT JOIN contacts c ON c.id = a.contact_id
          WHERE a.address_normalized = ?1",
        bind![normalized],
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
    let existed = found.is_some();
    let (address_id, owner, user_name, seen_name, last_seen) = match found {
        Some(found) => found,
        // Sync writes recipients before recording, so the address row exists; a caller recording a
        // never-stored message gets one made here.
        None => (
            crate::repository::messages::address_id(connection, address).await?,
            None,
            None,
            None,
            None,
        ),
    };
    let header_name = address
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty());
    let written = i64::from(seen.written);

    sql::execute(
        connection,
        "INSERT INTO contact_sightings
             (address_id, account_id, times_seen, last_seen_at, last_name, times_written,
              seen_count)
         VALUES (?1, ?2, 1, ?3, ?4, ?5, ?6)
         ON CONFLICT (address_id, account_id) DO UPDATE SET
             times_seen = times_seen + 1,
             seen_count = seen_count + excluded.seen_count,
             last_name = CASE WHEN excluded.last_seen_at >= coalesce(last_seen_at, 0)
                              THEN coalesce(excluded.last_name, last_name)
                              ELSE last_name END,
             last_seen_at = max(coalesce(last_seen_at, excluded.last_seen_at),
                                excluded.last_seen_at),
             times_written = times_written + excluded.times_written",
        bind![
            address_id,
            account,
            at,
            header_name,
            written,
            i64::from(seen.sender && now.read)
        ],
    )
    .await?;
    note_month_and_ring(connection, address_id, now, seen).await?;

    match owner {
        None => {
            let displayed = header_name.unwrap_or(&normalized);
            sql::execute(
                connection,
                "INSERT INTO contacts (source, state, preferred_address, seen_name, sort_key,
                                       name_key, times_seen, last_seen_at, written, listed,
                                       created_at, updated_at)
                 VALUES ('mail', 'live', ?1, ?2, ?3, ?4, 1, ?5, ?6, ?6 > 0, ?5, ?5)",
                bind![
                    address_id,
                    header_name,
                    sort_key(displayed),
                    name_key(displayed),
                    at,
                    written,
                ],
            )
            .await?;
            let person = connection.last_insert_rowid();
            sql::execute(
                connection,
                "UPDATE addresses SET contact_id = ?2 WHERE id = ?1",
                bind![address_id, person],
            )
            .await?;
            let mut terms = address_terms(address);
            terms.extend(header_name.into_iter().flat_map(words));
            insert_terms(connection, person, &terms).await?;
            // Mail from before contacts began has history nothing recorded; fold it into this first
            // sighting.
            if existed && history_through(connection).await? > 0 {
                fold_sightings(connection, address_id, Some(own), true).await?;
                refresh(connection, person).await?;
            }
        }
        Some(person) => {
            let is_newest = last_seen.is_none_or(|last| at >= last);
            let renamed = header_name
                .filter(|name| is_newest && seen_name.as_deref().map(str::trim) != Some(*name));
            match renamed {
                None => {
                    sql::execute(
                        connection,
                        "UPDATE contacts
                            SET times_seen = times_seen + 1, written = written + ?2,
                                listed = max(listed, ?2 > 0),
                                last_seen_at = max(coalesce(last_seen_at, ?3), ?3)
                          WHERE id = ?1",
                        bind![person, written, at],
                    )
                    .await?;
                }
                Some(name) => {
                    // The person's displayed name only follows the mail while
                    // the user has not set one of their own.
                    let displayed = user_name
                        .as_deref()
                        .map(str::trim)
                        .filter(|n| !n.is_empty())
                        .unwrap_or(name);
                    sql::execute(
                        connection,
                        "UPDATE contacts
                            SET times_seen = times_seen + 1, written = written + ?2,
                                listed = max(listed, ?2 > 0),
                                last_seen_at = max(coalesce(last_seen_at, ?3), ?3),
                                seen_name = ?4, sort_key = ?5, name_key = ?6
                          WHERE id = ?1",
                        bind![
                            person,
                            written,
                            at,
                            name,
                            sort_key(displayed),
                            name_key(displayed)
                        ],
                    )
                    .await?;
                    insert_terms(connection, person, &words(name).collect()).await?;
                }
            }
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatchUp {
    pub made: usize,
    pub last: Option<AddressId>,
    pub done: bool,
}

pub(super) async fn adopt(connection: &Connection, address: i64) -> Result<Option<i64>> {
    type Found = (Option<i64>, String, i64);
    let found: Option<Found> = sql::first(
        connection,
        "SELECT contact_id, address, (SELECT count(*) FROM accounts WHERE lower(address) = a.address_normalized)
                 + (SELECT count(*) FROM identities WHERE lower(address) = a.address_normalized)
           FROM addresses a WHERE id = ?1",
        [address],
        |row| Ok((row.col(0)?, row.col(1)?, row.col(2)?)),
    )
    .await?;
    let Some((owner, _text, own)) = found else {
        return Err(Error::NotFound {
            entity: "address",
            id: address,
        });
    };
    if let Some(owner) = owner {
        return Ok(Some(owner));
    }
    if own > 0 {
        return Ok(None);
    }

    let now = to_millis(jiff::Timestamp::now());
    sql::execute(
        connection,
        "INSERT INTO contacts (source, state, preferred_address, sort_key, name_key,
                               created_at, updated_at)
         VALUES ('mail', 'live', ?1, '', '', ?2, ?2)",
        bind![address, now],
    )
    .await?;
    let person = connection.last_insert_rowid();
    sql::execute(
        connection,
        "UPDATE addresses SET contact_id = ?2 WHERE id = ?1",
        bind![address, person],
    )
    .await?;
    fold_sightings(connection, address, None, false).await?;
    refresh(connection, person).await?;
    Ok(Some(person))
}

/// Folds only mail stored before [`history_through`] (later mail is already recorded on ingest).
/// `own` identifies the user (`None` reads accounts/identities); `add` accumulates instead of
/// replacing sightings.
pub(super) async fn fold_sightings(
    connection: &Connection,
    address: i64,
    own: Option<&[String]>,
    add: bool,
) -> Result<()> {
    let through = history_through(connection).await?;
    if through == 0 {
        return Ok(());
    }
    let mine = match own {
        Some(list) => {
            let placeholders: Vec<String> =
                (0..list.len()).map(|n| format!("?{}", n + 2)).collect();
            format!(
                "fa.address_normalized IN ({})",
                if placeholders.is_empty() {
                    "''".to_owned()
                } else {
                    placeholders.join(", ")
                }
            )
        }
        None => "(fa.address_normalized IN (SELECT lower(address) FROM accounts)
                  OR fa.address_normalized IN (SELECT lower(address) FROM identities))"
            .to_owned(),
    };
    let through_at = own.map_or(0, <[String]>::len) + 2;
    let mut parameters: Vec<turso::Value> = vec![turso::Value::Integer(address)];
    parameters.extend(
        own.unwrap_or_default()
            .iter()
            .map(|one| turso::Value::Text(one.clone())),
    );
    parameters.push(turso::Value::Integer(through));
    type Sighting = (i64, i64, i64, i64, Option<String>, i64);
    let sightings: Vec<Sighting> = sql::all_unbounded(
        connection,
        &format!(
            "SELECT m.account_id,
                    count(DISTINCT m.id),
                    max(coalesce(m.date, m.received_at)),
                    count(DISTINCT CASE WHEN r.kind IN ('to', 'cc', 'bcc') AND EXISTS (
                            SELECT 1 FROM recipients f JOIN addresses fa ON fa.id = f.address_id
                             WHERE f.message_id = m.id AND f.kind = 'from' AND {mine})
                        THEN m.id END),
                    (SELECT r2.name FROM recipients r2 JOIN messages m2 ON m2.id = r2.message_id
                      WHERE r2.address_id = ?1 AND m2.account_id = m.account_id
                        AND m2.id <= ?{through_at}
                        AND r2.name IS NOT NULL AND trim(r2.name) <> ''
                      ORDER BY coalesce(m2.date, m2.received_at) DESC LIMIT 1),
                    count(DISTINCT CASE WHEN r.kind = 'from' AND m.seen <> 0 THEN m.id END)
               FROM recipients r JOIN messages m ON m.id = r.message_id
              WHERE r.address_id = ?1 AND m.id <= ?{through_at}
              GROUP BY m.account_id"
        ),
        parameters.clone(),
        |row| {
            Ok((
                row.col(0)?,
                row.col(1)?,
                row.col(2)?,
                row.col(3)?,
                row.col(4)?,
                row.col(5)?,
            ))
        },
    )
    .await?;
    for (account, seen, last, written, name, opened) in sightings {
        sql::execute(
            connection,
            "INSERT INTO contact_sightings
                 (address_id, account_id, times_seen, last_seen_at, last_name, times_written,
                  seen_count)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?8)
             ON CONFLICT (address_id, account_id) DO UPDATE SET
                 seen_count = CASE WHEN ?7 = 1 THEN seen_count + excluded.seen_count
                                   ELSE excluded.seen_count END,
                 times_seen = CASE WHEN ?7 = 1 THEN times_seen + excluded.times_seen
                                   ELSE excluded.times_seen END,
                 last_seen_at = max(coalesce(last_seen_at, excluded.last_seen_at),
                                    excluded.last_seen_at),
                 last_name = coalesce(CASE WHEN ?7 = 1 THEN last_name ELSE excluded.last_name END,
                                      excluded.last_name),
                 times_written = CASE WHEN ?7 = 1 THEN times_written + excluded.times_written
                                      ELSE excluded.times_written END",
            bind![
                address,
                account,
                seen,
                last,
                name,
                written,
                i64::from(add),
                opened
            ],
        )
        .await?;
    }
    fold_months_and_ring(connection, address, &mine, &parameters, through_at, add).await
}

pub(super) async fn fold_months_and_ring(
    connection: &Connection,
    address: i64,
    mine: &str,
    parameters: &[turso::Value],
    through_at: usize,
    add: bool,
) -> Result<()> {
    let when = "coalesce(m.date, m.received_at)";
    sql::execute(
        connection,
        &format!(
            "INSERT INTO address_months (address_id, month, n)
             SELECT ?1,
                    CAST(strftime('%Y', {when} / 1000, 'unixepoch') AS INTEGER) * 12
                      + CAST(strftime('%m', {when} / 1000, 'unixepoch') AS INTEGER) - 1 AS month,
                    count(DISTINCT m.id)
               FROM recipients r JOIN messages m ON m.id = r.message_id
              WHERE r.address_id = ?1 AND m.id <= ?{through_at}
              GROUP BY month
             ON CONFLICT (address_id, month) DO UPDATE SET n = {n}",
            n = if add { "n + excluded.n" } else { "excluded.n" }
        ),
        parameters.to_vec(),
    )
    .await?;
    sql::execute(
        connection,
        &format!(
            "INSERT OR IGNORE INTO address_recent (address_id, message_id, at, direction)
             SELECT ?1, m.id, {when},
                    CASE WHEN max(r.kind IN ('to', 'cc', 'bcc') AND EXISTS (
                            SELECT 1 FROM recipients f JOIN addresses fa ON fa.id = f.address_id
                             WHERE f.message_id = m.id AND f.kind = 'from' AND {mine}))
                         THEN 'out' ELSE 'in' END
               FROM recipients r JOIN messages m ON m.id = r.message_id
              WHERE r.address_id = ?1 AND m.id <= ?{through_at}
              GROUP BY m.id
              ORDER BY {when} DESC, m.id DESC LIMIT {limit}",
            limit = postio_model::RECENT
        ),
        parameters.to_vec(),
    )
    .await?;
    trim_ring(connection, address).await
}

pub(super) async fn read_settings(
    connection: &Connection,
    person: i64,
) -> Result<postio_model::ContactSettings> {
    crate::repository::ContactSettingsRepository::new(connection)
        .get(ContactId::new(person))
        .await
}

pub(super) async fn write_settings(
    connection: &Connection,
    person: i64,
    settings: &postio_model::ContactSettings,
) -> Result<()> {
    crate::repository::ContactSettingsRepository::new(connection)
        .put(ContactId::new(person), settings)
        .await
}

pub(super) async fn note_month_and_ring(
    connection: &Connection,
    address: i64,
    now: &Recording<'_>,
    seen: &Seen<'_>,
) -> Result<()> {
    let month = postio_model::month_key(from_millis(now.at));
    sql::execute(
        connection,
        "INSERT INTO address_months (address_id, month, n) VALUES (?1, ?2, 1)
         ON CONFLICT (address_id, month) DO UPDATE SET n = n + 1",
        bind![address, month],
    )
    .await?;
    if now.message == 0 {
        return Ok(());
    }
    sql::execute(
        connection,
        "INSERT OR IGNORE INTO address_recent (address_id, message_id, at, direction)
         VALUES (?1, ?2, ?3, ?4)",
        bind![
            address,
            now.message,
            now.at,
            if seen.written { "out" } else { "in" }
        ],
    )
    .await?;
    trim_ring(connection, address).await
}

pub(super) async fn trim_ring(connection: &Connection, address: i64) -> Result<()> {
    sql::execute(
        connection,
        "DELETE FROM address_recent
          WHERE address_id = ?1 AND message_id IN (
              SELECT message_id FROM address_recent WHERE address_id = ?1
               ORDER BY at DESC, message_id DESC LIMIT -1 OFFSET ?2)",
        bind![address, postio_model::RECENT as i64],
    )
    .await?;
    Ok(())
}

/// 0 for a store that began with contacts. Mail up to it was stored before anything recorded who it
/// was from.
pub(super) async fn history_through(connection: &Connection) -> Result<i64> {
    let kept: Option<String> = sql::first(
        connection,
        "SELECT value FROM settings WHERE key = 'contacts.history_through' AND account_id IS NULL",
        (),
        |row| row.col(0),
    )
    .await?;
    Ok(kept.and_then(|text| text.trim().parse().ok()).unwrap_or(0))
}

/// Creates the address row when the store has never seen it.
pub(in crate::repository) async fn address_and_owner(
    connection: &Connection,
    address: &EmailAddress,
) -> Result<(i64, Option<(i64, String)>)> {
    let found: Option<(i64, Option<i64>, Option<String>)> = sql::first(
        connection,
        "SELECT a.id, a.contact_id, c.state
           FROM addresses a LEFT JOIN contacts c ON c.id = a.contact_id
          WHERE a.address_normalized = ?1",
        bind![address.normalized()],
        |row| Ok((row.col(0)?, row.col(1)?, row.col(2)?)),
    )
    .await?;
    match found {
        Some((id, Some(owner), Some(state))) => Ok((id, Some((owner, state)))),
        Some((id, _, _)) => Ok((id, None)),
        None => Ok((
            crate::repository::messages::address_id(connection, address).await?,
            None,
        )),
    }
}

/// Used after structural edits (create, join, detach, move), which are rare, so clarity wins over
/// statement count.
pub(in crate::repository) async fn refresh(connection: &Connection, person: i64) -> Result<()> {
    sql::execute(
        connection,
        "UPDATE contacts SET
             times_seen = (SELECT coalesce(sum(s.times_seen), 0) FROM contact_sightings s
                             JOIN addresses a ON a.id = s.address_id WHERE a.contact_id = ?1),
             last_seen_at = (SELECT max(s.last_seen_at) FROM contact_sightings s
                               JOIN addresses a ON a.id = s.address_id WHERE a.contact_id = ?1),
             written = (SELECT coalesce(sum(s.times_written), 0) FROM contact_sightings s
                          JOIN addresses a ON a.id = s.address_id WHERE a.contact_id = ?1),
             seen_name = (SELECT s.last_name FROM contact_sightings s
                            JOIN addresses a ON a.id = s.address_id
                           WHERE a.contact_id = ?1 AND s.last_name IS NOT NULL
                           ORDER BY s.last_seen_at DESC LIMIT 1),
             preferred_address = CASE
                 WHEN preferred_address IN (SELECT id FROM addresses WHERE contact_id = ?1)
                 THEN preferred_address
                 ELSE (SELECT min(id) FROM addresses WHERE contact_id = ?1) END
         WHERE id = ?1",
        [person],
    )
    .await?;

    type Facts = (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    );
    let facts: Option<Facts> = sql::first(
        connection,
        "SELECT c.name, c.organization, c.seen_name, a.address
           FROM contacts c LEFT JOIN addresses a ON a.id = c.preferred_address
          WHERE c.id = ?1",
        [person],
        |row| Ok((row.col(0)?, row.col(1)?, row.col(2)?, row.col(3)?)),
    )
    .await?;
    let Some((name, organization, seen_name, preferred)) = facts else {
        return Err(Error::NotFound {
            entity: "contact",
            id: person,
        });
    };
    let displayed = [name.as_deref(), seen_name.as_deref(), preferred.as_deref()]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|n| !n.is_empty())
        .unwrap_or("")
        .to_owned();
    sql::execute(
        connection,
        // `listed` here and not in the statement above: an UPDATE's
        // expressions all read the row as it was, so this is the first point
        // at which `written` holds its new value.
        "UPDATE contacts
            SET sort_key = ?2, name_key = ?3,
                listed = CASE WHEN source <> 'mail' OR written > 0 THEN 1 ELSE 0 END
          WHERE id = ?1",
        bind![person, sort_key(&displayed), name_key(&displayed)],
    )
    .await?;

    let owned: Vec<String> = sql::all(
        connection,
        "SELECT address FROM addresses WHERE contact_id = ?1 LIMIT 1000",
        [person],
        |row| row.col(0),
    )
    .await?;
    let mut terms: BTreeSet<String> = BTreeSet::new();
    for text in [&name, &organization, &seen_name].into_iter().flatten() {
        terms.extend(words(text));
    }
    for address in &owned {
        terms.extend(address_terms(&EmailAddress::new(
            None::<String>,
            address.clone(),
        )));
    }
    sql::execute(
        connection,
        "DELETE FROM contact_terms WHERE contact_id = ?1",
        [person],
    )
    .await?;
    insert_terms(connection, person, &terms).await?;
    Ok(())
}

/// Folded into `receiver` (`merged`) rather than removed, and the prior state handed back: undo
/// must be able to return the address to them (research R8).
pub(in crate::repository) async fn settle_after_losing_addresses(
    connection: &Connection,
    person: i64,
    receiver: Option<i64>,
) -> Result<Option<ContactState>> {
    let remaining = sql::scalar(
        connection,
        "SELECT count(*) FROM addresses WHERE contact_id = ?1",
        [person],
    )
    .await?;
    if remaining > 0 {
        refresh(connection, person).await?;
        return Ok(None);
    }
    let state: Option<String> = sql::first(
        connection,
        "SELECT state FROM contacts WHERE id = ?1",
        [person],
        |row| row.col(0),
    )
    .await?;
    sql::execute(
        connection,
        "UPDATE contacts SET state = 'merged', merged_into = ?2 WHERE id = ?1",
        bind![person, receiver],
    )
    .await?;
    sql::execute(
        connection,
        "DELETE FROM contact_terms WHERE contact_id = ?1",
        [person],
    )
    .await?;
    Ok(state.as_deref().and_then(ContactState::from_name))
}

pub(super) async fn insert_terms(
    connection: &Connection,
    person: i64,
    terms: &BTreeSet<String>,
) -> Result<()> {
    if terms.is_empty() {
        return Ok(());
    }
    let values = (0..terms.len())
        .map(|i| format!("(?{}, ?1)", i + 2))
        .collect::<Vec<_>>()
        .join(", ");
    let mut arguments = vec![turso::Value::Integer(person)];
    arguments.extend(terms.iter().map(|t| turso::Value::Text(t.clone())));
    sql::execute(
        connection,
        &format!("INSERT OR IGNORE INTO contact_terms (term, contact_id) VALUES {values}"),
        arguments,
    )
    .await?;
    Ok(())
}

pub(crate) fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
}

/// So `lovelace` finds `ada.lovelace@example.com` and `example` finds its whole domain.
pub(crate) fn address_terms(address: &EmailAddress) -> BTreeSet<String> {
    let normalized = address.normalized();
    let mut terms = BTreeSet::new();
    if let Some((local, domain)) = normalized.rsplit_once('@') {
        terms.insert(local.to_owned());
        terms.insert(domain.to_owned());
        terms.extend(words(local));
        terms.extend(words(domain));
    }
    terms.insert(normalized);
    terms.retain(|t| !t.is_empty());
    terms
}

pub(crate) fn term_upper_bound(prefix: &str) -> String {
    let mut bound = prefix.to_owned();
    bound.push(char::MAX);
    bound
}

pub(crate) fn sort_key(displayed: &str) -> String {
    displayed.trim().to_lowercase()
}

pub(crate) fn name_key(displayed: &str) -> String {
    displayed
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

pub(super) fn put_preferred_first(person: &mut Contact) {
    if let Some(at) = person
        .addresses
        .iter()
        .position(|a| a.id == person.preferred)
    {
        let preferred = person.addresses.remove(at);
        person.addresses.insert(0, preferred);
    }
}
