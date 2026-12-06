//! A suggested reply: the thread being answered and the draft so far go to the model; plain
//! paragraphs come back. Nothing here logs a word of either.
use postio_model::MessageId;
use postio_model::listing::StoreError;
use postio_storage::repository::{
    AccountRepository, MessageRepository, ThreadOrder, ThreadRepository,
};

use crate::Inner;

const NEWEST: usize = 6;

pub(crate) async fn suggest_reply(
    inner: &Inner,
    message: MessageId,
    draft: String,
) -> Result<Option<Vec<String>>, StoreError> {
    let Some(config) = inner.wiring.focus.config() else {
        return Ok(None);
    };
    let models = inner
        .focus
        .lock()
        .expect("never poisoned")
        .as_ref()
        .map(|focus| std::sync::Arc::clone(&focus.models));
    let Some(client) = models
        .and_then(|models| models.client(&config, postio_config::ModelFeature::ReplySuggestion))
    else {
        return Ok(None);
    };
    let (account, writer, bodies) = {
        let reader = inner.wiring.database.read().await?;
        let messages = MessageRepository::new(&reader);
        let Some(row) = messages.get(message).await? else {
            return Ok(None);
        };
        let ids = match row.thread_id {
            Some(thread) => ThreadRepository::new(&reader)
                .messages(thread, ThreadOrder::Oldest)
                .await?
                .into_iter()
                .filter(|member| member.send_state.is_none())
                .map(|member| member.id)
                .collect(),
            None => vec![message],
        };
        let skipped = ids.len().saturating_sub(NEWEST);
        let mut bodies = Vec::new();
        for id in ids.into_iter().skip(skipped) {
            let Some(row) = messages.get(id).await? else {
                continue;
            };
            let text = match messages.body(id).await? {
                Some(body) => {
                    let body = postio_model::MessageBody {
                        text: body.text,
                        html: body.html,
                    };
                    tokio::task::spawn_blocking(move || postio_body::own_text(&body))
                        .await
                        .unwrap_or_default()
                }
                None => String::new(),
            };
            let from = row
                .from
                .first()
                .map(|from| from.name.clone().unwrap_or_else(|| from.address.clone()))
                .unwrap_or_default();
            bodies.push(format!("{from}:\n{text}"));
        }
        let writer = AccountRepository::new(&reader)
            .get(row.account_id)
            .await?
            .map(|account| account.display_name)
            .unwrap_or_default();
        (row.account_id, writer, bodies.join("\n\n---\n\n"))
    };
    let suggested = tokio::task::spawn_blocking(move || {
        postio_ai::ReplySuggester::new(client).suggest(&postio_ai::Thread {
            account,
            writer: &writer,
            messages: &bodies,
            draft: &draft,
        })
    })
    .await
    .unwrap_or(Err(postio_ai::AiError::Down));
    suggested.map_err(|error| StoreError::new(error.to_string()))
}
