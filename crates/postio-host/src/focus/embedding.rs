use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use postio_ai::Embedder;
use postio_config::FocusConfig;
use postio_model::embedding::EmbeddingProgress;
use postio_model::listing::StoreError;
use postio_model::{AccountId, MessageBody, MessageId};
use postio_storage::repository::{AccountRepository, EmbeddingRepository, MessageRepository};
use postio_storage::{Store, WritePriority};

use super::model::Models;
use crate::Inner;

const BATCH: u32 = 16;

const BREATHER: Duration = Duration::from_millis(20);

const INPUT_CHARS: usize = 2000;

pub(crate) fn embed_in_background(
    inner: &Arc<Inner>,
    models: &Arc<Models>,
    config: &FocusConfig,
    busy: &Arc<AtomicBool>,
) {
    if busy.swap(true, Ordering::AcqRel) {
        return;
    }
    let (inner, models, config, busy) = (
        Arc::clone(inner),
        Arc::clone(models),
        config.clone(),
        Arc::clone(busy),
    );
    inner.runtime().clone().spawn(async move {
        match embed_owed(&inner.wiring.database, &models, &config).await {
            Ok(0) => {}
            Ok(written) => tracing::debug!(written, "Focus embedded messages"),
            Err(error) => {
                tracing::warn!(%error, "Focus could not embed messages: {error}");
            }
        }
        busy.store(false, Ordering::Release);
    });
}

async fn embed_owed(
    database: &Store,
    models: &Models,
    config: &FocusConfig,
) -> Result<usize, postio_storage::Error> {
    let wanted = config.embedding().map(|(_, model)| model.to_owned());
    let stale = {
        let reader = database.read().await?;
        EmbeddingRepository::new(&reader)
            .any_not_of(wanted.as_deref())
            .await?
    };
    if stale {
        let connection = database.connect_background().await?;
        let _permit = connection
            .write_gate()
            .acquire(WritePriority::Background)
            .await;
        let store = EmbeddingRepository::new(&connection);
        let gone = match &wanted {
            Some(model) => store.delete_not_of(model).await?,
            None => store.delete_all().await?,
        };
        tracing::debug!(gone, "Focus deleted embeddings");
    }
    let Some(embedder) = models.embedder(config) else {
        return Ok(0);
    };
    let mut written = 0;
    let accounts = {
        let reader = database.read().await?;
        AccountRepository::new(&reader).list().await?
    };
    for account in accounts {
        loop {
            let owed = {
                let reader = database.read().await?;
                EmbeddingRepository::new(&reader)
                    .unembedded(account.id, BATCH)
                    .await?
            };
            if owed.is_empty() {
                break;
            }
            for message in owed {
                super::yield_to_reads(database).await;
                if !embed_one(database, &embedder, account.id, message).await? {
                    return Ok(written);
                }
                written += 1;
                tokio::time::sleep(BREATHER).await;
            }
        }
    }
    Ok(written)
}

async fn embed_one(
    database: &Store,
    embedder: &Arc<dyn Embedder>,
    account: AccountId,
    message: MessageId,
) -> Result<bool, postio_storage::Error> {
    let text = {
        let reader = database.read().await?;
        let messages = MessageRepository::new(&reader);
        let subject = messages
            .get(message)
            .await?
            .and_then(|row| row.subject)
            .unwrap_or_default();
        let own = match messages.body(message).await? {
            Some(body) => {
                let body = MessageBody {
                    text: body.text,
                    html: body.html,
                };
                tokio::task::spawn_blocking(move || postio_body::own_text(&body))
                    .await
                    .unwrap_or_default()
            }
            None => String::new(),
        };
        input_of(&subject, &own)
    };
    let embedder = Arc::clone(embedder);
    let embedded = tokio::task::spawn_blocking(move || embedder.embed(&text, Some(account)))
        .await
        .ok()
        .and_then(Result::ok);
    let Some(embedded) = embedded else {
        return Ok(false);
    };
    let connection = database.connect_background().await?;
    let _permit = connection
        .write_gate()
        .acquire(WritePriority::Background)
        .await;
    EmbeddingRepository::new(&connection)
        .store(message, &embedded.model, &embedded.vector)
        .await?;
    Ok(true)
}

fn input_of(subject: &str, own: &str) -> String {
    let text = format!("{}\n{}", subject.trim(), own.trim());
    let text = text.trim();
    if text.is_empty() {
        return "(empty message)".to_owned();
    }
    text.chars().take(INPUT_CHARS).collect()
}

pub(crate) async fn progress(inner: &Inner) -> Result<EmbeddingProgress, StoreError> {
    let reader = inner.wiring.database.read().await?;
    let accounts = AccountRepository::new(&reader).list().await?;
    let store = EmbeddingRepository::new(&reader);
    let mut sum = EmbeddingProgress {
        embedded: 0,
        total: 0,
    };
    for account in accounts {
        let one = store.progress(account.id).await?;
        sum.embedded += one.embedded;
        sum.total += one.total;
    }
    Ok(sum)
}

const EARLIER: u32 = 5;

pub(crate) async fn earlier_about(
    inner: &Inner,
    message: MessageId,
) -> Result<Vec<MessageId>, StoreError> {
    let model = {
        let focus = inner.focus.lock().expect("never poisoned");
        let Some(focus) = focus.as_ref() else {
            return Ok(Vec::new());
        };
        let config = focus.config.read().expect("never poisoned");
        config.embedding().map(|(_, model)| model.to_owned())
    };
    let Some(model) = model else {
        return Ok(Vec::new());
    };
    let reader = inner.wiring.database.read().await?;
    let store = EmbeddingRepository::new(&reader);
    if !store.holds_at_most(&model, postio_index::SCAN_CAP).await? {
        return Ok(Vec::new());
    }
    Ok(store.nearest_threads(message, EARLIER).await?)
}

#[derive(Debug, Clone)]
pub(crate) struct Meaning {
    pub vector: Vec<f32>,
    pub model: String,
}

#[derive(Debug, Default)]
pub(crate) struct QueryVectors {
    known: std::sync::Mutex<std::collections::HashMap<(String, String), Meaning>>,
    asking: std::sync::Mutex<std::collections::HashSet<(String, String)>>,
}

const REMEMBERED: usize = 64;

pub(crate) fn meaning_of(inner: &Inner, query: &postio_search::ParsedQuery) -> Option<Meaning> {
    let text = query
        .searchable_terms()
        .filter(|term| !term.negated)
        .map(|term| term.value.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    if text.is_empty() {
        return None;
    }
    let (config, models, meanings) = {
        let focus = inner.focus.lock().expect("never poisoned");
        let focus = focus.as_ref()?;
        let config = focus.config.read().expect("never poisoned").clone();
        (
            config,
            Arc::clone(&focus.models),
            Arc::clone(&focus.meanings),
        )
    };
    let (_, model) = config.embedding()?;
    let key = (model.to_owned(), text.clone());
    if let Some(known) = meanings.known.lock().expect("never poisoned").get(&key) {
        return Some(known.clone());
    }
    if !meanings
        .asking
        .lock()
        .expect("never poisoned")
        .insert(key.clone())
    {
        return None;
    }
    let embedder = models.embedder(&config)?;
    let (hub, input) = (inner.hub.clone(), query.input().to_owned());
    inner.runtime().clone().spawn(async move {
        let asked = text.clone();
        let answered = tokio::task::spawn_blocking(move || embedder.embed(&asked, None))
            .await
            .ok()
            .and_then(Result::ok);
        meanings.asking.lock().expect("never poisoned").remove(&key);
        let Some(embedded) = answered else {
            return;
        };
        {
            let mut known = meanings.known.lock().expect("never poisoned");
            if known.len() >= REMEMBERED {
                known.clear();
            }
            known.insert(
                key,
                Meaning {
                    vector: embedded.vector,
                    model: embedded.model,
                },
            );
        }
        hub.emit(postio_core::Event::SearchRefined { query: input });
    });
    None
}
