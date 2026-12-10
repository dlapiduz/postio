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
    use postio_storage::repository::{MessageRepository, TodayCacheRepository};
    use std::collections::HashMap;

    let end = now + jiff::SignedDuration::from_hours(24 * COMING_DAYS);
    let zone = jiff::tz::TimeZone::system();
    let reference = now.to_zoned_datetime(zone.clone()).date();

    let (candidates, held) = {
        let reader = inner.wiring.database.read().await?;
        let messages = MessageRepository::new(&reader);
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
                let invited = row
                    .attachments
                    .iter()
                    .any(|part| part.mime_type.eq_ignore_ascii_case("text/calendar"));
                if invited {
                    continue;
                }
                let from = row
                    .from
                    .first()
                    .map(|from| from.address.clone())
                    .unwrap_or_default();
                let subject = row.subject.clone().unwrap_or_default();
                if postio_classify::Coming::shipped().is_candidate(&subject, &from) {
                    candidates.push((id, subject, from));
                }
            }
        }
        candidates.truncate(CANDIDATES_READ);
        let held = postio_storage::repository::CalendarRepository::new(&reader)
            .agenda(postio_model::calendar::AgendaAnchor::From(now), 200)
            .await?;
        (candidates, held)
    };

    // Pure rule-based extraction runs for every candidate first, so flights, hotel check-ins, and
    // dated bookings appear in Today even without a local model.
    let mut results: HashMap<MessageId, ComingUp> = HashMap::new();
    if !candidates.is_empty() {
        let reader = inner.wiring.database.read().await?;
        let messages = MessageRepository::new(&reader);
        for (id, subject, from) in &candidates {
            let body = messages.body(*id).await?;
            let text = body
                .as_ref()
                .and_then(|stored| stored.text.as_deref())
                .unwrap_or_default();
            if let Some(reading) =
                postio_classify::Coming::shipped().read(subject, text, from, reference)
                && let Ok(start) = reading
                    .day
                    .at(reading.start.hour(), reading.start.minute(), 0, 0)
                    .to_zoned_datetime(zone.clone())
            {
                results.insert(
                    *id,
                    ComingUp {
                        message: *id,
                        kind: reading.kind,
                        title: reading.title,
                        start: start.timestamp(),
                        place: reading.place,
                        detail: reading.detail,
                    },
                );
            }
        }
    }

    let config = inner.wiring.focus.config();
    let models = inner
        .focus
        .lock()
        .expect("never poisoned")
        .as_ref()
        .map(|focus| Arc::clone(&focus.models));
    let name = config
        .as_ref()
        .and_then(|config| config.model_for(ModelFeature::EventFromProse))
        .map(|source| match source {
            postio_config::ModelSource::Runtime { model, .. } => model.to_owned(),
            postio_config::ModelSource::System => postio_config::model::SYSTEM.to_owned(),
        });

    let remaining_ids: Vec<MessageId> = candidates
        .iter()
        .map(|(id, _, _)| *id)
        .filter(|id| !results.contains_key(id))
        .collect();

    if let (Some(name), Some(config), Some(models)) = (name, config.as_ref(), models) {
        if !remaining_ids.is_empty() {
            let cached = {
                let reader = inner.wiring.database.read().await?;
                TodayCacheRepository::new(&reader)
                    .coming_cached(&remaining_ids, &name)
                    .await?
            };
            let mut cache: HashMap<MessageId, Option<ComingUp>> = cached.into_iter().collect();
            let missing: Vec<MessageId> = remaining_ids
                .iter()
                .copied()
                .filter(|message| !cache.contains_key(message))
                .collect();
            if !missing.is_empty()
                && let Some(client) = models.client(config, ModelFeature::EventFromProse)
            {
                for message in missing {
                    let (row, body) = {
                        let reader = inner.wiring.database.read().await?;
                        let messages = MessageRepository::new(&reader);
                        let Some(row) = messages.get(message).await? else {
                            continue;
                        };
                        (row, messages.body(message).await?)
                    };
                    let Some(body) = body else { continue };
                    let sent = row
                        .date
                        .unwrap_or(row.received_at)
                        .to_zoned_datetime(zone.clone())
                        .date();
                    let client = Arc::clone(&client);
                    let asked = tokio::task::spawn_blocking(move || {
                        let text = postio_body::own_text(&postio_model::MessageBody {
                            text: body.text,
                            html: body.html,
                        });
                        postio_ai::EventFromProse::new(client).propose(&text, sent)
                    })
                    .await;
                    match asked {
                        Ok(Ok(Some(event))) => {
                            if let Ok(start) = event
                                .day
                                .at(event.start.hour(), event.start.minute(), 0, 0)
                                .to_zoned_datetime(zone.clone())
                            {
                                let item = ComingUp {
                                    message,
                                    kind: postio_model::today::ComingKind::Event,
                                    title: event.title,
                                    start: start.timestamp(),
                                    place: event.location,
                                    detail: String::new(),
                                };
                                let writer = inner.wiring.database.connect_background().await?;
                                let _permit = writer
                                    .write_gate()
                                    .acquire(postio_storage::WritePriority::Background)
                                    .await;
                                TodayCacheRepository::new(&writer)
                                    .record_coming(message, &name, &item)
                                    .await?;
                                cache.insert(message, Some(item));
                            } else {
                                record_no_coming(inner, message, &name).await?;
                                cache.insert(message, None);
                            }
                        }
                        Ok(Ok(None))
                        | Ok(Err(
                            postio_ai::AiError::Malformed(_) | postio_ai::AiError::Declined,
                        )) => {
                            record_no_coming(inner, message, &name).await?;
                            cache.insert(message, None);
                        }
                        Ok(Err(postio_ai::AiError::Down | postio_ai::AiError::Status(_)))
                        | Err(_) => {}
                    }
                }
            }
            for message in remaining_ids {
                if let Some(Some(item)) = cache.remove(&message) {
                    results.insert(message, item);
                }
            }
        }
    } else {
        let has_any = {
            let reader = inner.wiring.database.read().await?;
            TodayCacheRepository::new(&reader).any_coming().await?
        };
        if has_any {
            let writer = inner.wiring.database.connect_background().await?;
            let _permit = writer
                .write_gate()
                .acquire(postio_storage::WritePriority::Background)
                .await;
            TodayCacheRepository::new(&writer).forget_coming().await?;
        }
    }

    let mut found = Vec::new();
    for (message, _, _) in candidates {
        let Some(item) = results.remove(&message) else {
            continue;
        };
        let already = held.iter().any(|entry| {
            entry.start == item.start && entry.title.eq_ignore_ascii_case(&item.title)
        });
        if item.start >= now && item.start < end && !already {
            found.push(item);
        }
    }
    found.sort_by_key(|item| (item.start, item.message));
    Ok(found)
}

async fn record_no_coming(
    inner: &Inner,
    message: MessageId,
    model: &str,
) -> Result<(), StoreError> {
    let writer = inner.wiring.database.connect_background().await?;
    let _permit = writer
        .write_gate()
        .acquire(postio_storage::WritePriority::Background)
        .await;
    postio_storage::repository::TodayCacheRepository::new(&writer)
        .record_no_coming(message, model)
        .await?;
    Ok(())
}
