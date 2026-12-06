use postio_model::MessageId;
use postio_model::today::WhyLine;

use crate::error::Result;
use crate::sql::{self, RowExt as _, bind};
use crate::store::Connection;

#[derive(Debug)]
pub struct TodayWhyRepository<'a> {
    connection: &'a Connection,
}

impl<'a> TodayWhyRepository<'a> {
    pub fn new(connection: &'a Connection) -> Self {
        Self { connection }
    }

    pub async fn record(&self, message: MessageId, model: &str, line: &WhyLine) -> Result<()> {
        sql::execute(
            self.connection,
            "INSERT INTO today_why (message_id, model, why, quote)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (message_id, model) DO UPDATE SET
                 why = excluded.why, quote = excluded.quote",
            bind![
                message.get(),
                model.to_owned(),
                line.why.clone(),
                line.quote.clone()
            ],
        )
        .await?;
        Ok(())
    }

    /// In the order asked, only for messages that have one for `model`.
    pub async fn found(
        &self,
        messages: &[MessageId],
        model: &str,
    ) -> Result<Vec<(MessageId, WhyLine)>> {
        let mut found = Vec::new();
        for message in messages {
            let rows = sql::all(
                self.connection,
                "SELECT why, quote FROM today_why
                  WHERE message_id = ?1 AND model = ?2",
                bind![message.get(), model.to_owned()],
                |row| {
                    Ok(WhyLine {
                        why: row.text(0)?,
                        quote: row.text(1)?,
                    })
                },
            )
            .await?;
            found.extend(rows.into_iter().map(|line| (*message, line)));
        }
        Ok(found)
    }

    pub async fn missing(&self, messages: &[MessageId], model: &str) -> Result<Vec<MessageId>> {
        let have: Vec<MessageId> = self
            .found(messages, model)
            .await?
            .into_iter()
            .map(|(message, _)| message)
            .collect();
        Ok(messages
            .iter()
            .copied()
            .filter(|message| !have.contains(message))
            .collect())
    }

    /// For the switch turned off: nothing the model said stays on disk.
    pub async fn clear(&self) -> Result<()> {
        sql::execute(self.connection, "DELETE FROM today_why", ()).await?;
        Ok(())
    }
}
