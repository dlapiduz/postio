//! What leaves on a timer: Junk and Trash for emptying (#1932), and coded mail bound for Trash.
//! One page per call, oldest first, so a pass never reads the mailbox.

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

pub struct ExpiryRepository<'a> {
    connection: &'a Connection,
}

impl<'a> ExpiryRepository<'a> {
    pub fn new(connection: &'a Connection) -> Self {
        Self { connection }
    }

    /// Coded mail at or past `cutoff` (`now` less the feature's thirty minutes), never a row in
    /// Trash, Drafts, Sent, on its way out, or one the person moved to another folder themselves.
    /// `trash` is the account's own Trash: a coded row already there is left alone. One statement.
    pub async fn validation_codes_due(
        &self,
        account: AccountId,
        trash: MailboxId,
        cutoff: jiff::Timestamp,
        limit: u32,
    ) -> Result<Expired> {
        let mut messages = sql::all(
            self.connection,
            Self::validation_codes_query(),
            bind![
                account.get(),
                to_millis(cutoff),
                trash.get(),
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

    /// The statement [`validation_codes_due`](Self::validation_codes_due) runs, so a test asks the
    /// planner about the SQL that runs, not a copy. `>= ''` is the `IS NOT NULL` the index seeks,
    /// and `INDEXED BY` names it: this engine's planner will not read a partial index.
    pub fn validation_codes_query() -> &'static str {
        "SELECT messages.mailbox_id, messages.id FROM messages INDEXED BY idx_messages_validation_expiry
           JOIN mailboxes ON mailboxes.id = messages.mailbox_id
          WHERE messages.account_id = ?1 AND messages.validation_code IS NOT NULL
            AND messages.validation_code >= '' AND messages.received_at <= ?2
            AND messages.deleted_locally = 0
            AND messages.validation_user_moved = 0
            AND mailboxes.role NOT IN ('trash', 'drafts', 'sent')
            AND messages.mailbox_id != ?3
            AND (messages.send_state IS NULL OR messages.send_state NOT IN ('queued', 'sending'))
          ORDER BY messages.received_at ASC, messages.id ASC
          LIMIT ?4"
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
}
