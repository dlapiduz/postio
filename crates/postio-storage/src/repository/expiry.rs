//! Candidates for emptying Junk and Trash (#1932); the deleting is [`crate::actions::purge`]. One
//! page per call, oldest first, so a pass never reads the mailbox.

use postio_model::MailboxRole;
use postio_model::ids::{AccountId, MailboxId, MessageId};

use super::to_millis;
use crate::error::Result;
use crate::sql::{self, RowExt as _, bind};
use crate::store::Connection;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expired {
    pub messages: Vec<(MailboxId, MessageId)>,
    pub more: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueValidationCodes {
    pub by_mailbox: Vec<(MailboxId, Vec<MessageId>)>,
    pub more: bool,
    pub next_after: Option<(jiff::Timestamp, MessageId)>,
}

pub struct ExpiryRepository<'a> {
    connection: &'a Connection,
}

impl<'a> ExpiryRepository<'a> {
    pub fn new(connection: &'a Connection) -> Self {
        Self { connection }
    }

    /// Never a Flagged message, and none already hidden by a delete in flight. One statement.
    pub async fn expired_in(
        &self,
        account: AccountId,
        role: MailboxRole,
        before: jiff::Timestamp,
        limit: u32,
    ) -> Result<Expired> {
        let mut messages = sql::all(
            self.connection,
            "SELECT messages.mailbox_id, messages.id FROM messages
               JOIN mailboxes ON mailboxes.id = messages.mailbox_id
              WHERE messages.account_id = ?1 AND mailboxes.role = ?2
                AND messages.received_at < ?3
                AND messages.flagged = 0 AND messages.deleted_locally = 0
              ORDER BY messages.received_at ASC, messages.id ASC
              LIMIT ?4",
            bind![
                account.get(),
                role.as_str(),
                to_millis(before),
                i64::from(limit) + 1
            ]
            .to_vec(),
            |row| Ok((MailboxId::new(row.col(0)?), MessageId::new(row.col(1)?))),
        )
        .await?;
        let more = messages.len() > limit as usize;
        messages.truncate(limit as usize);
        Ok(Expired { messages, more })
    }

    pub async fn validation_codes_due(
        &self,
        account: AccountId,
        at_or_before: jiff::Timestamp,
        after: Option<(jiff::Timestamp, MessageId)>,
        limit: u32,
    ) -> Result<DueValidationCodes> {
        let (after_at, after_id) = match after {
            Some((at, id)) => (Some(to_millis(at)), id.get()),
            None => (None, 0),
        };
        let mut rows = sql::all(
            self.connection,
            "SELECT messages.mailbox_id, messages.id, messages.received_at FROM messages
               JOIN mailboxes ON mailboxes.id = messages.mailbox_id
              WHERE messages.account_id = ?1
                AND messages.validation_code IS NOT NULL
                AND messages.received_at <= ?2
                AND messages.deleted_locally = 0
                AND mailboxes.role NOT IN ('trash', 'drafts', 'sent')
                AND (?3 IS NULL OR messages.received_at > ?3
                     OR (messages.received_at = ?3 AND messages.id > ?4))
              ORDER BY messages.received_at ASC, messages.id ASC
              LIMIT ?5",
            bind![
                account.get(),
                to_millis(at_or_before),
                after_at,
                after_id,
                i64::from(limit) + 1
            ]
            .to_vec(),
            |row| {
                Ok((
                    MailboxId::new(row.col(0)?),
                    MessageId::new(row.col(1)?),
                    row.col::<i64>(2)?,
                ))
            },
        )
        .await?;
        let more = rows.len() > limit as usize;
        rows.truncate(limit as usize);
        let next_after = rows
            .last()
            .map(|(_, id, received)| (super::from_millis(*received), *id));
        let mut by_mailbox: Vec<(MailboxId, Vec<MessageId>)> = Vec::new();
        for (mailbox, id, _) in rows {
            match by_mailbox.last_mut() {
                Some((open, ids)) if *open == mailbox => ids.push(id),
                _ => by_mailbox.push((mailbox, vec![id])),
            }
        }
        Ok(DueValidationCodes {
            by_mailbox,
            more,
            next_after,
        })
    }
}
