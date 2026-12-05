use std::collections::BTreeMap;

use postio_model::{AccountId, MailboxId, MessageId};
use postio_storage::actions::{self, Relocation};
use postio_storage::repository::{AccountRepository, ExpiryRepository, MailboxRepository};
use postio_storage::{Store, WritePriority};

pub const LIFETIME: jiff::SignedDuration = jiff::SignedDuration::from_mins(30);

pub const PAGE: u32 = 200;

pub const PAGES_PER_PASS: u32 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Report {
    pub moved: usize,
    pub more: bool,
}

pub async fn run(
    database: &Store,
    now: jiff::Timestamp,
) -> Result<Report, Box<dyn std::error::Error>> {
    let mut report = Report::default();
    let connection = database.connect_background().await?;
    let accounts = AccountRepository::new(&connection).list_enabled().await?;
    let cutoff = now - LIFETIME;
    for account in accounts {
        expire_account(&connection, account.id, cutoff, now, &mut report).await?;
    }
    Ok(report)
}

async fn expire_account(
    connection: &postio_storage::Checkout,
    account: AccountId,
    cutoff: jiff::Timestamp,
    now: jiff::Timestamp,
    report: &mut Report,
) -> Result<(), Box<dyn std::error::Error>> {
    let Some(trash) = MailboxRepository::new(connection)
        .by_role(account, postio_model::MailboxRole::Trash)
        .await?
        .map(|mailbox| mailbox.id)
    else {
        return Ok(());
    };
    let mut after = None;
    for _ in 0..PAGES_PER_PASS {
        let _permit = connection
            .write_gate()
            .acquire(WritePriority::Background)
            .await;
        let page = ExpiryRepository::new(connection)
            .validation_codes_due(account, cutoff, after, PAGE)
            .await?;
        if page.by_mailbox.is_empty() {
            break;
        }
        let mut by_source: BTreeMap<MailboxId, Vec<MessageId>> = BTreeMap::new();
        for (mailbox, ids) in &page.by_mailbox {
            by_source.entry(*mailbox).or_default().extend(ids);
        }
        let moved = by_source.values().map(Vec::len).sum::<usize>();
        postio_storage::transaction::<_, postio_storage::Error, _, _>(connection, |scope| {
            let by_source = by_source.clone();
            async move {
                actions::relocate(&scope, account, &by_source, trash, Relocation::Trash, now).await
            }
        })
        .await?;
        report.moved += moved;
        if !page.more {
            break;
        }
        report.more = true;
        after = page.next_after;
    }
    Ok(())
}
