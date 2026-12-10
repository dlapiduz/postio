use postio_model::{
    AccountId, Found, MessageId, Order, OrderEvent, OrderId, OrderNumber, OrderStatus, Part,
    ThreadId,
};

use super::{from_millis, to_millis, unknown_enum};

use crate::error::Result;
use crate::sql::{self, RowExt as _, bind};
use crate::store::Connection;

const DAY_MILLIS: i64 = 24 * 60 * 60 * 1000;
const NO_NEWS_MILLIS: i64 = 30 * DAY_MILLIS;

const ON_THE_WAY: &str = "SELECT id, account_id, domain, number, dismissed_at,
        latest_message_id, latest_status, latest_sent_at
   FROM orders
  WHERE dismissed_at IS NULL
    AND latest_sent_at > ?3
    AND latest_status NOT IN ('cancelled', 'returned')
    AND (latest_status != 'delivered' OR latest_sent_at > ?1)
  ORDER BY latest_sent_at DESC, id DESC LIMIT ?2";

#[derive(Debug)]
pub struct OrderRepository<'a> {
    connection: &'a Connection,
}

impl<'a> OrderRepository<'a> {
    pub fn new(connection: &'a Connection) -> Self {
        Self { connection }
    }

    /// The message joins the order its sender and number name, else its thread's; recording a
    /// message again replaces what it said and leaves it in its order, merging an unnumbered
    /// order into the numbered one if body backfill later discovers its number.
    pub async fn record(&self, event: &OrderEvent) -> Result<OrderId> {
        let event = event.clone();
        sql::in_scope(self.connection, |transaction| async move {
            let key = event.number.as_ref().map(|number| number.key.clone());
            let own = sql::first(
                &transaction,
                "SELECT o.id, o.number
                   FROM order_events e
                   JOIN orders o ON o.id = e.order_id
                  WHERE e.message_id = ?1",
                [event.message.get()],
                |row| Ok((OrderId::new(row.col(0)?), row.opt_text(1)?)),
            )
            .await?;
            let order = match own {
                Some((own_id, own_number)) => {
                    if own_number.is_none()
                        && let Some(key) = &key
                    {
                        let existing = sql::first(
                            &transaction,
                            "SELECT id FROM orders
                              WHERE account_id = ?1 AND domain = ?2 AND number = ?3 AND id != ?4
                              ORDER BY id LIMIT 1",
                            bind![
                                event.account.get(),
                                event.domain.clone(),
                                key.clone(),
                                own_id.get()
                            ],
                            |row| Ok(OrderId::new(row.col(0)?)),
                        )
                        .await?;
                        if let Some(target) = existing {
                            sql::execute(
                                &transaction,
                                "UPDATE order_events SET order_id = ?1 WHERE order_id = ?2",
                                bind![target.get(), own_id.get()],
                            )
                            .await?;
                            sql::execute(
                                &transaction,
                                "DELETE FROM orders WHERE id = ?1",
                                [own_id.get()],
                            )
                            .await?;
                            target
                        } else {
                            sql::execute(
                                &transaction,
                                "UPDATE orders SET number = ?2 WHERE id = ?1 AND number IS NULL",
                                bind![own_id.get(), key.clone()],
                            )
                            .await?;
                            own_id
                        }
                    } else {
                        own_id
                    }
                }
                None => match gather(&transaction, &event).await? {
                    Some(order) => {
                        if let Some(key) = &key {
                            sql::execute(
                                &transaction,
                                "UPDATE orders SET number = ?2 WHERE id = ?1 AND number IS NULL",
                                bind![order.get(), key.clone()],
                            )
                            .await?;
                        }
                        order
                    }
                    None => {
                        sql::execute(
                            &transaction,
                            "INSERT INTO orders (account_id, domain, number) VALUES (?1, ?2, ?3)",
                            bind![event.account.get(), event.domain.clone(), key],
                        )
                        .await?;
                        OrderId::new(transaction.last_insert_rowid())
                    }
                },
            };
            let number = event.number.as_ref().map(|number| &number.at);
            sql::execute(
                &transaction,
                "INSERT INTO order_events
                     (message_id, order_id, status, sent_at, status_part, status_start,
                      status_end, number_part, number_start, number_end)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                 ON CONFLICT (message_id) DO UPDATE SET
                     order_id = excluded.order_id,
                     status = excluded.status, sent_at = excluded.sent_at,
                     status_part = excluded.status_part, status_start = excluded.status_start,
                     status_end = excluded.status_end, number_part = excluded.number_part,
                     number_start = excluded.number_start, number_end = excluded.number_end",
                bind![
                    event.message.get(),
                    order.get(),
                    event.status.as_str(),
                    to_millis(event.sent_at),
                    event.status_at.part.as_str(),
                    event.status_at.span.start as i64,
                    event.status_at.span.end as i64,
                    number.map(|found| found.part.as_str()),
                    number.map(|found| found.span.start as i64),
                    number.map(|found| found.span.end as i64)
                ],
            )
            .await?;
            refresh_latest(&transaction, order).await?;
            Ok(order)
        })
        .await
    }

    pub fn explain_on_the_way() -> &'static str {
        ON_THE_WAY
    }

    /// Newest first. An order is gone a day after its delivery message was sent, at once when
    /// cancelled or returned, while dismissed, and 30 days after its latest news; none of them
    /// touches its mail.
    pub async fn on_the_way(&self, now: jiff::Timestamp, limit: u32) -> Result<Vec<Order>> {
        sql::all(
            self.connection,
            Self::explain_on_the_way(),
            bind![
                to_millis(now) - DAY_MILLIS,
                i64::from(limit),
                to_millis(now) - NO_NEWS_MILLIS
            ],
            |row| {
                Ok(Order {
                    id: OrderId::new(row.col(0)?),
                    account: AccountId::new(row.col(1)?),
                    domain: row.text(2)?,
                    number: row.opt_text(3)?,
                    dismissed_at: row.opt_int(4)?.map(from_millis),
                    latest: MessageId::new(row.col(5)?),
                    status: status(&row.text(6)?)?,
                    status_at: from_millis(row.col(7)?),
                })
            },
        )
        .await
    }

    /// Newest first.
    pub async fn events(&self, order: OrderId) -> Result<Vec<OrderEvent>> {
        sql::all(
            self.connection,
            "SELECT e.message_id, o.account_id, m.thread_id, o.domain, e.sent_at, e.status,
                    e.status_part, e.status_start, e.status_end,
                    e.number_part, e.number_start, e.number_end, o.number
               FROM order_events e
               JOIN orders o ON o.id = e.order_id
               LEFT JOIN messages m ON m.id = e.message_id
              WHERE e.order_id = ?1
              ORDER BY e.sent_at DESC, e.message_id DESC",
            [order.get()],
            |row| {
                let number = match (row.opt_text(9)?, row.opt_int(10)?, row.opt_int(11)?) {
                    (Some(part), Some(start), Some(end)) => Some(OrderNumber {
                        key: row.text(12)?,
                        at: found(&part, start, end)?,
                    }),
                    _ => None,
                };
                Ok(OrderEvent {
                    message: MessageId::new(row.col(0)?),
                    account: AccountId::new(row.col(1)?),
                    thread: row.opt_int(2)?.map(ThreadId::new),
                    domain: row.text(3)?,
                    sent_at: from_millis(row.col(4)?),
                    status: status(&row.text(5)?)?,
                    status_at: found(&row.text(6)?, row.col(7)?, row.col(8)?)?,
                    number,
                })
            },
        )
        .await
    }

    pub async fn dismiss(&self, order: OrderId, at: jiff::Timestamp) -> Result<()> {
        sql::execute(
            self.connection,
            "UPDATE orders SET dismissed_at = ?2 WHERE id = ?1",
            bind![order.get(), to_millis(at)],
        )
        .await?;
        Ok(())
    }

    pub async fn restore(&self, order: OrderId) -> Result<()> {
        sql::execute(
            self.connection,
            "UPDATE orders SET dismissed_at = NULL WHERE id = ?1",
            [order.get()],
        )
        .await?;
        Ok(())
    }
}

async fn refresh_latest(connection: &Connection, order: OrderId) -> Result<()> {
    let latest = sql::first(
        connection,
        "SELECT message_id, status, sent_at FROM order_events
          WHERE order_id = ?1 ORDER BY sent_at DESC, message_id DESC LIMIT 1",
        [order.get()],
        |row| Ok((row.int(0)?, row.text(1)?, row.int(2)?)),
    )
    .await?;
    let (message_id, status, sent_at) = match latest {
        Some((message_id, status, sent_at)) => (Some(message_id), Some(status), Some(sent_at)),
        None => (None, None, None),
    };
    sql::execute(
        connection,
        "UPDATE orders
            SET latest_message_id = ?2, latest_status = ?3, latest_sent_at = ?4
          WHERE id = ?1",
        bind![order.get(), message_id, status, sent_at],
    )
    .await?;
    Ok(())
}

async fn gather(connection: &Connection, event: &OrderEvent) -> Result<Option<OrderId>> {
    if let Some(number) = &event.number {
        let named = sql::first(
            connection,
            "SELECT id FROM orders WHERE account_id = ?1 AND domain = ?2 AND number = ?3
              ORDER BY id LIMIT 1",
            bind![
                event.account.get(),
                event.domain.clone(),
                number.key.clone()
            ],
            |row| Ok(OrderId::new(row.col(0)?)),
        )
        .await?;
        if named.is_some() {
            return Ok(named);
        }
    }
    let Some(thread) = event.thread else {
        return Ok(None);
    };
    sql::first(
        connection,
        "SELECT o.id FROM messages m
           JOIN order_events e ON e.message_id = m.id
           JOIN orders o ON o.id = e.order_id
          WHERE m.thread_id = ?1 AND m.id != ?2 AND (?3 = 0 OR o.number IS NULL)
          ORDER BY e.sent_at DESC, e.message_id DESC LIMIT 1",
        bind![
            thread.get(),
            event.message.get(),
            i64::from(event.number.is_some())
        ],
        |row| Ok(OrderId::new(row.col(0)?)),
    )
    .await
}

fn status(name: &str) -> Result<OrderStatus> {
    OrderStatus::from_name(name).ok_or_else(|| unknown_enum("order_events.status", name))
}

fn found(part: &str, start: i64, end: i64) -> Result<Found> {
    let part = Part::from_name(part).ok_or_else(|| unknown_enum("order_events.part", part))?;
    Ok(Found {
        part,
        span: start as usize..end as usize,
    })
}
