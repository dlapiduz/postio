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
) -> Result<Option<Vec<Vec<String>>>, StoreError> {
    let Some(config) = inner.wiring.focus.config() else {
        return Ok(None);
    };
    let models = inner
        .focus
        .lock()
        .expect("never poisoned")
        .as_ref()
        .map(|focus| std::sync::Arc::clone(&focus.models));
    let (Some(client), short) = (
        models.as_ref().and_then(|models| {
            models.client(&config, postio_config::ModelFeature::ReplySuggestion)
        }),
        models
            .as_ref()
            .and_then(|models| models.client(&config, postio_config::ModelFeature::ShortReplies)),
    ) else {
        return Ok(None);
    };
    let (account, writer, bodies, asked) = {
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
        let mut asked = String::new();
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
            if id == message {
                asked = format!("{from}: {text}");
            }
            bodies.push(format!("{from}:\n{text}"));
        }
        let writer = AccountRepository::new(&reader)
            .get(row.account_id)
            .await?
            .map(|account| account.display_name)
            .unwrap_or_default();
        (row.account_id, writer, bodies.join("\n\n---\n\n"), asked)
    };
    let suggested = tokio::task::spawn_blocking(move || {
        if let Some(short) = short {
            let offered = postio_ai::ShortReplies::new(short).offer(&postio_ai::Message {
                account,
                writer: &writer,
                text: &asked,
            })?;
            if let Some(replies) = offered {
                return Ok(Some(replies.into_iter().map(|reply| vec![reply]).collect()));
            }
        }
        postio_ai::ReplySuggester::new(client)
            .suggest(&postio_ai::Thread {
                account,
                writer: &writer,
                messages: &bodies,
                draft: &draft,
            })
            .map(|found| found.map(|paragraphs| vec![paragraphs]))
    })
    .await
    .unwrap_or(Err(postio_ai::AiError::Down));
    suggested.map_err(|error| StoreError::new(error.to_string()))
}

pub(crate) async fn rewrite(
    inner: &Inner,
    style: postio_ui::compose::RewriteStyle,
    text: String,
) -> Result<Option<String>, StoreError> {
    use postio_ui::compose::RewriteStyle as Wanted;
    let Some(config) = inner.wiring.focus.config() else {
        return Ok(None);
    };
    let models = inner
        .focus
        .lock()
        .expect("never poisoned")
        .as_ref()
        .map(|focus| std::sync::Arc::clone(&focus.models));
    let Some(client) =
        models.and_then(|models| models.client(&config, postio_config::ModelFeature::Rewrite))
    else {
        return Ok(None);
    };
    let style = match style {
        Wanted::Shorter => postio_ai::Style::Shorter,
        Wanted::Friendlier => postio_ai::Style::Friendlier,
        Wanted::MoreFormal => postio_ai::Style::MoreFormal,
        Wanted::Grammar => postio_ai::Style::Grammar,
    };
    let rewritten = tokio::task::spawn_blocking(move || {
        postio_ai::Rewriter::new(client).rewrite(&postio_ai::Rewrite {
            account: None,
            style,
            text: &text,
        })
    })
    .await
    .unwrap_or(Err(postio_ai::AiError::Down));
    rewritten.map_err(|error| StoreError::new(error.to_string()))
}
