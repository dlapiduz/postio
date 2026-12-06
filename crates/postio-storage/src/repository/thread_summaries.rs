//! What a model wrote about a thread, kept for the thread's newest message.

use postio_model::ids::{AccountId, MessageId, ThreadId};

use super::{from_millis, to_millis};

use crate::error::Result;
use crate::sql::{self, RowExt as _, bind};
use crate::store::Connection;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredThreadSummary {
    pub newest: MessageId,
    pub model: String,
    pub statements: String,
    pub written_at: jiff::Timestamp,
}

#[derive(Debug)]
pub struct ThreadSummaryRepository<'a> {
    connection: &'a Connection,
}

impl<'a> ThreadSummaryRepository<'a> {
    pub fn new(connection: &'a Connection) -> Self {
        Self { connection }
    }

    pub async fn set(
        &self,
        thread: ThreadId,
        newest: MessageId,
        model: &str,
        statements: &str,
        at: jiff::Timestamp,
    ) -> Result<()> {
        sql::execute(
            self.connection,
            "INSERT INTO thread_summaries (thread_id, newest_message_id, model, statements, written_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (thread_id) DO UPDATE SET
                 newest_message_id = excluded.newest_message_id, model = excluded.model,
                 statements = excluded.statements, written_at = excluded.written_at",
            bind![thread.get(), newest.get(), model, statements, to_millis(at)],
        )
        .await?;
        Ok(())
    }

    pub async fn get(&self, thread: ThreadId) -> Result<Option<StoredThreadSummary>> {
        sql::first(
            self.connection,
            "SELECT newest_message_id, model, statements, written_at
               FROM thread_summaries WHERE thread_id = ?1",
            [thread.get()],
            |row| {
                Ok(StoredThreadSummary {
                    newest: MessageId::new(row.col(0)?),
                    model: row.col(1)?,
                    statements: row.col(2)?,
                    written_at: from_millis(row.col(3)?),
                })
            },
        )
        .await
    }

    /// The feature's switch went off for the account.
    pub async fn clear_account(&self, account: AccountId) -> Result<()> {
        sql::execute(
            self.connection,
            "DELETE FROM thread_summaries
              WHERE thread_id IN (SELECT id FROM threads WHERE account_id = ?1)",
            [account.get()],
        )
        .await?;
        Ok(())
    }

    pub async fn clear(&self) -> Result<()> {
        sql::execute(self.connection, "DELETE FROM thread_summaries", ()).await?;
        Ok(())
    }
}
