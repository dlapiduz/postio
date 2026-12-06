use std::sync::Arc;

use postio_ai::{AiError, ThreadSource, ThreadSummariser};
use postio_client::protocol::{ThreadSummaryReply, ThreadSummarySource};
use postio_config::{ModelFeature, ModelSource};
use postio_model::listing::StoreError;
use postio_model::summary::ThreadSynopsis;
use postio_model::{MessageBody, MessageId};
use postio_storage::repository::{
    AccountRepository, MessageRepository, ThreadOrder, ThreadRepository, ThreadSummaryRepository,
};
use postio_storage::{Connection, WritePriority};

use crate::Inner;

const APPLE: &str = "Apple Intelligence";

pub(super) struct Read {
    pub(super) message: MessageId,
    pub(super) account: postio_model::AccountId,
    pub(super) sender: String,
    pub(super) sent: Option<jiff::Timestamp>,
    pub(super) text: String,
    pub(super) from_me: bool,
}

pub(crate) async fn thread_summary(
    inner: &Inner,
    message: MessageId,
) -> Result<ThreadSummaryReply, StoreError> {
    let Some(config) = inner.wiring.focus.config() else {
        return Ok(ThreadSummaryReply::Off);
    };
    let models = inner
        .focus
        .lock()
        .expect("never poisoned")
        .as_ref()
        .map(|focus| Arc::clone(&focus.models));
    let Some(models) = models else {
        return Ok(ThreadSummaryReply::Off);
    };
    let (thread, reads) = {
        let reader = inner.wiring.database.read().await?;
        let Some(row) = MessageRepository::new(&reader).get(message).await? else {
            return Ok(ThreadSummaryReply::Off);
        };
        let Some(account) = AccountRepository::new(&reader).get(row.account_id).await? else {
            return Ok(ThreadSummaryReply::Off);
        };
        let mut addresses = vec![account.address.address.to_lowercase()];
        addresses.extend(
            account
                .identities
                .iter()
                .map(|identity| identity.address.address.to_lowercase()),
        );
        if config
            .model_for_account(ModelFeature::ThreadSummary, &account.address.address)
            .is_none()
        {
            return Ok(ThreadSummaryReply::Off);
        }
        let ids: Vec<MessageId> = match row.thread_id {
            Some(thread) => ThreadRepository::new(&reader)
                .messages(thread, ThreadOrder::Oldest)
                .await?
                .into_iter()
                .filter(|listed| !listed.is_draft())
                .map(|listed| listed.id)
                .collect(),
            None => vec![message],
        };
        (row.thread_id, read_all(&reader, &ids, &addresses).await?)
    };
    let Some(client) = models.client(&config, ModelFeature::ThreadSummary) else {
        return Ok(ThreadSummaryReply::Off);
    };
    let (model, at) = match config.model_for(ModelFeature::ThreadSummary) {
        Some(ModelSource::Runtime { endpoint, model }) => {
            (model.to_owned(), endpoint.authority().to_owned())
        }
        _ => (APPLE.to_owned(), "this Mac".to_owned()),
    };
    let Some(newest) = reads.last().map(|read| read.message) else {
        return Ok(ThreadSummaryReply::Nothing { model });
    };
    if let Some(thread) = thread
        && let Some(kept) = kept(inner, thread, newest, &model, &reads).await?
    {
        return Ok(ThreadSummaryReply::Written {
            synopsis: kept,
            model,
            sources: sources_of(&reads),
        });
    }
    let summariser = ThreadSummariser::new(client);
    let sources = sources_of(&reads);
    let answered = tokio::task::spawn_blocking(move || {
        let borrowed: Vec<ThreadSource<'_>> = reads
            .iter()
            .map(|read| ThreadSource {
                message: read.message,
                account: read.account,
                sender: &read.sender,
                sent: read.sent,
                text: &read.text,
                from_me: read.from_me,
            })
            .collect();
        summariser.summarise(&borrowed)
    })
    .await
    .unwrap_or(Err(AiError::Down));
    let synopsis = match answered {
        Ok(synopsis) if !synopsis.is_empty() => synopsis,
        Ok(_) | Err(AiError::Malformed(_) | AiError::Declined) => {
            return Ok(ThreadSummaryReply::Nothing { model });
        }
        Err(AiError::Down | AiError::Status(_)) => {
            return Ok(ThreadSummaryReply::NotAnswering { at });
        }
    };
    if let Some(thread) = thread {
        let connection = inner.wiring.database.connect().await?;
        let _permit = connection
            .write_gate()
            .acquire(WritePriority::Interactive)
            .await;
        let json = serde_json::to_string(&synopsis).unwrap_or_else(|_| "{}".to_owned());
        ThreadSummaryRepository::new(&connection)
            .set(thread, newest, &model, &json, jiff::Timestamp::now())
            .await?;
    }
    tracing::debug!(
        statements = synopsis.statements.len(),
        used = synopsis.used,
        "Focus wrote a thread summary"
    );
    Ok(ThreadSummaryReply::Written {
        synopsis,
        model,
        sources,
    })
}

fn sources_of(reads: &[Read]) -> Vec<ThreadSummarySource> {
    reads
        .iter()
        .map(|read| ThreadSummarySource {
            message: read.message,
            sender: read.sender.clone(),
            sent: read.sent,
        })
        .collect()
}

async fn kept(
    inner: &Inner,
    thread: postio_model::ThreadId,
    newest: MessageId,
    model: &str,
    reads: &[Read],
) -> Result<Option<ThreadSynopsis>, StoreError> {
    let reader = inner.wiring.database.read().await?;
    let Some(stored) = ThreadSummaryRepository::new(&reader).get(thread).await? else {
        return Ok(None);
    };
    if stored.newest != newest || stored.model != model {
        return Ok(None);
    }
    let Ok(mut synopsis) = serde_json::from_str::<ThreadSynopsis>(&stored.statements) else {
        return Ok(None);
    };
    synopsis.statements.retain(|statement| {
        reads
            .iter()
            .find(|read| read.message == statement.reference.message)
            .is_some_and(|read| {
                postio_ai::resolve(&statement.reference.excerpt, &read.text).as_deref()
                    == Some(statement.reference.excerpt.as_str())
            })
    });
    Ok((!synopsis.is_empty()).then_some(synopsis))
}

pub(super) async fn read_all(
    connection: &Connection,
    ids: &[MessageId],
    mine: &[String],
) -> Result<Vec<Read>, StoreError> {
    let messages = MessageRepository::new(connection);
    let mut reads = Vec::new();
    for id in ids.iter().rev().take(postio_ai::MAX_SOURCES).rev() {
        let Some(row) = messages.get(*id).await? else {
            continue;
        };
        let Some(body) = messages.body(*id).await? else {
            continue;
        };
        let body = MessageBody {
            text: body.text,
            html: body.html,
        };
        let text = tokio::task::spawn_blocking(move || postio_body::own_text(&body))
            .await
            .unwrap_or_default();
        if text.trim().is_empty() {
            continue;
        }
        let from = row.from.first();
        reads.push(Read {
            message: *id,
            account: row.account_id,
            sender: from
                .map(|from| from.name.clone().unwrap_or_else(|| from.address.clone()))
                .unwrap_or_default(),
            sent: row.date.or(Some(row.received_at)),
            text,
            from_me: from.is_some_and(|from| mine.contains(&from.address.to_lowercase())),
        });
    }
    Ok(reads)
}

pub(crate) fn last_model_input(inner: &Inner) -> Option<String> {
    let focus = inner.focus.lock().expect("never poisoned");
    focus.as_ref()?.models.last_sent()
}
