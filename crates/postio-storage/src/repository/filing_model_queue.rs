use postio_model::ids::MessageId;

use super::to_millis;

use crate::error::Result;
use crate::sql::{self, RowExt as _, bind};
use crate::store::Connection;

#[derive(Debug)]
pub struct FilingModelQueueRepository<'a> {
    connection: &'a Connection,
}

impl<'a> FilingModelQueueRepository<'a> {
    pub fn new(connection: &'a Connection) -> Self {
        Self { connection }
    }

    /// A message already queued keeps its first place.
    pub async fn queue(&self, messages: &[MessageId], at: jiff::Timestamp) -> Result<()> {
        for message in messages {
            sql::execute(
                self.connection,
                "INSERT INTO filing_model_queue (message_id, queued_at) VALUES (?1, ?2)
                   ON CONFLICT (message_id) DO NOTHING",
                bind![message.get(), to_millis(at)],
            )
            .await?;
        }
        Ok(())
    }

    pub async fn take(&self, limit: u32) -> Result<Vec<MessageId>> {
        sql::all(
            self.connection,
            "SELECT message_id FROM filing_model_queue
              ORDER BY queued_at ASC, message_id ASC LIMIT ?1",
            [i64::from(limit)],
            |row| Ok(MessageId::new(row.col(0)?)),
        )
        .await
    }

    pub async fn settle(&self, messages: &[MessageId]) -> Result<()> {
        for message in messages {
            sql::execute(
                self.connection,
                "DELETE FROM filing_model_queue WHERE message_id = ?1",
                [message.get()],
            )
            .await?;
        }
        Ok(())
    }

    pub async fn clear(&self) -> Result<()> {
        sql::execute(self.connection, "DELETE FROM filing_model_queue", ()).await?;
        Ok(())
    }
}
