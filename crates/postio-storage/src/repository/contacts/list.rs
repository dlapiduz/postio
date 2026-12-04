use postio_model::{
    ContactDetail, ContactId, ContactKind, ContactListRow, ContactSource, ContactState,
    ContactView, EmailAddress,
};
use turso::Row;

use super::super::from_millis;
use super::*;
use crate::error::{Error, Result};
use crate::sql::{self, bind};
use crate::store::Connection;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactCursor {
    pub(super) sort_key: String,
    pub(super) id: ContactId,
}

impl ContactCursor {
    pub fn from_parts(sort_key: String, id: ContactId) -> Self {
        Self { sort_key, id }
    }

    pub fn after(row: &ContactListRow) -> Self {
        Self {
            sort_key: row.sort_key.clone(),
            id: row.id,
        }
    }
}

impl ContactRepository<'_> {
    /// Keyset, never `OFFSET`: the cursor carries a bare `sort_key >= ?` ahead of the tie-break
    /// because this engine seeks on that and only filters on the row value (docs/notes,
    /// 2026-09-12).
    pub async fn page(
        &self,
        view: ContactView,
        after: Option<&ContactCursor>,
        limit: u32,
    ) -> Result<Vec<ContactListRow>> {
        self.page_from(view, after, 0, limit).await
    }

    /// For a jump: the caller seeks to the nearest page boundary it has read and skips only what is
    /// left.
    pub async fn page_from(
        &self,
        view: ContactView,
        after: Option<&ContactCursor>,
        skip: u32,
        limit: u32,
    ) -> Result<Vec<ContactListRow>> {
        match after {
            None => {
                sql::all(
                    self.connection,
                    &first_page_sql(view),
                    bind![i64::from(limit), i64::from(skip)],
                    read_list_row,
                )
                .await
            }
            Some(cursor) => {
                sql::all(
                    self.connection,
                    &next_page_sql(view),
                    bind![
                        cursor.sort_key,
                        cursor.id.get(),
                        i64::from(limit),
                        i64::from(skip)
                    ],
                    read_list_row,
                )
                .await
            }
        }
    }

    /// A message to two of their addresses counts once, hence `DISTINCT` over recipients rather
    /// than a sum of per-address counts.
    pub async fn detail(&self, id: ContactId) -> Result<Option<ContactDetail>> {
        let Some(person) = self.get(id).await? else {
            return Ok(None);
        };
        let groups: Vec<String> = sql::all(
            self.connection,
            "SELECT g.name FROM contact_group_members m
               JOIN contact_groups g ON g.id = m.group_id
              WHERE m.contact_id = ?1
              ORDER BY g.name COLLATE NOCASE LIMIT 1000",
            [id.get()],
            |row| row.col(0),
        )
        .await?;
        let messages = sql::scalar(
            self.connection,
            "SELECT count(DISTINCT r.message_id) FROM recipients r
               JOIN addresses a ON a.id = r.address_id
              WHERE a.contact_id = ?1 AND r.message_id IS NOT NULL",
            [id.get()],
        )
        .await?;
        Ok(Some(ContactDetail {
            person,
            groups,
            messages: u64::try_from(messages).unwrap_or(0),
        }))
    }

    pub async fn count(&self, view: ContactView) -> Result<u64> {
        let count = sql::scalar(
            self.connection,
            &format!(
                "SELECT count(*) FROM contacts c WHERE {}",
                view_predicate(view)
            ),
            (),
        )
        .await?;
        Ok(u64::try_from(count).unwrap_or(0))
    }

    /// Each word is a prefix range over `contact_terms`, never a `LIKE` over everyone. `cap` bounds
    /// the rows a keystroke materialises.
    pub async fn filtered(
        &self,
        view: ContactView,
        text: &str,
        cap: u32,
    ) -> Result<Vec<ContactListRow>> {
        self.filtered_in(view, &ContactKind::ALL, text, cap).await
    }

    pub(super) async fn filtered_in(
        &self,
        view: ContactView,
        kinds: &[ContactKind],
        text: &str,
        cap: u32,
    ) -> Result<Vec<ContactListRow>> {
        let words: Vec<String> = words(text).collect();
        if words.is_empty() {
            return if kinds.len() == ContactKind::ALL.len() {
                self.page(view, None, cap).await
            } else {
                self.page_kinds(kinds, None, 0, cap).await
            };
        }
        let kind_clause = if kinds.len() == ContactKind::ALL.len() {
            String::new()
        } else {
            format!(
                " AND c.kind IN ({})",
                kinds
                    .iter()
                    .map(|kind| format!("'{}'", kind.as_str()))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        let mut arguments: Vec<turso::Value> = Vec::new();
        let mut clauses = Vec::new();
        for word in &words {
            let low = arguments.len() + 1;
            clauses.push(format!(
                "c.id IN (SELECT contact_id FROM contact_terms \
                  WHERE term >= ?{low} AND term < ?{})",
                low + 1
            ));
            arguments.push(turso::Value::Text(word.clone()));
            arguments.push(turso::Value::Text(term_upper_bound(word)));
        }
        let limit = arguments.len() + 1;
        arguments.push(turso::Value::Integer(i64::from(cap)));
        sql::all(
            self.connection,
            &format!(
                "SELECT {LIST_COLUMNS} FROM contacts c
                   {LIST_JOINS}
                  WHERE {} AND {}{kind_clause}
                  ORDER BY c.sort_key, c.id LIMIT ?{limit}",
                view_predicate(view),
                clauses.join(" AND ")
            ),
            arguments,
            read_list_row,
        )
        .await
    }
}

/// Needs `c` (contacts) and a `LEFT JOIN`ed `pa` (the preferred address).
pub(super) const LIST_COLUMNS: &str = "c.id,
       coalesce(nullif(trim(c.name), ''), nullif(trim(c.seen_name), ''), pa.address, ''),
       pa.address,
       (SELECT count(*) FROM addresses x WHERE x.contact_id = c.id),
       c.last_seen_at, c.source, c.state, c.sort_key,
       c.kind, c.times_seen, c.saved_at IS NOT NULL,
       cs.arrival, coalesce(cs.notify, 0), cs.html_treatment, cs.digest_cadence";

pub(super) const LIST_JOINS: &str = "LEFT JOIN addresses pa ON pa.id = c.preferred_address
           LEFT JOIN contact_settings cs ON cs.contact_id = c.id";

/// Each is a prefix of a list index so a page is a seek: `idx_contacts_list_default` for the
/// default view, `idx_contacts_list` for the others.
pub(super) fn view_predicate(view: ContactView) -> &'static str {
    match view {
        ContactView::Written => "c.state = 'live' AND c.listed = 1",
        ContactView::Everyone => "c.state = 'live'",
        ContactView::Deleted => "c.state = 'deleted'",
    }
}

fn first_page_sql(view: ContactView) -> String {
    format!(
        "SELECT {LIST_COLUMNS} FROM contacts c
           {LIST_JOINS}
          WHERE {}
          ORDER BY c.sort_key, c.id LIMIT ?1 OFFSET ?2",
        view_predicate(view)
    )
}

fn next_page_sql(view: ContactView) -> String {
    format!(
        "SELECT {LIST_COLUMNS} FROM contacts c
           {LIST_JOINS}
          WHERE {} AND c.sort_key >= ?1 AND (c.sort_key > ?1 OR c.id > ?2)
          ORDER BY c.sort_key, c.id LIMIT ?3 OFFSET ?4",
        view_predicate(view)
    )
}

/// Every step is an index seek; the one walk is over the reply candidates, read whole.
/// `CROSS JOIN` pins that order: the planner otherwise walked `addresses` (every address ever seen)
/// and probed the candidates.
pub(super) const SUGGESTION_PAIRS: &str = "
    SELECT a.id, b.id, NULL FROM contacts a
      JOIN contacts b ON b.state = 'live' AND b.name_key = a.name_key AND b.id > a.id
     WHERE a.state = 'live' AND a.name_key <> ''
       AND NOT EXISTS (
           SELECT 1 FROM addresses nx
             JOIN addresses ny ON ny.contact_id = b.id
             JOIN contact_join_dismissals d
               ON d.address_low = min(nx.id, ny.id) AND d.address_high = max(nx.id, ny.id)
            WHERE nx.contact_id = a.id)
    UNION ALL
    SELECT min(x.contact_id, y.contact_id), max(x.contact_id, y.contact_id), cand.replies
      FROM contact_join_candidates cand
      CROSS JOIN addresses x ON x.id = cand.address_low
      CROSS JOIN addresses y ON y.id = cand.address_high
      CROSS JOIN contacts px ON px.id = x.contact_id AND px.state = 'live'
      CROSS JOIN contacts py ON py.id = y.contact_id AND py.state = 'live'
     WHERE x.contact_id <> y.contact_id
       AND NOT EXISTS (
           SELECT 1 FROM addresses u
             JOIN addresses v ON v.contact_id = y.contact_id
             JOIN contact_join_dismissals d
               ON d.address_low = min(u.id, v.id) AND d.address_high = max(u.id, v.id)
            WHERE u.contact_id = x.contact_id)
    LIMIT ?1";

#[cfg(feature = "test-support")]
pub(crate) fn suggestion_statements() -> Vec<String> {
    vec![SUGGESTION_PAIRS.replace("?1", "50")]
}

#[cfg(feature = "test-support")]
pub(crate) fn list_statements() -> Vec<(&'static str, String)> {
    vec![
        ("written first", first_page_sql(ContactView::Written)),
        ("written after", next_page_sql(ContactView::Written)),
        ("everyone first", first_page_sql(ContactView::Everyone)),
        ("everyone after", next_page_sql(ContactView::Everyone)),
        ("deleted first", first_page_sql(ContactView::Deleted)),
        ("deleted after", next_page_sql(ContactView::Deleted)),
        ("kind first", kind_first_sql()),
        ("kind after", kind_next_sql()),
    ]
}

pub(super) fn read_list_row(row: &Row) -> Result<ContactListRow> {
    let source: String = row.col(5)?;
    let state: String = row.col(6)?;
    Ok(ContactListRow {
        id: ContactId::new(row.col(0)?),
        name: row.col(1)?,
        preferred: row.col(2)?,
        address_count: row.col(3)?,
        last_seen_at: row.col::<Option<i64>>(4)?.map(from_millis),
        source: ContactSource::from_name(&source).ok_or_else(|| Error::UnknownEnum {
            column: "contacts.source",
            value: source.clone(),
        })?,
        state: ContactState::from_name(&state).ok_or_else(|| Error::UnknownEnum {
            column: "contacts.state",
            value: state.clone(),
        })?,
        sort_key: row.col(7)?,
        kind: {
            let kind: String = row.col(8)?;
            ContactKind::from_name(&kind).ok_or_else(|| Error::UnknownEnum {
                column: "contacts.kind",
                value: kind.clone(),
            })?
        },
        messages: u32::try_from(row.col::<i64>(9)?.max(0)).unwrap_or(u32::MAX),
        saved: row.col::<i64>(10)? != 0,
        arrival: row
            .col::<Option<String>>(11)?
            .and_then(|name| postio_model::ContactArrival::from_name(&name)),
        notify: row.col::<i64>(12)? != 0,
        html_original: row.col::<Option<String>>(13)?.as_deref() == Some("paper"),
        digest_cadence: row.col(14)?,
    })
}

/// The user is never their own contact: the record path skips own addresses, and this covers an
/// address that was somebody's before it was the user's. Doing it at write time lets list reads
/// skip a per-row exclusion.
pub(crate) async fn release_own_address(
    connection: &Connection,
    address: &EmailAddress,
) -> Result<()> {
    let owner: Option<Option<i64>> = sql::first(
        connection,
        "SELECT contact_id FROM addresses WHERE address_normalized = ?1",
        bind![address.normalized()],
        |row| row.col(0),
    )
    .await?;
    if let Some(Some(owner)) = owner {
        sql::execute(
            connection,
            "UPDATE addresses SET contact_id = NULL WHERE address_normalized = ?1",
            bind![address.normalized()],
        )
        .await?;
        settle_after_losing_addresses(connection, owner, None).await?;
    }
    Ok(())
}
