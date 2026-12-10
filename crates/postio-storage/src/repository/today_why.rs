use std::collections::{HashMap, HashSet};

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

    /// Empty `why` marks a checked message that had no usable quote so Today does not re-ask it.
    pub async fn record_none(&self, message: MessageId, model: &str) -> Result<()> {
        sql::execute(
            self.connection,
            "INSERT INTO today_why (message_id, model, why, quote)
             VALUES (?1, ?2, '', '')
             ON CONFLICT (message_id, model) DO UPDATE SET
                 why = '', quote = ''",
            bind![message.get(), model.to_owned()],
        )
        .await?;
        Ok(())
    }

    /// In the order asked, only for messages that have a non-empty why for `model`.
    pub async fn found(
        &self,
        messages: &[MessageId],
        model: &str,
    ) -> Result<Vec<(MessageId, WhyLine)>> {
        if messages.is_empty() {
            return Ok(Vec::new());
        }
        let placeholders = super::messages::placeholders(messages.len(), 2);
        let mut params = Vec::with_capacity(messages.len() + 1);
        params.push(turso::Value::Text(model.to_owned()));
        params.extend(
            messages
                .iter()
                .map(|message| turso::Value::Integer(message.get())),
        );
        let rows = sql::all(
            self.connection,
            &format!(
                "SELECT message_id, why, quote FROM today_why
                  WHERE model = ?1 AND message_id IN ({placeholders}) AND why != ''"
            ),
            params,
            |row| {
                Ok((
                    MessageId::new(row.col(0)?),
                    WhyLine {
                        why: row.text(1)?,
                        quote: row.text(2)?,
                    },
                ))
            },
        )
        .await?;
        let by_id: HashMap<MessageId, WhyLine> = rows.into_iter().collect();
        Ok(messages
            .iter()
            .filter_map(|message| by_id.get(message).cloned().map(|line| (*message, line)))
            .collect())
    }

    pub async fn missing(&self, messages: &[MessageId], model: &str) -> Result<Vec<MessageId>> {
        if messages.is_empty() {
            return Ok(Vec::new());
        }
        let placeholders = super::messages::placeholders(messages.len(), 2);
        let mut params = Vec::with_capacity(messages.len() + 1);
        params.push(turso::Value::Text(model.to_owned()));
        params.extend(
            messages
                .iter()
                .map(|message| turso::Value::Integer(message.get())),
        );
        let rows = sql::all(
            self.connection,
            &format!(
                "SELECT message_id FROM today_why
                  WHERE model = ?1 AND message_id IN ({placeholders})"
            ),
            params,
            |row| Ok(MessageId::new(row.col(0)?)),
        )
        .await?;
        let have: HashSet<MessageId> = rows.into_iter().collect();
        Ok(messages
            .iter()
            .copied()
            .filter(|message| !have.contains(message))
            .collect())
    }

    pub async fn any(&self) -> Result<bool> {
        Ok(sql::first(
            self.connection,
            "SELECT 1 FROM today_why LIMIT 1",
            (),
            |_| Ok(()),
        )
        .await?
        .is_some())
    }

    /// For the switch turned off: nothing the model said stays on disk.
    pub async fn clear(&self) -> Result<()> {
        sql::execute(self.connection, "DELETE FROM today_why", ()).await?;
        Ok(())
    }
}
