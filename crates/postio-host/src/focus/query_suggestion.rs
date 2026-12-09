use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use postio_ai::{CommandSuggester, QuerySuggester, Verb, Vocabulary};
use postio_config::ModelFeature;
use postio_model::{AccountScope, MessageId};
use postio_search::ResultOrder;
use postio_search::facets::Scope;
use postio_storage::repository::{AccountRepository, LabelRepository, MailboxRepository};
use postio_ui::search_view::{CommandVerb, SuggestedCommand, SuggestedQuery};

use crate::Inner;

const DEBOUNCE: Duration = Duration::from_millis(250);

const MOST_RUN_AT_ONCE: u32 = 200;

#[cfg(feature = "test-support")]
pub(crate) static RUN_AT_ONCE: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(MOST_RUN_AT_ONCE);

fn most_run_at_once() -> u32 {
    #[cfg(feature = "test-support")]
    return RUN_AT_ONCE.load(std::sync::atomic::Ordering::Relaxed);
    #[cfg(not(feature = "test-support"))]
    MOST_RUN_AT_ONCE
}

pub(crate) async fn suggest_query(
    inner: &Inner,
    words: String,
    saved: Vec<String>,
    stamp: u64,
) -> Option<SuggestedQuery> {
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
    let commanding = models.client(&config, ModelFeature::CommandsFromWords);
    let (folders, labels) = names(inner).await?;
    let proposed = tokio::task::spawn_blocking(move || {
        let today = jiff::ZonedDateTime::now().date();
        let vocabulary = Vocabulary {
            folders: &folders,
            labels: &labels,
            saved_searches: &saved,
        };
        match commanding {
            Some(client) => CommandSuggester::new(client)
                .propose(&words, vocabulary, today)
                .map(|proposed| proposed.map(|proposed| (proposed.query, proposed.verb))),
            None => QuerySuggester::new(client)
                .suggest(&words, vocabulary, today)
                .map(|query| query.map(|query| (query, None))),
        }
    })
    .await
    .ok()?
    .ok()
    .flatten()?;
    let (query, verb) = proposed;
    let command = match verb {
        Some(verb) => run_on(inner, &query, verb).await,
        None => None,
    };
    Some(SuggestedQuery { query, command })
}

async fn run_on(inner: &Inner, query: &str, verb: Verb) -> Option<SuggestedCommand> {
    let reader = inner.wiring.database.read().await.ok()?;
    let parsed = postio_search::parse(query, jiff::ZonedDateTime::now().date());
    let found = postio_index::search(
        &reader,
        &postio_index::SearchRequest {
            mailboxes: None,
            account: AccountScope::Unified,
            query: &parsed,
            scope: Scope::default(),
            limit: most_run_at_once() + 1,
            order: ResultOrder::Newest,
        },
        jiff::Timestamp::now(),
    )
    .await
    .ok()?;
    let messages: Vec<MessageId> = found.hits.iter().map(|hit| hit.message_id).collect();
    if messages.is_empty() || messages.len() > most_run_at_once() as usize {
        return None;
    }
    let verb = match verb {
        Verb::Archive => CommandVerb::Archive,
        Verb::Delete => CommandVerb::Delete,
        Verb::MarkRead => CommandVerb::MarkRead,
        Verb::MarkUnread => CommandVerb::MarkUnread,
        Verb::Flag => CommandVerb::Flag,
    };
    Some(SuggestedCommand { verb, messages })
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
