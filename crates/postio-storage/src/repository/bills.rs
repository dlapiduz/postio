use postio_model::{AccountId, Bill, BillEvent, BillKind, MessageId};

use super::{from_millis, to_millis, unknown_enum};

use crate::error::Result;
use crate::sql::{self, RowExt as _, bind};
use crate::store::Connection;

#[derive(Debug)]
pub struct BillRepository<'a> {
    connection: &'a Connection,
}

impl<'a> BillRepository<'a> {
    pub fn new(connection: &'a Connection) -> Self {
        Self { connection }
    }

    /// Recording a message again replaces what it said and keeps it dismissed if it was.
    pub async fn record(&self, event: &BillEvent) -> Result<()> {
        sql::execute(
            self.connection,
            "INSERT INTO bill_events
                 (message_id, account_id, domain, kind, sent_at, due_on, at_part, at_start, at_end, amount)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT (message_id) DO UPDATE SET
                 kind = excluded.kind, sent_at = excluded.sent_at, due_on = excluded.due_on,
                 at_part = excluded.at_part, at_start = excluded.at_start,
                 at_end = excluded.at_end, amount = COALESCE(excluded.amount, bill_events.amount)",
            bind![
                event.message.get(),
                event.account.get(),
                event.domain.clone(),
                event.kind.as_str(),
                to_millis(event.sent_at),
                event.due.map(|due| due.to_string()),
                event.at.part.as_str(),
                event.at.span.start as i64,
                event.at.span.end as i64,
                event.amount.clone()
            ],
        )
        .await?;
        Ok(())
    }

    /// Soonest due first. Unpaid until a later message from the same sender says it was paid, or
    /// the person dismisses it; bills due before `oldest_due` are left out so years-old archive
    /// mail does not crowd out current bills.
    pub async fn unpaid(&self, oldest_due: jiff::civil::Date, limit: u32) -> Result<Vec<Bill>> {
        sql::all(
            self.connection,
            "SELECT b.message_id, b.account_id, b.domain, b.sent_at, b.due_on, b.kind,
                    b.amount, f.name
               FROM bill_events b
               LEFT JOIN recipients f
                 ON f.message_id = b.message_id AND f.kind = 'from' AND f.position = 0
              WHERE b.kind = 'due' AND b.dismissed_at IS NULL
                AND b.due_on >= ?1
                AND NOT EXISTS (SELECT 1 FROM bill_events p
                                 WHERE p.account_id = b.account_id AND p.domain = b.domain
                                   AND p.kind = 'paid' AND p.sent_at > b.sent_at)
              ORDER BY b.due_on ASC, b.message_id ASC LIMIT ?2",
            bind![oldest_due.to_string(), i64::from(limit)],
            |row| {
                let kind = row.text(5)?;
                BillKind::from_name(&kind)
                    .ok_or_else(|| unknown_enum("bill_events.kind", &kind))?;
                let due = row.text(4)?;
                Ok(Bill {
                    message: MessageId::new(row.col(0)?),
                    account: AccountId::new(row.col(1)?),
                    domain: row.text(2)?,
                    biller: row.opt_text(7)?,
                    amount: row.opt_text(6)?,
                    sent_at: from_millis(row.col(3)?),
                    due: due
                        .parse()
                        .map_err(|_| unknown_enum("bill_events.due_on", &due))?,
                })
            },
        )
        .await
    }

    pub async fn dismiss(&self, message: MessageId, at: jiff::Timestamp) -> Result<()> {
        sql::execute(
            self.connection,
            "UPDATE bill_events SET dismissed_at = ?2 WHERE message_id = ?1",
            bind![message.get(), to_millis(at)],
        )
        .await?;
        Ok(())
    }

    pub async fn restore(&self, message: MessageId) -> Result<()> {
        sql::execute(
            self.connection,
            "UPDATE bill_events SET dismissed_at = NULL WHERE message_id = ?1",
            [message.get()],
        )
        .await?;
        Ok(())
    }
}
