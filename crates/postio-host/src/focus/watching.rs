//! Background reading of mail nobody opened, for the watching features (spec 018 slice K): a
//! question sent and left unanswered. Off until switched on; never on the UI path.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use postio_ai::FollowUps;
use postio_classify::OwnText;
use postio_config::{FocusConfig, ModelFeature};
use postio_model::{MessageBody, MessageId};
use postio_storage::repository::{MessageRepository, ReminderRepository, Watch, WatchRepository};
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
) {
    if models.client(config, ModelFeature::FollowUps).is_none() {
        return;
    }
    if busy.swap(true, Ordering::AcqRel) {
        return;
    }
    let (inner, models, config, busy) = (
        Arc::clone(inner),
        Arc::clone(models),
        config.clone(),
        Arc::clone(busy),
    );
    inner.runtime().clone().spawn(async move {
        match follow_up_owed(&inner.wiring.database, &models, &config).await {
            Ok(0) => {}
            Ok(set) => tracing::debug!(set, "Focus set follow-up reminders"),
            Err(error) => tracing::warn!(%error, "Focus could not read its sent mail: {error}"),
        }
        busy.store(false, Ordering::Release);
    });
}

async fn follow_up_owed(
    database: &Store,
    models: &Models,
    config: &FocusConfig,
) -> Result<usize, postio_storage::Error> {
    let Some(client) = models.client(config, ModelFeature::FollowUps) else {
        return Ok(0);
    };
    let follow_ups = FollowUps::new(client);
    let mut set = 0;
    loop {
        let owed = {
            let reader = database.read().await?;
            WatchRepository::new(&reader)
                .owed(Watch::FollowUp, jiff::Timestamp::now() - REACH, BATCH)
                .await?
        };
        if owed.is_empty() {
            return Ok(set);
        }
        for message in owed {
            super::yield_to_reads(database).await;
            match follow_up_one(database, &follow_ups, message).await? {
                Looked::Unavailable => return Ok(set),
                Looked::Set => set += 1,
                Looked::Left => {}
            }
            tokio::time::sleep(BREATHER).await;
        }
    }
}

enum Looked {
    Set,
    Left,
    Unavailable,
}

async fn follow_up_one(
    database: &Store,
    follow_ups: &FollowUps,
    message: MessageId,
) -> Result<Looked, postio_storage::Error> {
    let (row, text) = {
        let reader = database.read().await?;
        let messages = MessageRepository::new(&reader);
        let Some(row) = messages.get(message).await? else {
            return Ok(Looked::Left);
        };
        let body = messages.body(message).await?.map(|body| MessageBody {
            text: body.text,
            html: body.html,
        });
        let text = match body {
            Some(body) => tokio::task::spawn_blocking(move || postio_body::own_text(&body))
                .await
                .unwrap_or_default(),
            None => String::new(),
        };
        (row, text)
    };
    let asked = {
        let (follow_ups, text, account) = (follow_ups.clone(), text, row.account_id);
        tokio::task::spawn_blocking(move || follow_ups.asked(&OwnText::new(&text), Some(account)))
            .await
            .ok()
    };
    let Some(Ok(asked)) = asked else {
        return Ok(Looked::Unavailable);
    };
    let connection = database.connect_background().await?;
    let _permit = connection
        .write_gate()
        .acquire(WritePriority::Background)
        .await;
    let watch = WatchRepository::new(&connection);
    let now = jiff::Timestamp::now();
    let mut looked = Looked::Left;
    if let (Some(_), Some(thread)) = (asked, row.thread_id) {
        let reminders = ReminderRepository::new(&connection);
        if !watch.answered(thread, message).await? && reminders.standing(thread).await?.is_none() {
            reminders
                .set(
                    thread,
                    message,
                    row.received_at + postio_ai::FOLLOW_UP_WAIT,
                    now,
                )
                .await?;
            looked = Looked::Set;
        }
    }
    watch.checked(&[message], Watch::FollowUp, now).await?;
    Ok(looked)
}
