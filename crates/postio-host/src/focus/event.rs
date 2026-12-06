use postio_client::protocol::EventProposal;
use postio_model::MessageId;
use postio_model::listing::StoreError;

use crate::Inner;

pub(crate) async fn from_prose(
    inner: &Inner,
    message: MessageId,
) -> Result<Option<EventProposal>, StoreError> {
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
        .and_then(|models| models.client(&config, postio_config::ModelFeature::EventFromProse))
    else {
        return Ok(None);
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
    let sent = row
        .date
        .unwrap_or(row.received_at)
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .date();
    let asked = tokio::task::spawn_blocking(move || {
        let own = postio_body::own_text(&postio_model::MessageBody {
            text: body.text,
            html: body.html,
        });
        postio_ai::EventFromProse::new(client)
            .propose(&own, sent)
            .map(|found| {
                found.map(|event| EventProposal {
                    quote: own[event.span.clone()].to_owned(),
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
