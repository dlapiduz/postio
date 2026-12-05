//! Time-sensitive arrivals Focus files once their time comes, read a page at a time.

use postio_model::ids::MessageId;

use super::{from_millis, to_millis};

use crate::error::Result;
use crate::sql::{self, RowExt as _, bind};
use crate::store::Connection;

#[derive(Debug)]
pub struct FilingWaitRepository<'a> {
    connection: &'a Connection,
}

impl<'a> FilingWaitRepository<'a> {
    pub fn new(connection: &'a Connection) -> Self {
        Self { connection }
    }

    pub async fn wait(&self, message: MessageId, due_at: jiff::Timestamp) -> Result<()> {
        sql::execute(
            self.connection,
            "INSERT INTO filing_waits (message_id, due_at) VALUES (?1, ?2)
               ON CONFLICT (message_id) DO UPDATE SET due_at = excluded.due_at",
            bind![message.get(), to_millis(due_at)],
        )
        .await?;
        Ok(())
    }

    pub async fn due(&self, now: jiff::Timestamp, limit: u32) -> Result<Vec<MessageId>> {
        sql::all(
            self.connection,
            "SELECT message_id FROM filing_waits WHERE due_at <= ?1
              ORDER BY due_at ASC, message_id ASC LIMIT ?2",
            bind![to_millis(now), i64::from(limit)],
            |row| Ok(MessageId::new(row.col(0)?)),
        )
        .await
    }

    pub async fn settle(&self, messages: &[MessageId]) -> Result<()> {
        for message in messages {
            sql::execute(
                self.connection,
                "DELETE FROM filing_waits WHERE message_id = ?1",
                [message.get()],
            )
            .await?;
        }
        Ok(())
    }

    pub async fn next_due(&self) -> Result<Option<jiff::Timestamp>> {
        let soonest = sql::first(
            self.connection,
            "SELECT due_at FROM filing_waits ORDER BY due_at ASC LIMIT 1",
            (),
            |row| row.col::<i64>(0),
        )
        .await?;
        Ok(soonest.map(from_millis))
    }
}
