use postio_model::{Contact, ContactId, SuggestionReason};

use super::super::to_millis;
use super::*;
use crate::error::Result;
use crate::sql::{self, bind};

impl ContactRepository<'_> {
    /// People only: a list, company or automated sender is not saved by being written to.
    pub async fn save_written_to(&self) -> Result<usize> {
        let changed = sql::execute(
            self.connection,
            "UPDATE contacts SET saved_at = ?1
              WHERE saved_at IS NULL AND state = 'live' AND kind = 'person'
                AND written > 0 AND ignored_at IS NULL",
            bind![to_millis(jiff::Timestamp::now())],
        )
        .await?;
        Ok(usize::try_from(changed).unwrap_or(usize::MAX))
    }

    pub async fn saved_for_sync(&self) -> Result<Vec<(Contact, Vec<String>)>> {
        let people: Vec<Contact> = sql::all_unbounded(
            self.connection,
            &format!(
                "SELECT {PERSON_COLUMNS} FROM contacts
                  WHERE state = 'live' AND saved_at IS NOT NULL ORDER BY id LIMIT 20000"
            ),
            (),
            read_person,
        )
        .await?;
        let people = self.with_addresses(people).await?;
        let phones: Vec<(i64, String)> = sql::all_unbounded(
            self.connection,
            "SELECT contact_id, value FROM contact_details WHERE kind = 'phone' AND state = 'added'",
            (),
            |row| Ok((row.col(0)?, row.col(1)?)),
        )
        .await?;
        Ok(people
            .into_iter()
            .map(|person| {
                let kept: Vec<String> = phones
                    .iter()
                    .filter(|(id, _)| *id == person.id.get())
                    .map(|(_, value)| value.clone())
                    .collect();
                (person, kept)
            })
            .collect())
    }

    pub async fn note_evidence(
        &self,
        person: ContactId,
        kind: postio_model::EvidenceKind,
        value: &str,
    ) -> Result<()> {
        sql::execute(
            self.connection,
            "INSERT OR IGNORE INTO contact_evidence (contact_id, kind, value) VALUES (?1, ?2, ?3)",
            bind![person.get(), kind.as_str(), value],
        )
        .await?;
        Ok(())
    }

    /// Kept against the sender's person once however often the mail says it; a fact about them,
    /// never the message.
    pub async fn record_evidence(
        &self,
        message: postio_model::MessageId,
        items: &[(postio_model::EvidenceKind, String)],
    ) -> Result<()> {
        if items.is_empty() {
            return Ok(());
        }
        let sender: Option<i64> = sql::first(
            self.connection,
            "SELECT a.contact_id FROM recipients r JOIN addresses a ON a.id = r.address_id
              WHERE r.message_id = ?1 AND r.kind = 'from' AND a.contact_id IS NOT NULL
              LIMIT 1",
            [message.get()],
            |row| row.col(0),
        )
        .await?;
        let Some(sender) = sender else {
            return Ok(());
        };
        for (kind, value) in items {
            sql::execute(
                self.connection,
                "INSERT OR IGNORE INTO contact_evidence (contact_id, kind, value) VALUES (?1, ?2, ?3)",
                bind![sender, kind.as_str(), value.clone()],
            )
            .await?;
        }
        Ok(())
    }

    /// Same signature or phone noted on both, a `Resent-From` naming the other's address, or one
    /// stopping as the other begins in at least two shared threads. Lower id first; pairs the user
    /// said are two people are left out.
    pub async fn discovered_pairs(&self, limit: u32) -> Result<Vec<(ContactId, ContactId)>> {
        use std::collections::BTreeSet;
        let cap = i64::from(limit) * 4;
        let mut found: BTreeSet<(i64, i64)> = BTreeSet::new();
        let shared: Vec<(i64, i64)> = sql::all_unbounded(
            self.connection,
            "SELECT e1.contact_id, e2.contact_id FROM contact_evidence e1
               JOIN contact_evidence e2
                 ON e2.kind = e1.kind AND e2.value = e1.value AND e2.contact_id > e1.contact_id
               JOIN contacts c1 ON c1.id = e1.contact_id AND c1.state = 'live'
               JOIN contacts c2 ON c2.id = e2.contact_id AND c2.state = 'live'
              WHERE e1.kind IN ('signature', 'phone', 'card') LIMIT ?1",
            [cap],
            |row| Ok((row.col(0)?, row.col(1)?)),
        )
        .await?;
        found.extend(shared);
        let resent: Vec<(i64, i64)> = sql::all_unbounded(
            self.connection,
            "SELECT e.contact_id, a.contact_id FROM contact_evidence e
               JOIN addresses a ON a.address_normalized = lower(e.value)
               JOIN contacts c1 ON c1.id = e.contact_id AND c1.state = 'live'
               JOIN contacts c2 ON c2.id = a.contact_id AND c2.state = 'live'
              WHERE e.kind = 'resent' AND a.contact_id <> e.contact_id LIMIT ?1",
            [cap],
            |row| Ok((row.col(0)?, row.col(1)?)),
        )
        .await?;
        found.extend(resent.into_iter().map(|(a, b)| (a.min(b), a.max(b))));
        let took: Vec<(i64, i64)> = sql::all_unbounded(
            self.connection,
            "WITH f AS (
               SELECT m.thread_id AS t, a.contact_id AS c,
                      min(m.received_at) AS lo, max(m.received_at) AS hi
                 FROM recipients r
                 JOIN messages m ON m.id = r.message_id
                 JOIN addresses a ON a.id = r.address_id
                 JOIN contacts k ON k.id = a.contact_id AND k.state = 'live'
                WHERE r.kind = 'from' AND m.thread_id IS NOT NULL
                GROUP BY m.thread_id, a.contact_id)
             SELECT x.c, y.c FROM f x JOIN f y ON y.t = x.t AND y.c <> x.c AND x.hi < y.lo
              GROUP BY x.c, y.c HAVING count(*) >= 2 LIMIT ?1",
            [cap],
            |row| Ok((row.col(0)?, row.col(1)?)),
        )
        .await?;
        found.extend(took.into_iter().map(|(a, b)| (a.min(b), a.max(b))));
        let mut out = Vec::new();
        for (a, b) in found {
            let dismissed = sql::exists(
                self.connection,
                "SELECT 1 FROM addresses nx
                   JOIN addresses ny ON ny.contact_id = ?2
                   JOIN contact_join_dismissals d
                     ON d.address_low = min(nx.id, ny.id) AND d.address_high = max(nx.id, ny.id)
                  WHERE nx.contact_id = ?1",
                bind![a, b],
            )
            .await?;
            if !dismissed {
                out.push((ContactId::new(a), ContactId::new(b)));
            }
            if out.len() >= limit as usize {
                break;
            }
        }
        Ok(out)
    }

    pub async fn pair_evidence(
        &self,
        a: &postio_model::Contact,
        b: &postio_model::Contact,
    ) -> Result<postio_model::PairEvidence> {
        let shared = |kind: &'static str| {
            let (a, b) = (a.id.get(), b.id.get());
            async move {
                sql::first(
                    self.connection,
                    "SELECT e1.value FROM contact_evidence e1
                       JOIN contact_evidence e2 ON e2.kind = e1.kind AND e2.value = e1.value
                      WHERE e1.kind = ?3 AND e1.contact_id = ?1 AND e2.contact_id = ?2 LIMIT 1",
                    bind![a, b, kind],
                    |row| row.col::<String>(0),
                )
                .await
            }
        };
        let signature = shared("signature").await?;
        let card = shared("card").await?;
        let phone = shared("phone").await?;
        let mut resent = None;
        for (sender, other) in [(a, b), (b, a)] {
            let noted: Vec<String> = sql::all_unbounded(
                self.connection,
                "SELECT value FROM contact_evidence WHERE contact_id = ?1 AND kind = 'resent'",
                [sender.id.get()],
                |row| row.col(0),
            )
            .await?;
            if let Some(from) = noted.into_iter().find(|value| {
                other
                    .addresses
                    .iter()
                    .any(|owned| owned.address.address.eq_ignore_ascii_case(value))
            }) {
                let to = sender
                    .addresses
                    .first()
                    .map(|owned| owned.address.address.clone())
                    .unwrap_or_default();
                resent = Some((from, to));
                break;
            }
        }
        Ok(postio_model::PairEvidence {
            signature,
            phone,
            resent,
            card,
        })
    }

    /// Marked at the time of the report unless a later failure already is. Returns whether the
    /// store knows the address.
    pub async fn mark_bounced(&self, address: &str, at: jiff::Timestamp) -> Result<bool> {
        let at = to_millis(at);
        let found = sql::first(
            self.connection,
            "SELECT id FROM addresses WHERE address_normalized = ?1",
            [address.to_lowercase()],
            |row| row.col::<i64>(0),
        )
        .await?;
        let Some(id) = found else {
            return Ok(false);
        };
        sql::execute(
            self.connection,
            "UPDATE addresses SET bounced_at = ?2 WHERE id = ?1 AND (bounced_at IS NULL OR bounced_at < ?2)",
            bind![id, at],
        )
        .await?;
        Ok(true)
    }

    /// `None` when it did not happen in at least one thread.
    pub async fn took_over(
        &self,
        a: &postio_model::Contact,
        b: &postio_model::Contact,
    ) -> Result<Option<(String, String, u32)>> {
        for (old, new) in [(a, b), (b, a)] {
            let (olds, news) = (
                old.addresses.iter().map(|x| x.id.get()).collect::<Vec<_>>(),
                new.addresses.iter().map(|x| x.id.get()).collect::<Vec<_>>(),
            );
            if olds.is_empty() || news.is_empty() {
                continue;
            }
            let marks = |from: usize, n: usize| {
                (from..from + n)
                    .map(|i| format!("?{}", i + 1))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let params: Vec<turso::Value> = olds
                .iter()
                .chain(news.iter())
                .map(|id| turso::Value::Integer(*id))
                .collect();
            let threads = sql::scalar(
                self.connection,
                &format!(
                    "SELECT count(*) FROM (
                       SELECT m.thread_id AS t, max(m.received_at) AS last
                         FROM recipients r JOIN messages m ON m.id = r.message_id
                        WHERE r.kind = 'from' AND m.thread_id IS NOT NULL
                          AND r.address_id IN ({})
                        GROUP BY m.thread_id) x
                     JOIN (
                       SELECT m.thread_id AS t, min(m.received_at) AS first
                         FROM recipients r JOIN messages m ON m.id = r.message_id
                        WHERE r.kind = 'from' AND m.thread_id IS NOT NULL
                          AND r.address_id IN ({})
                        GROUP BY m.thread_id) y ON y.t = x.t
                     WHERE x.last < y.first",
                    marks(0, olds.len()),
                    marks(olds.len(), news.len())
                ),
                params,
            )
            .await?;
            if threads > 0 {
                let first = |p: &postio_model::Contact| {
                    p.addresses
                        .first()
                        .map(|x| x.address.address.clone())
                        .unwrap_or_default()
                };
                return Ok(Some((
                    first(old),
                    first(new),
                    u32::try_from(threads).unwrap_or(u32::MAX),
                )));
            }
        }
        Ok(None)
    }

    pub async fn suggestion_pairs(
        &self,
        limit: u32,
    ) -> Result<Vec<(postio_model::Contact, postio_model::Contact, u32)>> {
        let suggestions = self.suggestions(limit).await?;
        Ok(suggestions
            .into_iter()
            .map(|suggestion| {
                let replies = match suggestion.reason {
                    SuggestionReason::Replied { replies } => replies,
                    SuggestionReason::SameName => 0,
                };
                let [a, b] = suggestion.people;
                (a, b, replies)
            })
            .collect())
    }
}

pub(super) const BOUNCE_RECENT_DAYS: i64 = 30;
