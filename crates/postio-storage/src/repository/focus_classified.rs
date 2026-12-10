//! A record says a message had a stage at a classifier version; catch-up (newest first, for mail
//! filed by another app or before Focus first opened) reads what has none at the current one, so a
//! newer classifier makes every message due again.

use postio_model::{MailboxId, MessageId};

use super::messages::placeholders;
use super::to_millis;

use crate::error::Result;
use crate::sql::{self, RowExt as _, bind};
use crate::store::Connection;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FocusStage {
    Filing,
    Body,
}

impl FocusStage {
    pub const fn as_str(self) -> &'static str {
        match self {
            FocusStage::Filing => "filing",
            FocusStage::Body => "body",
        }
    }
}

#[derive(Debug)]
pub struct FocusClassifiedRepository<'a> {
    connection: &'a Connection,
}

impl<'a> FocusClassifiedRepository<'a> {
    pub fn new(connection: &'a Connection) -> Self {
        Self { connection }
    }

    /// One statement: a walk of the inbox's list index newest first that stops at `since` or the
    /// batch, each record a key lookup.
    pub async fn pending_bodies(
        &self,
        inbox: MailboxId,
        since: jiff::Timestamp,
        version: u32,
        limit: u32,
    ) -> Result<Vec<MessageId>> {
        sql::all(
            self.connection,
            Self::explain_pending_bodies(),
            bind![
                inbox.get(),
                to_millis(since),
                i64::from(version),
                i64::from(limit)
            ],
            |row| Ok(MessageId::new(row.col(0)?)),
        )
        .await
    }

    pub fn explain_pending_bodies() -> &'static str {
        "SELECT m.id FROM messages m
          WHERE m.mailbox_id = ?1 AND m.sort_at >= ?2 AND m.deleted_locally = 0
            AND m.body_state IN ('partial', 'full')
            AND NOT EXISTS (SELECT 1 FROM focus_classified c
                             WHERE c.message_id = m.id AND c.stage = 'body'
                               AND c.version = ?3)
          ORDER BY m.sort_at DESC, m.id DESC
          LIMIT ?4"
    }

    /// One statement: message ids only grow, so the walk is of rows newer than `after`, never the
    /// mail before it.
    pub async fn pending_filings(
        &self,
        inbox: MailboxId,
        after: MessageId,
        version: u32,
        limit: u32,
    ) -> Result<Vec<MessageId>> {
        sql::all(
            self.connection,
            Self::explain_pending_filings(),
            bind![
                inbox.get(),
                after.get(),
                i64::from(version),
                i64::from(limit)
            ],
            |row| Ok(MessageId::new(row.col(0)?)),
        )
        .await
    }

    pub fn explain_pending_filings() -> &'static str {
        "SELECT m.id FROM messages m
          WHERE m.id > ?2 AND m.mailbox_id = ?1 AND m.deleted_locally = 0
            AND NOT EXISTS (SELECT 1 FROM focus_classified c
                             WHERE c.message_id = m.id AND c.stage = 'filing'
                               AND c.version = ?3)
          ORDER BY m.id DESC
          LIMIT ?4"
    }

    /// The mail the body stage's catch-up would take: in an inbox, filed since `since`, body here,
    /// not yet classified at `version`. One statement.
    pub async fn bodies_to_classify(
        &self,
        messages: &[MessageId],
        since: jiff::Timestamp,
        version: u32,
    ) -> Result<Vec<MessageId>> {
        if messages.is_empty() {
            return Ok(Vec::new());
        }
        let sql = format!(
            "SELECT m.id FROM messages m JOIN mailboxes b ON b.id = m.mailbox_id
              WHERE m.id IN ({}) AND b.role = 'inbox'
                AND m.sort_at >= ?1 AND m.deleted_locally = 0
                AND m.body_state IN ('partial', 'full')
                AND NOT EXISTS (SELECT 1 FROM focus_classified c
                                 WHERE c.message_id = m.id AND c.stage = 'body'
                                   AND c.version = ?2)
              ORDER BY m.sort_at DESC, m.id DESC",
            placeholders(messages.len(), 3)
        );
        let mut arguments = vec![
            turso::Value::Integer(to_millis(since)),
            turso::Value::Integer(i64::from(version)),
        ];
        arguments.extend(
            messages
                .iter()
                .map(|message| turso::Value::Integer(message.get())),
        );
        sql::all(self.connection, &sql, arguments, |row| {
            Ok(MessageId::new(row.col(0)?))
        })
        .await
    }

    /// The [`validation_unchecked`](Self::validation_unchecked) statement, for plan checks.
    pub fn explain_validation_unchecked() -> &'static str {
        "SELECT m.id FROM messages m
          WHERE m.mailbox_id = ?1 AND m.sort_at >= ?2 AND m.deleted_locally = 0
            AND m.body_state IN ('partial', 'full')
            AND m.validation_checked_at IS NULL
          ORDER BY m.sort_at DESC, m.id DESC
          LIMIT ?3"
    }

    /// Inbox rows with a body whose validation code was never checked, newest first. This is the
    /// catch-up for bodies stored before the feature or missed by sync, which the classifier-version
    /// record cannot express. One statement.
    pub async fn validation_unchecked(
        &self,
        inbox: MailboxId,
        since: jiff::Timestamp,
        limit: u32,
    ) -> Result<Vec<MessageId>> {
        sql::all(
            self.connection,
            Self::explain_validation_unchecked(),
            bind![inbox.get(), to_millis(since), i64::from(limit)],
            |row| Ok(MessageId::new(row.col(0)?)),
        )
        .await
    }

    pub async fn record(
        &self,
        messages: &[MessageId],
        stage: FocusStage,
        version: u32,
    ) -> Result<()> {
        if messages.is_empty() {
            return Ok(());
        }
        let sql = format!(
            "INSERT INTO focus_classified (message_id, stage, version)
             SELECT id, ?1, ?2 FROM messages WHERE id IN ({})
             ON CONFLICT (message_id, stage) DO UPDATE SET version = excluded.version",
            placeholders(messages.len(), 3)
        );
        let mut arguments = vec![
            turso::Value::Text(stage.as_str().to_owned()),
            turso::Value::Integer(i64::from(version)),
        ];
        arguments.extend(
            messages
                .iter()
                .map(|message| turso::Value::Integer(message.get())),
        );
        sql::execute(self.connection, &sql, arguments).await?;
        Ok(())
    }
}
