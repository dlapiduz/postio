use std::sync::Arc;

use postio_ai::Model;
use postio_client::protocol::{ContactProposal, EventProposal};
use postio_config::ModelFeature;
use postio_model::MessageId;
use postio_model::listing::StoreError;
use postio_model::today::ComingUp;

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

pub(crate) const COMING_DAYS: i64 = 7;
const CANDIDATES_READ: usize = 10;
const INBOX_WINDOW: u32 = 50;

pub(crate) async fn coming_up(
    inner: &Inner,
    now: jiff::Timestamp,
) -> Result<Vec<ComingUp>, StoreError> {
    let end = now + jiff::SignedDuration::from_hours(24 * COMING_DAYS);
    let zone = jiff::tz::TimeZone::system();
    let (candidates, held) = {
        let reader = inner.wiring.database.read().await?;
        let messages = postio_storage::repository::MessageRepository::new(&reader);
        let inboxes = postio_storage::repository::ThreadRepository::new(&reader)
            .unified_inboxes()
            .await?;
        let mut candidates = Vec::new();
        for (_, inbox) in inboxes {
            for (id, _) in messages
                .focus_inbox_window(inbox, None, INBOX_WINDOW)
                .await?
            {
                let Some(row) = messages.get(id).await? else {
                    continue;
                };
                let from = row.from.first().map(|from| from.address.as_str());
                if postio_classify::Coming::shipped().is_candidate(
                    row.subject.as_deref().unwrap_or_default(),
                    from.unwrap_or_default(),
                ) {
                    candidates.push(id);
                }
            }
        }
        candidates.truncate(CANDIDATES_READ);
        let held = postio_storage::repository::CalendarRepository::new(&reader)
            .agenda(postio_model::calendar::AgendaAnchor::From(now), 200)
            .await?;
        (candidates, held)
    };
    let mut found = Vec::new();
    for message in candidates {
        let Some(event) = from_prose(inner, message).await? else {
            continue;
        };
        let Ok(start) = event
            .day
            .at(event.start.hour(), event.start.minute(), 0, 0)
            .to_zoned_datetime(zone.clone())
        else {
            continue;
        };
        let start = start.timestamp();
        let already = held
            .iter()
            .any(|entry| entry.start == start && entry.title.eq_ignore_ascii_case(&event.title));
        if start >= now && start < end && !already {
            found.push(ComingUp {
                message,
                title: event.title,
                start,
                place: event.location,
            });
        }
    }
    found.sort_by_key(|item| (item.start, item.message));
    Ok(found)
}
