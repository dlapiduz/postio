use std::collections::HashMap;

use postio_model::today::ComingUp;
use postio_model::{MessageId, OrderId};

use super::{from_millis, to_millis};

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
        let model = model.to_owned();
        let sig = signature(ranked);
        let ranking = ranked
            .iter()
            .map(|message| message.get().to_string())
            .collect::<Vec<_>>()
            .join(",");
        sql::in_scope(self.connection, |transaction| async move {
            sql::execute(
                &transaction,
                "DELETE FROM today_order WHERE model = ?1",
                bind![model.clone()],
            )
            .await?;
            sql::execute(
                &transaction,
                "INSERT INTO today_order (model, signature, ranking) VALUES (?1, ?2, ?3)",
                bind![model, sig, ranking],
            )
            .await?;
            Ok(())
        })
        .await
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

    /// For each `(order, its latest message)` that has been read by `model`, in the order asked.
    pub async fn readings(
        &self,
        orders: &[(OrderId, MessageId)],
        model: &str,
    ) -> Result<Vec<(OrderId, OrderWords)>> {
        if orders.is_empty() {
            return Ok(Vec::new());
        }
        let placeholders = super::messages::placeholders(orders.len(), 2);
        let mut params = Vec::with_capacity(orders.len() + 1);
        params.push(turso::Value::Text(model.to_owned()));
        params.extend(
            orders
                .iter()
                .map(|(order, _)| turso::Value::Integer(order.get())),
        );
        let rows = sql::all(
            self.connection,
            &format!(
                "SELECT order_id, message_id, arrival, items FROM order_reading
                  WHERE model = ?1 AND order_id IN ({placeholders})"
            ),
            params,
            |row| {
                Ok((
                    (OrderId::new(row.col(0)?), MessageId::new(row.col(1)?)),
                    OrderWords {
                        arrival: row.text(2)?,
                        items: row.text(3)?,
                    },
                ))
            },
        )
        .await?;
        let by_pair: HashMap<(OrderId, MessageId), OrderWords> = rows.into_iter().collect();
        Ok(orders
            .iter()
            .filter_map(|pair| by_pair.get(pair).cloned().map(|words| (pair.0, words)))
            .collect())
    }

    pub async fn any_rankings(&self) -> Result<bool> {
        Ok(sql::first(
            self.connection,
            "SELECT 1 FROM today_order LIMIT 1",
            (),
            |_| Ok(()),
        )
        .await?
        .is_some())
    }

    pub async fn any_readings(&self) -> Result<bool> {
        Ok(sql::first(
            self.connection,
            "SELECT 1 FROM order_reading LIMIT 1",
            (),
            |_| Ok(()),
        )
        .await?
        .is_some())
    }

    /// Cached coming-up results for `messages` under `model`, in the order asked. `None` marks a
    /// message the model already checked and found no event in.
    pub async fn coming_cached(
        &self,
        messages: &[MessageId],
        model: &str,
    ) -> Result<Vec<(MessageId, Option<ComingUp>)>> {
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
                "SELECT message_id, kind, title, start_at, place, detail FROM today_coming
                  WHERE model = ?1 AND message_id IN ({placeholders})"
            ),
            params,
            |row| {
                let message = MessageId::new(row.col(0)?);
                let item = match (row.opt_text(2)?, row.opt_int(3)?) {
                    (Some(title), Some(start_at)) => Some(ComingUp {
                        message,
                        kind: row
                            .opt_text(1)?
                            .as_deref()
                            .and_then(postio_model::today::ComingKind::from_name)
                            .unwrap_or_default(),
                        title,
                        start: from_millis(start_at),
                        place: row.opt_text(4)?.unwrap_or_default(),
                        detail: row.opt_text(5)?.unwrap_or_default(),
                    }),
                    _ => None,
                };
                Ok((message, item))
            },
        )
        .await?;
        let by_id: HashMap<MessageId, Option<ComingUp>> = rows.into_iter().collect();
        Ok(messages
            .iter()
            .filter_map(|message| by_id.get(message).cloned().map(|item| (*message, item)))
            .collect())
    }

    pub async fn record_coming(
        &self,
        message: MessageId,
        model: &str,
        item: &ComingUp,
    ) -> Result<()> {
        sql::execute(
            self.connection,
            "INSERT INTO today_coming (message_id, model, kind, title, start_at, place, detail)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (message_id, model) DO UPDATE SET
                 kind = excluded.kind, title = excluded.title, start_at = excluded.start_at,
                 place = excluded.place, detail = excluded.detail",
            bind![
                message.get(),
                model.to_owned(),
                item.kind.as_str().to_owned(),
                item.title.clone(),
                to_millis(item.start),
                item.place.clone(),
                item.detail.clone()
            ],
        )
        .await?;
        Ok(())
    }

    pub async fn record_no_coming(&self, message: MessageId, model: &str) -> Result<()> {
        sql::execute(
            self.connection,
            "INSERT INTO today_coming (message_id, model, kind, title, start_at, place, detail)
             VALUES (?1, ?2, NULL, NULL, NULL, NULL, NULL)
             ON CONFLICT (message_id, model) DO UPDATE SET
                 kind = NULL, title = NULL, start_at = NULL, place = NULL, detail = NULL",
            bind![message.get(), model.to_owned()],
        )
        .await?;
        Ok(())
    }

    pub async fn any_coming(&self) -> Result<bool> {
        Ok(sql::first(
            self.connection,
            "SELECT 1 FROM today_coming LIMIT 1",
            (),
            |_| Ok(()),
        )
        .await?
        .is_some())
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

    pub async fn forget_coming(&self) -> Result<()> {
        sql::execute(self.connection, "DELETE FROM today_coming", ()).await?;
        Ok(())
    }
}
