use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use postio_ai::{QuerySuggester, Vocabulary};
use postio_config::ModelFeature;
use postio_storage::repository::{AccountRepository, LabelRepository, MailboxRepository};

use crate::Inner;

const DEBOUNCE: Duration = Duration::from_millis(250);

pub(crate) async fn suggest_query(
    inner: &Inner,
    words: String,
    saved: Vec<String>,
    stamp: u64,
) -> Option<String> {
    inner.suggest_stamp.fetch_max(stamp, Ordering::SeqCst);
    tokio::time::sleep(DEBOUNCE).await;
    if inner.suggest_stamp.load(Ordering::SeqCst) != stamp {
        return None;
    }
    let config = inner.wiring.focus.config()?;
    let models = inner
        .focus
        .lock()
        .expect("never poisoned")
        .as_ref()
        .map(|focus| Arc::clone(&focus.models))?;
    let client = models.client(&config, ModelFeature::QuerySuggestion)?;
    let (folders, labels) = names(inner).await?;
    let suggested = tokio::task::spawn_blocking(move || {
        let today = jiff::ZonedDateTime::now().date();
        QuerySuggester::new(client).suggest(
            &words,
            Vocabulary {
                folders: &folders,
                labels: &labels,
                saved_searches: &saved,
            },
            today,
        )
    })
    .await
    .ok()?;
    suggested.ok().flatten()
}

async fn names(inner: &Inner) -> Option<(Vec<String>, Vec<String>)> {
    let reader = inner.wiring.database.read().await.ok()?;
    let mut folders = Vec::new();
    let mut labels = Vec::new();
    for account in AccountRepository::new(&reader).list().await.ok()? {
        folders.extend(
            MailboxRepository::new(&reader)
                .list_for_account(account.id)
                .await
                .ok()?
                .into_iter()
                .map(|mailbox| mailbox.name),
        );
        labels.extend(
            LabelRepository::new(&reader)
                .list(account.id)
                .await
                .ok()?
                .into_iter()
                .map(|label| label.name),
        );
    }
    folders.sort();
    folders.dedup();
    labels.sort();
    labels.dedup();
    Some((folders, labels))
}
