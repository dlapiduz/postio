//! Hooks for integration tests in `tests/host_suite/`. Compiled only under `feature = "test-support"`.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use postio_config::FocusConfig;
use postio_model::listing::StoreError;
use postio_model::{AccountId, MessageId};
use postio_runtime::Engine;
use postio_session::Wiring;
use postio_storage::Store;

use crate::{FocusHandle, Host};

pub const FILED_THROUGH: &str = crate::focus::FILED_THROUGH;

pub fn pre_contacts_path(config: &Path) -> PathBuf {
    crate::focus::contacts_move::pre_contacts_path(config)
}

pub fn set_run_at_once(limit: u32) {
    crate::focus::query_suggestion::RUN_AT_ONCE.store(limit, Ordering::Relaxed);
}

pub async fn deliver_due(
    database: &Store,
    config: &FocusConfig,
    now: &jiff::ZonedDateTime,
) -> postio_storage::Result<usize> {
    crate::focus::deliver_due(database, config, now).await
}

pub async fn fire_reminders(
    database: &Store,
    now: jiff::Timestamp,
) -> postio_storage::Result<usize> {
    crate::focus::fire_reminders(database, now).await
}

pub async fn settle_replied(
    database: &Store,
    now: jiff::Timestamp,
) -> postio_storage::Result<usize> {
    crate::focus::settle_replied(database, now).await
}

pub async fn settle_answers(
    database: &Store,
    now: jiff::Timestamp,
) -> postio_storage::Result<Vec<(AccountId, MessageId)>> {
    crate::focus::settle_answers(database, now).await
}

impl Host {
    #[doc(hidden)]
    pub fn close_for_relaunch(&self) {
        self.close();
    }

    #[doc(hidden)]
    pub fn adopt_engine(&self, wiring: &Wiring, account: AccountId, engine: Engine) {
        crate::adopt(wiring, &self.inner.engines, account, engine);
    }

    #[doc(hidden)]
    pub async fn engine_for_message(&self, message: MessageId) -> Option<Engine> {
        self.inner.engine_for_message(message).await
    }

    #[doc(hidden)]
    pub fn running_engines(&self) -> Vec<(AccountId, Engine)> {
        self.inner
            .engines
            .running
            .lock()
            .expect("never poisoned")
            .iter()
            .map(|(account, engine)| (*account, engine.clone()))
            .collect()
    }

    #[doc(hidden)]
    pub fn any_client_focused(&self, message: MessageId) -> bool {
        self.inner
            .clients
            .lock()
            .expect("never poisoned")
            .values()
            .any(|entry| entry.state.snapshot().focus() == Some(message))
    }

    #[doc(hidden)]
    pub fn mark_contacts_moved(&self) {
        self.inner.contacts_moved.store(true, Ordering::Release);
    }

    #[doc(hidden)]
    pub fn searches_in_flight(&self) -> u64 {
        self.inner.searches_in_flight.load(Ordering::SeqCst)
    }

    #[doc(hidden)]
    pub async fn earlier_within(
        &self,
        message: MessageId,
        cap: u64,
    ) -> Result<Vec<MessageId>, StoreError> {
        crate::focus::earlier_within(&self.inner, message, cap).await
    }

    #[doc(hidden)]
    pub async fn wait_body_requests(&self) {
        wait_zero(&self.inner.body_requests_in_flight).await;
    }

    #[doc(hidden)]
    pub async fn wait_sync_starts(&self) {
        wait_zero(&self.inner.engines.sync_starts_in_flight).await;
    }

    #[doc(hidden)]
    pub fn ceiling_passes(&self) -> u64 {
        *self.inner.ceiling_passes.borrow()
    }

    #[doc(hidden)]
    pub async fn wait_ceiling_pass_after(&self, previous: u64) {
        let mut rx = self.inner.ceiling_passes.subscribe();
        let _ = rx.wait_for(|count| *count > previous).await;
    }

    #[doc(hidden)]
    pub fn auto_empty_passes(&self) -> u64 {
        *self.inner.auto_empty_passes.borrow()
    }

    #[doc(hidden)]
    pub async fn wait_auto_empty_pass_after(&self, previous: u64) {
        let mut rx = self.inner.auto_empty_passes.subscribe();
        let _ = rx.wait_for(|count| *count > previous).await;
    }
}

impl FocusHandle {
    #[doc(hidden)]
    pub async fn hold_scans(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.meanings.hold_scans().await
    }

    #[doc(hidden)]
    pub async fn wait_catch_up(&self) {
        let mut rx = self.catch_up_done.clone();
        let _ = rx.wait_for(|done| *done).await;
    }

    #[doc(hidden)]
    pub async fn wait_embedding_pass(&self) {
        let mut rx = self.embedding_passes.clone();
        let _ = rx.wait_for(|count| *count >= 1).await;
    }

    #[doc(hidden)]
    pub async fn wait_watching_pass(&self) {
        let mut rx = self.watching_passes.clone();
        let _ = rx.wait_for(|count| *count >= 1).await;
    }
}

async fn wait_zero(counter: &(std::sync::atomic::AtomicU64, tokio::sync::Notify)) {
    loop {
        let notified = counter.1.notified();
        if counter.0.load(Ordering::SeqCst) == 0 {
            return;
        }
        notified.await;
    }
}
