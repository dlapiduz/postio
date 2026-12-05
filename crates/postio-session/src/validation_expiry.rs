//! Validation-code expiry: a code email moves to Trash 30 minutes after its received time, on a
//! local-first schedule of its own, never the six-hour auto-empty. The move queues
//! `Operation::Delete { from, trash }`, so the server moves the message and Trash keeps its normal
//! retention; a missing Trash leaves the message where it is.

use std::collections::BTreeMap;

use postio_model::{AccountId, MailboxId, MailboxRole, MessageId};
use postio_storage::Store;
use postio_storage::repository::{ExpiryRepository, MailboxRepository};

/// One page of due rows; a pass keeps paging while it finds a full one.
pub const PAGE: u32 = 200;

pub const AFTER: jiff::SignedDuration = jiff::SignedDuration::from_mins(30);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Report {
    pub moved: usize,
    /// More was due when this pass stopped: the next tick continues.
    pub more: bool,
}

pub async fn run(database: &Store, now: jiff::Timestamp) -> Result<Report, String> {
    let failed = |_| "Postio could not read the mail due to expire".to_owned();
    let connection = database.connect_background().await.map_err(failed)?;
    let accounts = postio_storage::repository::AccountRepository::new(&connection)
        .list_enabled()
        .await
        .map_err(failed)?;
    drop(connection);
    let cutoff = now - AFTER;
    let mut report = Report::default();
    for account in accounts {
        let connection = database.connect_background().await.map_err(failed)?;
        let trash = MailboxRepository::new(&connection)
            .by_role(account.id, MailboxRole::Trash)
            .await
            .map_err(failed)?
            .map(|mailbox| mailbox.id);
        let Some(trash) = trash else {
            continue;
        };
        loop {
            let due = ExpiryRepository::new(&connection)
                .validation_codes_due(account.id, trash, cutoff, PAGE)
                .await
                .map_err(failed)?;
            if due.messages.is_empty() {
                break;
            }
            let mut by_source: BTreeMap<MailboxId, Vec<MessageId>> = BTreeMap::new();
            for (source, id) in due.messages {
                by_source.entry(source).or_default().push(id);
            }
            let moved: usize = by_source.values().map(Vec::len).sum();
            let result: Result<_, postio_storage::Error> =
                postio_storage::transaction(&connection, |scope| {
                    let by_source = by_source.clone();
                    async move {
                        postio_storage::actions::relocate(
                            &scope,
                            account.id,
                            &by_source,
                            trash,
                            postio_storage::actions::Relocation::Trash,
                            now,
                        )
                        .await
                    }
                })
                .await;
            result.map_err(failed)?;
            report.moved += moved;
            if !due.more {
                break;
            }
        }
    }
    Ok(report)
}

/// The accounts whose expiry this pass covers, for a caller that must attribute moves.
#[must_use]
pub fn accounts(rows: &[postio_model::Account]) -> Vec<AccountId> {
    rows.iter().map(|account| account.id).collect()
}
