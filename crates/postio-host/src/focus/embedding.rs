use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use postio_ai::Embedder;
use postio_config::FocusConfig;
use postio_model::embedding::EmbeddingProgress;
use postio_model::listing::StoreError;
use postio_model::{AccountId, MessageBody, MessageId};
use postio_storage::repository::{AccountRepository, EmbeddingRepository, Kept, MessageRepository};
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
    let embedder = models.embedder(config);
    let kept = kept_of(config, embedder.as_deref());
    let stale = {
        let reader = database.read().await?;
        EmbeddingRepository::new(&reader)
            .any_stale(kept.as_ref().map(Owned::borrow))
            .await?
    };
    if stale {
        let connection = database.connect_background().await?;
        let _permit = connection
            .write_gate()
            .acquire(WritePriority::Background)
            .await;
        let gone = EmbeddingRepository::new(&connection)
            .delete_stale(kept.as_ref().map(Owned::borrow))
            .await?;
        tracing::debug!(gone, "Focus deleted embeddings");
    }
    let (Some(embedder), Some(kept)) = (embedder, kept) else {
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
                match embed_one(database, &embedder, &kept, account.id, message).await? {
                    Outcome::Stored => written += 1,
                    Outcome::Skipped => {}
                    Outcome::Down => return Ok(written),
                }
                tokio::time::sleep(BREATHER).await;
            }
        }
    }
    Ok(written)
}

enum Outcome {
    Stored,
    Skipped,
    Down,
}

enum Owned {
    Model(String),
    Family(String),
}

impl Owned {
    fn borrow(&self) -> Kept<'_> {
        match self {
            Owned::Model(model) => Kept::Model(model),
            Owned::Family(family) => Kept::Family(family),
        }
    }
}

fn kept_of(config: &FocusConfig, embedder: Option<&dyn Embedder>) -> Option<Owned> {
    let embedder = embedder?;
    match embedder.family() {
        Some(family) => Some(Owned::Family(family)),
        None => config
            .embedding()
            .map(|(_, model)| Owned::Model(model.to_owned())),
    }
}

async fn embed_one(
    database: &Store,
    embedder: &Arc<dyn Embedder>,
    kept: &Owned,
    account: AccountId,
    message: MessageId,
) -> Result<Outcome, postio_storage::Error> {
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
        .unwrap_or(Err(postio_ai::AiError::Down));
    let connection = database.connect_background().await?;
    let _permit = connection
        .write_gate()
        .acquire(WritePriority::Background)
        .await;
    let store = EmbeddingRepository::new(&connection);
    match embedded {
        Ok(embedded) => {
            store
                .store(message, &embedded.model, &embedded.vector)
                .await?;
            Ok(Outcome::Stored)
        }
        Err(postio_ai::AiError::Declined) => {
            store.store_skipped(message, kept.borrow()).await?;
            Ok(Outcome::Skipped)
        }
        Err(_) => Ok(Outcome::Down),
    }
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
    let switched_on = {
        let focus = inner.focus.lock().expect("never poisoned");
        let Some(focus) = focus.as_ref() else {
            return Ok(Vec::new());
        };
        let config = focus.config.read().expect("never poisoned");
        config.embedding_source().is_some()
    };
    if !switched_on {
        return Ok(Vec::new());
    }
    let reader = inner.wiring.database.read().await?;
    let store = EmbeddingRepository::new(&reader);
    let Some(model) = store.model_of(message).await? else {
        return Ok(Vec::new());
    };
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
    let model = match config.embedding_source()? {
        postio_config::ModelSource::Runtime { model, .. } => model.to_owned(),
        postio_config::ModelSource::System => "system".to_owned(),
    };
    let key = (model, text.clone());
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
