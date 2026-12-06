use std::sync::Arc;

use postio_ai::Model;
use postio_client::protocol::{ContactProposal, EventProposal};
use postio_config::ModelFeature;
use postio_model::MessageId;
use postio_model::listing::StoreError;

use crate::Inner;

struct Prose {
    client: Arc<dyn Model>,
    text: String,
    sent: jiff::civil::Date,
    sender: Option<String>,
}

async fn prose(
    inner: &Inner,
    message: MessageId,
    feature: ModelFeature,
    own_words_only: bool,
) -> Result<Option<Prose>, StoreError> {
    let no_model = || StoreError::new(postio_ui::offer::NEEDS_A_MODEL);
    let Some(config) = inner.wiring.focus.config() else {
        return Err(no_model());
    };
    let models = inner
        .focus
        .lock()
        .expect("never poisoned")
        .as_ref()
        .map(|focus| Arc::clone(&focus.models));
    let Some(client) = models.and_then(|models| models.client(&config, feature)) else {
        return Err(no_model());
    };
    let (row, body) = {
        let reader = inner.wiring.database.read().await?;
        let messages = postio_storage::repository::MessageRepository::new(&reader);
        let Some(row) = messages.get(message).await? else {
            return Ok(None);
        };
        (row, messages.body(message).await?)
    };
    let Some(body) = body else {
        return Ok(None);
    };
    let invited = row
        .attachments
        .iter()
        .any(|part| part.mime_type.eq_ignore_ascii_case("text/calendar"));
    if invited && feature == ModelFeature::EventFromProse {
        return Ok(None);
    }
    let sender = row.from.first().map(|from| from.address.clone());
    let sent = row
        .date
        .unwrap_or(row.received_at)
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .date();
    let text = if own_words_only {
        tokio::task::spawn_blocking(move || {
            postio_body::own_text(&postio_model::MessageBody {
                text: body.text,
                html: body.html,
            })
        })
        .await
        .unwrap_or_default()
    } else {
        body.text.unwrap_or_default()
    };
    Ok(Some(Prose {
        client,
        text,
        sent,
        sender,
    }))
}

pub(crate) async fn from_prose(
    inner: &Inner,
    message: MessageId,
) -> Result<Option<EventProposal>, StoreError> {
    let Some(prose) = prose(inner, message, ModelFeature::EventFromProse, true).await? else {
        return Ok(None);
    };
    let asked = tokio::task::spawn_blocking(move || {
        postio_ai::EventFromProse::new(prose.client)
            .propose(&prose.text, prose.sent)
            .map(|found| {
                found.map(|event| EventProposal {
                    quote: prose.text[event.span.clone()].to_owned(),
                    title: event.title,
                    day: event.day,
                    start: event.start,
                    end: event.end,
                    location: event.location,
                })
            })
    })
    .await;
    Ok(asked.ok().and_then(Result::ok).flatten())
}

pub(crate) async fn contact_from_signature(
    inner: &Inner,
    message: MessageId,
) -> Result<Option<ContactProposal>, StoreError> {
    let Some(prose) = prose(inner, message, ModelFeature::ContactFromSignature, false).await?
    else {
        return Ok(None);
    };
    let Some(sender) = prose.sender.clone() else {
        return Ok(None);
    };
    let asked = tokio::task::spawn_blocking(move || {
        postio_ai::ContactFromSignature::new(prose.client)
            .propose(&prose.text)
            .map(|found| {
                found.map(|found| ContactProposal {
                    sender,
                    quotes: found
                        .spans
                        .iter()
                        .map(|span| prose.text[span.clone()].to_owned())
                        .collect(),
                    details: found.details,
                })
            })
    })
    .await;
    Ok(asked.ok().and_then(Result::ok).flatten())
}
