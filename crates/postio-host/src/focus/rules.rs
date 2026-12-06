//! Digest rules as the rule dialog changes them: preview, write to `config.toml`, remove and
//! release.
//! Nothing here logs a query or a name: they are the person's words.
use postio_client::protocol::{DigestPreview, DigestRuleDraft, RuleDay};
use postio_config::{DigestRule, Due};
use postio_core::Event;
use postio_model::listing::{Cadence, StoreError};
use postio_model::{AccountScope, MessageId};
use postio_search::ResultOrder;
use postio_search::facets::Scope;
use postio_storage::repository::{DigestRepository, ThreadRepository};

use crate::Inner;

const FIRST: usize = 4;

const DISTINCT_BOUND: u32 = 10_000;

/// A message two queries both match counts once: a several-query rule counts distinct messages, up
/// to [`DISTINCT_BOUND`] a query.
pub(crate) async fn preview(
    inner: &Inner,
    queries: &[String],
    since: jiff::Timestamp,
) -> Result<DigestPreview, StoreError> {
    let reader = inner.wiring.database.read().await?;
    let today = jiff::ZonedDateTime::now().date();
    let window = since.strftime("%Y-%m-%d");
    let mut count = 0u64;
    let mut distinct: std::collections::HashSet<MessageId> = std::collections::HashSet::new();
    let several = queries.len() > 1;
    let mut newest: Vec<(jiff::Timestamp, MessageId)> = Vec::new();
    for query in queries {
        let parsed = postio_search::parse(&format!("{query} after:{window}"), today);
        let found = postio_index::search(
            &reader,
            &postio_index::SearchRequest {
                mailboxes: None,
                account: AccountScope::Unified,
                query: &parsed,
                scope: Scope::default(),
                limit: if several {
                    DISTINCT_BOUND
                } else {
                    FIRST as u32
                },
                order: ResultOrder::Newest,
            },
            jiff::Timestamp::now(),
        )
        .await
        .map_err(|_| StoreError::new("Postio could not run that rule over your mail"))?;
        count = count.saturating_add(found.total_hits);
        distinct.extend(found.hits.iter().map(|hit| hit.message_id));
        newest.extend(
            found
                .hits
                .iter()
                .map(|hit| (hit.received_at, hit.message_id)),
        );
    }
    newest.sort_by(|a, b| b.cmp(a));
    let mut ids: Vec<MessageId> = Vec::with_capacity(FIRST);
    for (_, id) in newest {
        if !ids.contains(&id) && ids.len() < FIRST {
            ids.push(id);
        }
    }
    let first = inner.wiring.store.message_rows(ids).await?;
    if several {
        count = distinct.len() as u64;
    }
    Ok(DigestPreview {
        count: u32::try_from(count).unwrap_or(u32::MAX),
        first,
    })
}

/// Refused, with a sentence for the dialog, when the rule would not apply.
pub(crate) async fn save(
    inner: &Inner,
    replacing: Option<String>,
    draft: DigestRuleDraft,
) -> Result<(), StoreError> {
    let due = due_of(&draft)?;
    let rule = DigestRule::from_due(draft.name.trim(), draft.queries, due);
    if rule.name.is_empty() {
        return Err(StoreError::new("A digest rule needs a name"));
    }
    if rule.queries.is_empty() {
        return Err(StoreError::new(
            "A digest rule needs a sender or a query to hold",
        ));
    }
    let today = jiff::ZonedDateTime::now().date();
    if !postio_ui::digest::unreadable_queries(&rule, today).is_empty() {
        return Err(StoreError::new(
            "Postio cannot read one of that rule's queries",
        ));
    }
    // A rule holds mail as it is filed, before its body is here, so a query beyond what is known
    // then would hold nothing: refuse it.
    if rule.queries.iter().any(|query| {
        postio_search::matcher::Matcher::new(&postio_search::parse(query, today)).is_err()
    }) {
        return Err(StoreError::new(
            "A digest rule holds mail as it arrives, before its text is here, so it can use \
             from:, to:, subject:, filename: and list:",
        ));
    }
    let taken = inner.wiring.focus.config().is_some_and(|config| {
        config.digests.iter().any(|other| {
            other.name.trim() == rule.name
                && replacing.as_deref().map(str::trim) != Some(&rule.name)
        })
    });
    if taken {
        return Err(StoreError::new(
            "There is a digest rule with that name already",
        ));
    }
    inner
        .wiring
        .focus
        .put_digest(&inner.wiring.database, replacing.as_deref(), &rule, None)
        .await
        .map_err(StoreError::new)
}

/// What a delivery already holds stays in that digest.
pub(crate) async fn delete(inner: &Inner, name: String) -> Result<u32, StoreError> {
    inner
        .wiring
        .focus
        .remove_digest(&inner.wiring.database, &name)
        .await
        .map_err(StoreError::new)?;
    let connection = inner.wiring.database.connect().await?;
    let released = DigestRepository::new(&connection)
        .release_rule(name.trim())
        .await?;
    if released > 0 {
        let inboxes = ThreadRepository::new(&connection).unified_inboxes().await?;
        for (account, mailbox) in inboxes {
            inner
                .hub
                .emit(Event::MessageListChanged { account, mailbox });
        }
    }
    Ok(u32::try_from(released).unwrap_or(u32::MAX))
}

fn due_of(draft: &DigestRuleDraft) -> Result<Due, StoreError> {
    let at = draft
        .at
        .with()
        .second(0)
        .subsec_nanosecond(0)
        .build()
        .unwrap_or(draft.at);
    Ok(match (draft.cadence, draft.day) {
        (Cadence::Daily, None) => Due::Daily { at },
        (Cadence::Weekly, Some(RuleDay::Weekday(day))) => Due::Weekly { day, at },
        (Cadence::Monthly, Some(RuleDay::OfMonth(day))) if (1..=28).contains(&day) => {
            Due::Monthly { day, at }
        }
        (Cadence::Daily, Some(_)) => {
            return Err(StoreError::new(
                "A daily digest comes every day, so it takes no day",
            ));
        }
        (Cadence::Weekly, _) => return Err(StoreError::new("A weekly digest needs a weekday")),
        (Cadence::Monthly, _) => {
            return Err(StoreError::new("A monthly digest needs a day from 1 to 28"));
        }
    })
}

const SAMPLE: u32 = 6;

/// The model picks a candidate by number, so the rule is always Postio's query, never text it
/// wrote.
pub(crate) async fn like_this(
    inner: &Inner,
    message: MessageId,
) -> Result<Option<postio_client::protocol::LikeThisRule>, StoreError> {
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
        models.and_then(|models| models.client(&config, postio_config::ModelFeature::LikeThis))
    else {
        return Ok(None);
    };
    let (row, text) = {
        let reader = inner.wiring.database.read().await?;
        let messages = postio_storage::repository::MessageRepository::new(&reader);
        let Some(row) = messages.get(message).await? else {
            return Ok(None);
        };
        let body = messages.body(message).await?;
        (row, body)
    };
    let text = match text {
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
    let queries = candidates(&row);
    if queries.is_empty() {
        return Ok(None);
    }
    let since = jiff::Timestamp::now() - jiff::SignedDuration::from_hours(24 * 90);
    let mut samples: Vec<Vec<(String, String)>> = Vec::with_capacity(queries.len());
    for query in &queries {
        let (_, ids) = recent(inner, query, since, SAMPLE).await?;
        let rows = inner.wiring.store.message_rows(ids).await?;
        samples.push(
            rows.into_iter()
                .map(|row| {
                    (
                        row.from.map(|from| from.address).unwrap_or_default(),
                        row.subject.unwrap_or_default(),
                    )
                })
                .collect(),
        );
    }
    let sender = row
        .from
        .first()
        .map(|from| match &from.name {
            Some(name) => format!("{name} <{}>", from.address),
            None => from.address.clone(),
        })
        .unwrap_or_default();
    let subject = row.subject.clone().unwrap_or_default();
    let account = row.account_id;
    let offered = queries.clone();
    let chosen = tokio::task::spawn_blocking(move || {
        let candidates: Vec<postio_ai::Candidate<'_>> = offered
            .iter()
            .zip(&samples)
            .map(|(query, sample)| postio_ai::Candidate {
                query,
                sample: sample
                    .iter()
                    .map(|(sender, subject)| (sender.as_str(), subject.as_str()))
                    .collect(),
            })
            .collect();
        postio_ai::LikeThis::new(client).choose(
            &postio_ai::Example {
                account,
                sender: &sender,
                subject: &subject,
                text: &text,
            },
            &candidates,
        )
    })
    .await
    .unwrap_or(Err(postio_ai::AiError::Down));
    let Ok(Some(index)) = chosen else {
        return Ok(None);
    };
    let Some(query) = queries.into_iter().nth(index) else {
        return Ok(None);
    };
    let queries = vec![query];
    let preview = preview(inner, &queries, since).await?;
    Ok(Some(postio_client::protocol::LikeThisRule {
        queries,
        preview,
    }))
}

fn candidates(message: &postio_model::Message) -> Vec<String> {
    let quoted = |value: &str| {
        if value.chars().any(char::is_whitespace) {
            format!("\"{}\"", value.replace('"', ""))
        } else {
            value.to_owned()
        }
    };
    let mut queries = Vec::new();
    if let Some(list) = message
        .list_id
        .as_deref()
        .filter(|list| !list.trim().is_empty())
    {
        queries.push(format!("list:{}", quoted(list.trim())));
    }
    if let Some(from) = message.from.first() {
        queries.push(format!("from:{}", quoted(&from.address)));
        if let Some((_, domain)) = from.address.rsplit_once('@')
            && !domain.is_empty()
        {
            queries.push(format!("from:{}", quoted(domain)));
        }
    }
    queries.truncate(postio_ai::MAX_CANDIDATES);
    queries
}

async fn recent(
    inner: &Inner,
    query: &str,
    since: jiff::Timestamp,
    limit: u32,
) -> Result<(u64, Vec<MessageId>), StoreError> {
    let reader = inner.wiring.database.read().await?;
    let parsed = postio_search::parse(
        &format!("{query} after:{}", since.strftime("%Y-%m-%d")),
        jiff::ZonedDateTime::now().date(),
    );
    let found = postio_index::search(
        &reader,
        &postio_index::SearchRequest {
            mailboxes: None,
            account: AccountScope::Unified,
            query: &parsed,
            scope: Scope::default(),
            limit,
            order: ResultOrder::Newest,
        },
        jiff::Timestamp::now(),
    )
    .await
    .map_err(|_| StoreError::new("Postio could not run that rule over your mail"))?;
    Ok((
        found.total_hits,
        found.hits.iter().map(|hit| hit.message_id).collect(),
    ))
}

pub(crate) async fn today_why(
    inner: &Inner,
    messages: Vec<MessageId>,
) -> Result<Vec<(MessageId, postio_model::today::WhyLine)>, StoreError> {
    use postio_storage::repository::{MessageRepository, TodayWhyRepository};

    let config = inner.wiring.focus.config();
    let models = inner
        .focus
        .lock()
        .expect("never poisoned")
        .as_ref()
        .map(|focus| std::sync::Arc::clone(&focus.models));
    let named = config
        .as_ref()
        .and_then(|config| model_name(config, postio_config::ModelFeature::TodayWhy));
    let (Some(name), Some(config), Some(models)) = (named, config, models) else {
        let writer = inner.wiring.database.connect().await?;
        TodayWhyRepository::new(&writer).clear().await?;
        return Ok(Vec::new());
    };
    let missing = {
        let reader = inner.wiring.database.read().await?;
        TodayWhyRepository::new(&reader)
            .missing(&messages, &name)
            .await?
    };
    if !missing.is_empty()
        && let Some(client) = models.client(&config, postio_config::ModelFeature::TodayWhy)
    {
        let pressing = postio_ai::Pressing::new(client);
        for message in missing {
            let (row, body) = {
                let reader = inner.wiring.database.read().await?;
                let repository = MessageRepository::new(&reader);
                let Some(row) = repository.get(message).await? else {
                    continue;
                };
                (row, repository.body(message).await?)
            };
            let Some(body) = body else { continue };
            let body = postio_model::MessageBody {
                text: body.text,
                html: body.html,
            };
            let pressing = pressing.clone();
            let asked = tokio::task::spawn_blocking(move || {
                let own = postio_body::own_text(&body);
                let sender = row.from.first().and_then(|from| from.name.clone());
                pressing
                    .why(&postio_ai::Pressed {
                        text: &own,
                        sender: sender.as_deref(),
                        subject: row.subject.as_deref(),
                        account: Some(row.account_id),
                    })
                    .map(|why| {
                        why.map(|why| postio_model::today::WhyLine {
                            why: why.why,
                            quote: why.quote,
                        })
                    })
            })
            .await;
            if let Ok(Ok(Some(line))) = asked {
                let writer = inner.wiring.database.connect().await?;
                TodayWhyRepository::new(&writer)
                    .record(message, &name, &line)
                    .await?;
            }
        }
    }
    let reader = inner.wiring.database.read().await?;
    Ok(TodayWhyRepository::new(&reader)
        .found(&messages, &name)
        .await?)
}

fn model_name(
    config: &postio_config::FocusConfig,
    feature: postio_config::ModelFeature,
) -> Option<String> {
    config.model_for(feature).map(|source| match source {
        postio_config::ModelSource::Runtime { model, .. } => model.to_owned(),
        postio_config::ModelSource::System => postio_config::model::SYSTEM.to_owned(),
    })
}

pub(crate) async fn today_order(
    inner: &Inner,
    messages: Vec<MessageId>,
) -> Result<Vec<MessageId>, StoreError> {
    use postio_ai::{Pressing, Ranked};
    use postio_storage::repository::TodayCacheRepository;

    let feature = postio_config::ModelFeature::TodayOrder;
    let config = inner.wiring.focus.config();
    let models = inner
        .focus
        .lock()
        .expect("never poisoned")
        .as_ref()
        .map(|focus| std::sync::Arc::clone(&focus.models));
    let name = config
        .as_ref()
        .and_then(|config| model_name(config, feature));
    let (Some(name), Some(config), Some(models)) = (name, config, models) else {
        let writer = inner.wiring.database.connect().await?;
        TodayCacheRepository::new(&writer).forget_rankings().await?;
        return Ok(Vec::new());
    };
    let kept = {
        let reader = inner.wiring.database.read().await?;
        TodayCacheRepository::new(&reader)
            .ranking(&name, &messages)
            .await?
    };
    if let Some(kept) = kept {
        return Ok(kept);
    }
    let Some(client) = models.client(&config, feature) else {
        return Ok(Vec::new());
    };
    let rows: Vec<_> = crate::compose::needs_you(&inner.wiring.database, jiff::Timestamp::now())
        .await?
        .into_iter()
        .filter(|row| messages.contains(&row.message))
        .collect();
    let asked: Vec<_> = messages
        .iter()
        .filter_map(|message| rows.iter().find(|row| row.message == *message))
        .collect();
    if asked.len() != messages.len() {
        return Ok(Vec::new());
    }
    let zone = jiff::tz::TimeZone::system();
    let account = asked.first().map(|row| row.account);
    let owned: Vec<[Option<String>; 4]> = asked
        .iter()
        .map(|row| {
            [
                row.sender.clone(),
                row.subject.clone(),
                row.excerpt.clone(),
                row.due_at
                    .map(|due| due.to_zoned_datetime(zone.clone()).date().to_string()),
            ]
        })
        .collect();
    let pressing = Pressing::new(client);
    let order = tokio::task::spawn_blocking(move || {
        let shown: Vec<Ranked<'_>> = owned
            .iter()
            .map(|[sender, subject, excerpt, due]| Ranked {
                sender: sender.as_deref(),
                subject: subject.as_deref(),
                excerpt: excerpt.as_deref(),
                due: due.as_deref(),
            })
            .collect();
        pressing.order(&shown, account)
    })
    .await;
    let Ok(Ok(Some(order))) = order else {
        return Ok(Vec::new());
    };
    let ordered: Vec<MessageId> = order.into_iter().map(|at| messages[at]).collect();
    let writer = inner.wiring.database.connect().await?;
    TodayCacheRepository::new(&writer)
        .record_ranking(&name, &ordered)
        .await?;
    Ok(ordered)
}

pub(crate) async fn order_reading(
    inner: &Inner,
    orders: Vec<(postio_model::OrderId, MessageId)>,
) -> Result<Vec<(postio_model::OrderId, postio_model::OrderWords)>, StoreError> {
    use postio_storage::repository::{MessageRepository, TodayCacheRepository};

    let feature = postio_config::ModelFeature::Orders;
    let config = inner.wiring.focus.config();
    let models = inner
        .focus
        .lock()
        .expect("never poisoned")
        .as_ref()
        .map(|focus| std::sync::Arc::clone(&focus.models));
    let name = config
        .as_ref()
        .and_then(|config| model_name(config, feature));
    let (Some(name), Some(config), Some(models)) = (name, config, models) else {
        let writer = inner.wiring.database.connect().await?;
        TodayCacheRepository::new(&writer).forget_readings().await?;
        return Ok(Vec::new());
    };
    let kept = {
        let reader = inner.wiring.database.read().await?;
        TodayCacheRepository::new(&reader)
            .readings(&orders, &name)
            .await?
    };
    let missing: Vec<_> = orders
        .iter()
        .filter(|(order, _)| !kept.iter().any(|(read, _)| read == order))
        .copied()
        .collect();
    if !missing.is_empty()
        && let Some(reader) = models.order_reader(&config)
    {
        for (order, message) in missing {
            let (row, body) = {
                let connection = inner.wiring.database.read().await?;
                let repository = MessageRepository::new(&connection);
                let Some(row) = repository.get(message).await? else {
                    continue;
                };
                (row, repository.body(message).await?)
            };
            let Some(body) = body else { continue };
            let body = postio_model::MessageBody {
                text: body.text,
                html: body.html,
            };
            let reader = reader.clone();
            let asked = tokio::task::spawn_blocking(move || {
                let own: String = postio_body::own_text(&body).chars().take(4000).collect();
                reader.read(&postio_ai::OrderMail {
                    subject: row.subject.as_deref(),
                    text: &own,
                    account: Some(row.account_id),
                })
            })
            .await;
            let Ok(Ok(reading)) = asked else { continue };
            let said =
                |words: Option<postio_ai::Said>| words.map(|said| said.words).unwrap_or_default();
            let reading = reading.unwrap_or_default();
            let words = postio_model::OrderWords {
                arrival: said(reading.arrival),
                items: said(reading.items),
            };
            let writer = inner.wiring.database.connect().await?;
            TodayCacheRepository::new(&writer)
                .record_reading(order, message, &name, &words)
                .await?;
        }
    }
    let reader = inner.wiring.database.read().await?;
    Ok(TodayCacheRepository::new(&reader)
        .readings(&orders, &name)
        .await?)
}
