use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, Utc};
use postio_core::Event;
use postio_core::bridge::EventSink;
use postio_dav::{CalendarBackend, DavError};
use postio_model::calendar::{SyncTrouble, TroubleKind};
use postio_model::ids::AccountId;
use postio_storage::Store;
use postio_storage::repository::AccountRepository;
use postio_sync::caldav::{CalendarSyncError, Synced, sync_account};
use tokio::sync::{mpsc, watch};

pub const SHOWN_EVERY: Duration = Duration::from_secs(60);
pub const UNSEEN_EVERY: Duration = Duration::from_secs(15 * 60);

pub type Backends = Arc<dyn Fn(AccountId) -> Option<Arc<dyn CalendarBackend>> + Send + Sync>;

pub type Clock = Arc<dyn Fn() -> DateTime<Utc> + Send + Sync>;

type Troubles = Arc<Mutex<BTreeMap<AccountId, SyncTrouble>>>;

#[derive(Debug)]
pub struct Polling {
    shown: watch::Sender<bool>,
    nudge: mpsc::UnboundedSender<()>,
    troubles: Troubles,
    events: EventSink,
}

impl Polling {
    pub fn shown(&self, shown: bool) {
        let flipped = self
            .shown
            .send_if_modified(|was| std::mem::replace(was, shown) != shown);
        if flipped && shown && !self.troubles().is_empty() {
            self.events.emit(Event::CalendarChanged);
        }
    }

    pub fn sync_now(&self) {
        let _ = self.nudge.send(());
    }

    pub fn troubles(&self) -> Vec<(AccountId, SyncTrouble)> {
        self.troubles
            .lock()
            .expect("never poisoned")
            .iter()
            .map(|(account, trouble)| (*account, *trouble))
            .collect()
    }
}

pub fn spawn(
    database: Store,
    backends: Backends,
    events: EventSink,
    shown: bool,
    clock: Clock,
    runtime: &tokio::runtime::Handle,
) -> Polling {
    let (shown, mut seen) = watch::channel(shown);
    let (nudge, mut nudged) = mpsc::unbounded_channel();
    let troubles = Troubles::default();
    let kept = Arc::clone(&troubles);
    let told = events.clone();
    runtime.spawn(async move {
        loop {
            let started = tokio::time::Instant::now();
            if round_changed_anything(&database, &backends, &kept, &clock).await {
                told.emit(Event::CalendarChanged);
            }
            loop {
                let every = if *seen.borrow_and_update() {
                    SHOWN_EVERY
                } else {
                    UNSEEN_EVERY
                };
                tokio::select! {
                    () = tokio::time::sleep_until(started + every) => break,
                    changed = seen.changed() => if changed.is_err() {
                        return;
                    },
                    asked = nudged.recv() => match asked {
                        Some(()) => break,
                        None => return,
                    },
                }
            }
        }
    });
    Polling {
        shown,
        nudge,
        troubles,
        events,
    }
}

async fn round_changed_anything(
    database: &Store,
    backends: &Backends,
    troubles: &Troubles,
    clock: &Clock,
) -> bool {
    let accounts = match database.read().await {
        Ok(connection) => AccountRepository::new(&connection).list_enabled().await,
        Err(error) => Err(error),
    };
    let accounts = match accounts {
        Ok(accounts) => accounts,
        Err(error) => {
            tracing::warn!(%error, "the calendar accounts were not read");
            return false;
        }
    };
    let mut changed = false;
    for account in accounts {
        let Some(backend) = backends(account.id) else {
            continue;
        };
        let now = clock();
        let outcome = sync_account(
            database,
            backend.as_ref(),
            account.id,
            postio_model::chrono_bridge::to_timestamp(now),
            &jiff::tz::TimeZone::system(),
        )
        .await;
        let mut troubles = troubles.lock().expect("never poisoned");
        match outcome {
            Ok(synced) => {
                changed |= troubles.remove(&account.id).is_some() || synced != Synced::default();
            }
            Err(error) => {
                let Some(kind) = trouble_a_person_can_fix(&error) else {
                    continue;
                };
                let since = troubles
                    .get(&account.id)
                    .filter(|was| was.kind == kind)
                    .map_or_else(
                        || postio_model::chrono_bridge::to_timestamp(now),
                        |was| was.since,
                    );
                let trouble = SyncTrouble { kind, since };
                changed |= troubles.insert(account.id, trouble) != Some(trouble);
            }
        }
    }
    changed
}

fn trouble_a_person_can_fix(error: &CalendarSyncError) -> Option<TroubleKind> {
    match error {
        CalendarSyncError::Server(DavError::Unauthorized) => Some(TroubleKind::Password),
        CalendarSyncError::Server(DavError::Unreachable(_)) => Some(TroubleKind::Unreachable),
        CalendarSyncError::Server(_) => Some(TroubleKind::Refused),
        CalendarSyncError::Store(_) => None,
    }
}
