use postio_model::{MessageId, OrderId};

use crate::error::Result;
use crate::sql::{self, RowExt as _, bind};
use crate::store::Connection;

pub use postio_model::OrderWords;

#[derive(Debug)]
pub struct TodayCacheRepository<'a> {
    connection: &'a Connection,
}

fn signature(messages: &[MessageId]) -> String {
    let mut ids: Vec<i64> = messages.iter().map(|message| message.get()).collect();
    ids.sort_unstable();
    ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
}

impl<'a> TodayCacheRepository<'a> {
    pub fn new(connection: &'a Connection) -> Self {
        Self { connection }
    }

    /// The model's order of exactly this set of messages, most pressing first.
    pub async fn ranking(
        &self,
        model: &str,
        messages: &[MessageId],
    ) -> Result<Option<Vec<MessageId>>> {
        let found = sql::all(
            self.connection,
            "SELECT ranking FROM today_order WHERE model = ?1 AND signature = ?2",
            bind![model.to_owned(), signature(messages)],
            |row| row.text(0),
        )
        .await?;
        Ok(found.first().map(|ranking| {
            ranking
                .split(',')
                .filter_map(|id| id.parse().ok().map(MessageId::new))
                .collect()
        }))
    }

    /// Replaces what `model` kept: only the latest set is worth keeping.
    pub async fn record_ranking(&self, model: &str, ranked: &[MessageId]) -> Result<()> {
        sql::execute(
            self.connection,
            "DELETE FROM today_order WHERE model = ?1",
            bind![model.to_owned()],
        )
        .await?;
        let ranking = ranked
            .iter()
            .map(|message| message.get().to_string())
            .collect::<Vec<_>>()
            .join(",");
        sql::execute(
            self.connection,
            "INSERT INTO today_order (model, signature, ranking) VALUES (?1, ?2, ?3)",
            bind![model.to_owned(), signature(ranked), ranking],
        )
        .await?;
        Ok(())
    }

    pub async fn record_reading(
        &self,
        order: OrderId,
        message: MessageId,
        model: &str,
        words: &OrderWords,
    ) -> Result<()> {
        sql::execute(
            self.connection,
            "INSERT INTO order_reading (order_id, message_id, model, arrival, items)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (order_id, message_id, model) DO UPDATE SET
                 arrival = excluded.arrival, items = excluded.items",
            bind![
                order.get(),
                message.get(),
                model.to_owned(),
                words.arrival.clone(),
                words.items.clone()
            ],
        )
        .await?;
        Ok(())
    }

    /// For each `(order, its latest message)` that has been read by `model`.
    pub async fn readings(
        &self,
        orders: &[(OrderId, MessageId)],
        model: &str,
    ) -> Result<Vec<(OrderId, OrderWords)>> {
        let mut found = Vec::new();
        for (order, message) in orders {
            let rows = sql::all(
                self.connection,
                "SELECT arrival, items FROM order_reading
                  WHERE order_id = ?1 AND message_id = ?2 AND model = ?3",
                bind![order.get(), message.get(), model.to_owned()],
                |row| {
                    Ok(OrderWords {
                        arrival: row.text(0)?,
                        items: row.text(1)?,
                    })
                },
            )
            .await?;
            found.extend(rows.into_iter().map(|words| (*order, words)));
        }
        Ok(found)
    }

    /// For a switch turned off: nothing the model said stays on disk.
    pub async fn forget_rankings(&self) -> Result<()> {
        sql::execute(self.connection, "DELETE FROM today_order", ()).await?;
        Ok(())
    }

    pub async fn forget_readings(&self) -> Result<()> {
        sql::execute(self.connection, "DELETE FROM order_reading", ()).await?;
        Ok(())
    }
}
