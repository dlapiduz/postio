use postio_client::protocol::{CatchUpReply, ThreadSummaryReply, ThreadSummarySource};
use postio_config::ModelFeature;
use postio_model::listing::StoreError;
use postio_model::summary::{ThreadStatement, ThreadSynopsis};
use postio_model::{MessageId, ThreadId};
use postio_storage::WritePriority;
use postio_storage::repository::{
    SettingsRepository, ThreadCursor, ThreadRepository, UnifiedThreadListQuery,
};

use super::thread_summary::thread_summary;
use crate::Inner;

const MARK: &str = "catch_up_mark";
const THREADS: usize = 25;
const COUNTED: usize = 400;
const PAGE: u32 = 50;

pub(crate) async fn catch_me_up(inner: &Inner, away: bool) -> Result<CatchUpReply, StoreError> {
    let Some(config) = inner.wiring.focus.config() else {
        return Ok(CatchUpReply::Off);
    };
    if config.model_for(ModelFeature::CatchUp).is_none()
        || config.model_for(ModelFeature::ThreadSummary).is_none()
    {
        return Ok(CatchUpReply::Off);
    }
    let now = jiff::Timestamp::now();
    let marked = marked(inner).await?;
    let day_ago = now - jiff::SignedDuration::from_hours(24);
    if let Some(at) = marked.filter(|at| away && *at > day_ago) {
        return Ok(CatchUpReply::Nothing {
            since: at,
            total: 0,
        });
    }
    let since = marked.unwrap_or(day_ago);
    let (newest, total) = changed_since(inner, since).await?;
    let newest_ids: Vec<MessageId> = newest.iter().map(|(message, _, _)| *message).collect();

    let mut statements: Vec<ThreadStatement> = Vec::new();
    let mut sources: Vec<ThreadSummarySource> = Vec::new();
    let mut threads: Vec<(MessageId, ThreadId)> = Vec::new();
    let mut model = None;
    let mut covered = 0u32;
    for (message, subject, thread) in &newest {
        match thread_summary(inner, *message).await? {
            ThreadSummaryReply::Written {
                synopsis,
                model: written_by,
                sources: read,
            } => {
                covered += 1;
                model.get_or_insert(written_by);
                let named = |statement: &ThreadStatement| {
                    let who = read
                        .iter()
                        .find(|source| source.message == statement.reference.message)
                        .map(|source| source.sender.as_str());
                    match who {
                        Some(who) => format!("{subject} \u{b7} {who}: {}", statement.text),
                        None => format!("{subject}: {}", statement.text),
                    }
                };
                statements.extend(synopsis.statements.iter().map(|statement| {
                    let mut named_line = statement.clone();
                    named_line.text = named(statement);
                    named_line
                }));
                if let Some(thread) = thread {
                    threads.extend(read.iter().map(|source| (source.message, *thread)));
                }
                sources.extend(read);
            }
            ThreadSummaryReply::NotAnswering { at } => {
                return Ok(CatchUpReply::NotAnswering { at });
            }
            ThreadSummaryReply::Nothing { .. } => covered += 1,
            ThreadSummaryReply::Off => return Ok(CatchUpReply::Off),
        }
    }
    let (Some(model), false) = (model, statements.is_empty()) else {
        return Ok(CatchUpReply::Nothing { since, total });
    };
    // Only advance the mark once a brief is actually written; existing tests require the mark to
    // move on both explicit and away catch-ups when a brief is shown.
    mark(inner, now).await?;
    for (at, statement) in statements.iter_mut().enumerate() {
        statement.reference.number = u32::try_from(at + 1).unwrap_or(u32::MAX);
    }
    tracing::debug!(
        threads = covered,
        of = total,
        lines = statements.len(),
        "Focus caught the person up"
    );
    Ok(CatchUpReply::Written {
        synopsis: ThreadSynopsis {
            statements,
            newest: newest_ids.first().copied().unwrap_or(MessageId::new(0)),
            used: covered,
            messages: total,
        },
        model,
        sources,
        threads,
        since,
        covered,
        total,
    })
}

async fn changed_since(
    inner: &Inner,
    since: jiff::Timestamp,
) -> Result<(Vec<(MessageId, String, Option<ThreadId>)>, u32), StoreError> {
    let reader = inner.wiring.database.read().await?;
    let threads = ThreadRepository::new(&reader);
    let (mut newest, mut total) = (Vec::new(), 0usize);
    let mut after: Option<ThreadCursor> = None;
    'pages: loop {
        let page = threads
            .unified_page(&UnifiedThreadListQuery {
                limit: PAGE,
                after: after.take(),
            })
            .await?;
        let Some(last) = page.last() else {
            break;
        };
        after = Some(last.cursor());
        for group in &page {
            if group.row.last_at <= since || total >= COUNTED {
                break 'pages;
            }
            total += 1;
            if newest.len() < THREADS
                && let Some(latest) = &group.row.latest
            {
                newest.push((
                    latest.id,
                    group
                        .row
                        .subject
                        .clone()
                        .unwrap_or_else(|| "(no subject)".to_owned()),
                    group
                        .row
                        .id
                        .or_else(|| group.members.first().map(|(_, thread)| *thread)),
                ));
            }
        }
    }
    Ok((newest, u32::try_from(total).unwrap_or(u32::MAX)))
}

async fn marked(inner: &Inner) -> Result<Option<jiff::Timestamp>, StoreError> {
    let reader = inner.wiring.database.read().await?;
    Ok(SettingsRepository::new(&reader)
        .get(MARK)
        .await?
        .and_then(|stored| stored.parse().ok()))
}

async fn mark(inner: &Inner, at: jiff::Timestamp) -> Result<(), StoreError> {
    let connection = inner.wiring.database.connect().await?;
    let _permit = connection
        .write_gate()
        .acquire(WritePriority::Interactive)
        .await;
    SettingsRepository::new(&connection)
        .set(MARK, &at.to_string())
        .await?;
    Ok(())
}
