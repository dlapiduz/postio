use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use postio_ai::{FollowUps, Gists, ScamWarnings};
use postio_classify::OwnText;
use postio_config::{FocusConfig, ModelFeature};
use postio_model::listing::StoreError;
use postio_model::{MessageBody, MessageId};
use postio_storage::repository::{
    CorrespondentRepository, MessageRepository, ReminderRepository, Watch, WatchRepository,
};
use postio_storage::{Store, WritePriority};

use super::model::Models;
use crate::Inner;

const BATCH: u32 = 8;

const REACH: jiff::SignedDuration = jiff::SignedDuration::from_hours(24 * 30);

const BREATHER: Duration = Duration::from_millis(20);

pub(crate) fn watch_in_background(
    inner: &Arc<Inner>,
    models: &Arc<Models>,
    config: &FocusConfig,
    busy: &Arc<AtomicBool>,
    #[cfg(feature = "test-support")] done: &tokio::sync::watch::Sender<u64>,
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
    #[cfg(feature = "test-support")]
    let done = done.clone();
    inner.runtime().clone().spawn(async move {
        match watch_owed(&inner.wiring.database, &models, &config).await {
            Ok(0) => {}
            Ok(kept) => tracing::debug!(kept, "Focus kept what its model noticed"),
            Err(error) => tracing::warn!(%error, "Focus could not read its mail: {error}"),
        }
        busy.store(false, Ordering::Release);
        #[cfg(feature = "test-support")]
        done.send_modify(|n| *n += 1);
    });
}

async fn watch_owed(
    database: &Store,
    models: &Models,
    config: &FocusConfig,
) -> Result<usize, postio_storage::Error> {
    let mut kept = 0;
    for (watch, feature) in [
        (Watch::FollowUp, ModelFeature::FollowUps),
        (Watch::Scam, ModelFeature::ScamWarnings),
        (Watch::Gist, ModelFeature::Gist),
    ] {
        let Some(client) = models.client(config, feature) else {
            if watch == Watch::Gist {
                forget_gists(database).await?;
            }
            continue;
        };
        let asking = Asking {
            follow_ups: FollowUps::new(Arc::clone(&client)),
            scams: ScamWarnings::new(Arc::clone(&client)),
            gists: Gists::new(client),
        };
        loop {
            let owed = {
                let reader = database.read().await?;
                WatchRepository::new(&reader)
                    .owed(watch, jiff::Timestamp::now() - REACH, BATCH)
                    .await?
            };
            if owed.is_empty() {
                break;
            }
            for message in owed {
                super::yield_to_reads(database).await;
                match look(database, &asking, watch, message).await? {
                    Looked::Unavailable => return Ok(kept),
                    Looked::Kept => kept += 1,
                    Looked::Left => {}
                }
                tokio::time::sleep(BREATHER).await;
            }
        }
    }
    Ok(kept)
}

async fn forget_gists(database: &Store) -> Result<(), postio_storage::Error> {
    let any = {
        let reader = database.read().await?;
        WatchRepository::new(&reader).any_gist().await?
    };
    if any {
        let connection = database.connect_background().await?;
        let _permit = connection
            .write_gate()
            .acquire(WritePriority::Background)
            .await;
        WatchRepository::new(&connection).forget_gists().await?;
    }
    Ok(())
}

struct Asking {
    follow_ups: FollowUps,
    scams: ScamWarnings,
    gists: Gists,
}

enum Looked {
    Kept,
    Left,
    Unavailable,
}

enum Noticed {
    FollowUp(bool),
    Warning(Option<String>),
    Gist(Option<(String, String)>),
}

async fn look(
    database: &Store,
    asking: &Asking,
    watch: Watch,
    message: MessageId,
) -> Result<Looked, postio_storage::Error> {
    let (row, text, stranger) = {
        let reader = database.read().await?;
        let messages = MessageRepository::new(&reader);
        let Some(row) = messages.get(message).await? else {
            return Ok(Looked::Left);
        };
        let stranger = match (watch, row.from.first()) {
            (Watch::Scam, Some(from)) => {
                !CorrespondentRepository::new(&reader).wrote_to(from).await?
            }
            (Watch::Scam, None) => false,
            _ => true,
        };
        let body = messages.body(message).await?.map(|body| MessageBody {
            text: body.text,
            html: body.html,
        });
        let text = match body {
            Some(body) if stranger => {
                tokio::task::spawn_blocking(move || postio_body::own_text(&body))
                    .await
                    .unwrap_or_default()
            }
            _ => String::new(),
        };
        (row, text, stranger)
    };
    let account = row.account_id;
    let asking = (
        asking.follow_ups.clone(),
        asking.scams.clone(),
        asking.gists.clone(),
    );
    let noticed = tokio::task::spawn_blocking(move || {
        let own = OwnText::new(&text);
        if !stranger {
            return Ok(Noticed::Warning(None));
        }
        Ok::<_, postio_classify::Unavailable>(match watch {
            Watch::FollowUp => Noticed::FollowUp(asking.0.asked(&own, Some(account))?.is_some()),
            Watch::Scam => Noticed::Warning(
                asking
                    .1
                    .warns(&own, Some(account))?
                    .map(|span| own.excerpt(&span)),
            ),
            Watch::Gist => Noticed::Gist(
                asking
                    .2
                    .of(&own, Some(account))?
                    .map(|gist| (gist.line, own.excerpt(&gist.span))),
            ),
        })
    })
    .await;
    let Ok(Ok(noticed)) = noticed else {
        return Ok(Looked::Unavailable);
    };
    let connection = database.connect_background().await?;
    let _permit = connection
        .write_gate()
        .acquire(WritePriority::Background)
        .await;
    let store = WatchRepository::new(&connection);
    let now = jiff::Timestamp::now();
    let mut looked = Looked::Left;
    match noticed {
        Noticed::FollowUp(true) => {
            if let Some(thread) = row.thread_id {
                let reminders = ReminderRepository::new(&connection);
                if !store.answered(thread, message).await?
                    && reminders.standing(thread).await?.is_none()
                {
                    reminders
                        .set(
                            thread,
                            message,
                            row.received_at + postio_ai::FOLLOW_UP_WAIT,
                            now,
                        )
                        .await?;
                    looked = Looked::Kept;
                }
            }
        }
        Noticed::Warning(Some(quote)) => {
            store.warn(message, &quote, now).await?;
            looked = Looked::Kept;
        }
        Noticed::Gist(Some((line, quote))) => {
            store.keep_gist(message, &line, &quote, now).await?;
            looked = Looked::Kept;
        }
        Noticed::FollowUp(false) | Noticed::Warning(None) | Noticed::Gist(None) => {}
    }
    store.checked(&[message], watch, now).await?;
    Ok(looked)
}

pub(crate) async fn watched(
    inner: &Inner,
    message: MessageId,
) -> Result<postio_client::protocol::Watched, StoreError> {
    let reader = inner.wiring.database.read().await?;
    let store = WatchRepository::new(&reader);
    Ok(postio_client::protocol::Watched {
        warning: store.warning(message).await?,
        gist: store.gist(message).await?,
    })
}

pub(crate) async fn dismiss_warning(inner: &Inner, message: MessageId) -> Result<(), StoreError> {
    let connection = inner.wiring.database.connect_background().await?;
    let _permit = connection
        .write_gate()
        .acquire(WritePriority::Background)
        .await;
    WatchRepository::new(&connection)
        .dismiss(message, jiff::Timestamp::now())
        .await?;
    Ok(())
}
