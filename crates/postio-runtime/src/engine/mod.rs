//! The sync engine: one thread owns the connection and a current-thread runtime, state in
//! `Rc`/`RefCell`, work over a channel.
//! Callers await a reply and never block, because the caller is the UI.

use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use postio_account::auth::TokenSource;
use postio_account::backend::{BackendError, MailBackend};
use postio_core::event::MailFootprint;
use postio_model::RoleOverrides;
use postio_model::fetch::{PayloadAsk, Sections};
use postio_model::ids::{AccountId, MailboxId, MessageId};
use postio_smtp::transport::SmtpConnector;
use postio_storage::repository::{
    MailboxRepository, MessageRepository, OperationQueueRepository, SyncStateRepository,
};
use postio_storage::{BlobStore, Checkout, Store};
use postio_sync::backfill::Outcome;
use postio_sync::initial::Progress;
use postio_sync::status::StatusTracker;
use postio_sync::{
    AttachmentPolicy, Attention, Backfill, BackfillPolicy, BackfillProgress, Drainer, FilingPass,
    ReconnectPolicy, RetryPolicy, SmtpContext, Supervisor, SyncError, SyncStatus, Wake, Watch,
    WatchPolicy, Watcher, backfill, discover, initial, resync,
};
use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Re-exported from `postio-sync`; the frontend never sees these (this module is behind the
/// `runtime` feature).
pub use postio_sync::{Blocker, Link, NetworkState};

use postio_core::Event;
use postio_core::bridge::EventSink;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DrainSummary {
    pub applied: usize,
    pub coalesced: usize,
    pub obsolete: usize,
    pub deferred: usize,
    pub failed: Vec<String>,
    /// Separate from `failed`: a failure did not happen, this may have (#674).
    /// Nothing here becomes an `Event::Error`; the `Unconfirmed` draft asks the question.
    pub uncertain: Vec<String>,
    pub needs_resync: Vec<MailboxId>,
    pub thread_arrivals: postio_sync::threaded::ThreadArrivals,
    pub mailboxes_changed: bool,
}

impl DrainSummary {
    pub fn is_empty(&self) -> bool {
        self.applied == 0
            && self.coalesced == 0
            && self.obsolete == 0
            && self.deferred == 0
            && self.failed.is_empty()
            && self.uncertain.is_empty()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncSummary {
    pub inserted: usize,
    pub updated: usize,
    pub threaded: usize,
    pub full: bool,
}

impl SyncSummary {
    pub fn changed(&self) -> bool {
        self.inserted > 0 || self.updated > 0 || self.threaded > 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineError {
    message: String,
}

impl EngineError {
    /// The failure, phrased for the user. Never contains a secret.
    pub fn message(&self) -> &str {
        &self.message
    }

    fn new(message: impl Into<String>) -> Self {
        EngineError {
            message: message.into(),
        }
    }
}

impl fmt::Display for EngineError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for EngineError {}

pub struct EngineParts {
    pub account: AccountId,
    pub database: Store,
    pub blobs: BlobStore,
    pub backend: Arc<dyn MailBackend>,
    /// Absent means `Operation::Send` fails outright.
    pub smtp: Arc<dyn SmtpConnector>,
    /// Must be the same instance the IMAP store behind `backend` holds (ADR 0006 Q5): sharing lets
    /// a
    /// rejection on one side be seen on the other, and stops two refreshes of a rotating token
    /// invalidating each other.
    pub tokens: Arc<dyn TokenSource>,
    pub events: EventSink,
    pub retry: RetryPolicy,
    pub backfill: BackfillPolicy,
    pub reconnect: ReconnectPolicy,
    pub watch: WatchPolicy,
    pub network: NetworkSource,
    pub mailbox_roles: RoleOverrides,
    pub clock: Arc<dyn Clock>,
}

/// Explicit so a test never opens a D-Bus connection by accident.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NetworkSource {
    #[default]
    Ignored,
    SystemBus,
}

enum Job {
    Drain {
        reply: tokio::sync::oneshot::Sender<Result<DrainSummary, EngineError>>,
    },
    RetryNow {
        reply: tokio::sync::oneshot::Sender<Link>,
    },
    SetNetwork {
        state: NetworkState,
        reply: tokio::sync::oneshot::Sender<Link>,
    },
    LinkState {
        reply: tokio::sync::oneshot::Sender<Link>,
    },
    Sleeping {
        reply: tokio::sync::oneshot::Sender<()>,
    },
    Woke {
        reply: tokio::sync::oneshot::Sender<()>,
    },
    BackfillProgress {
        reply: tokio::sync::oneshot::Sender<BackfillProgress>,
    },
    Sync {
        mailbox: MailboxId,
        reply: tokio::sync::oneshot::Sender<Result<SyncSummary, EngineError>>,
    },
    SeedBackfill {
        mailbox: MailboxId,
        limit: u32,
        reply: tokio::sync::oneshot::Sender<Result<usize, EngineError>>,
    },
    RequestBody {
        message: MessageId,
        reply: tokio::sync::oneshot::Sender<Result<bool, EngineError>>,
    },
    RequestPayloads {
        message: MessageId,
        parts: Vec<String>,
        reply: tokio::sync::oneshot::Sender<Result<PayloadAsk, EngineError>>,
    },
    RequestWholeMessage {
        message: MessageId,
        reply: tokio::sync::oneshot::Sender<Result<bool, EngineError>>,
    },
}

impl Job {
    /// A body request is an enqueue and a query reads engine state; neither needs a connection a
    /// lane holds or the write gate a suspended pass may hold (#1593).
    fn is_answered_beside_a_wave(&self) -> bool {
        matches!(
            self,
            Job::RequestBody { .. }
                | Job::RequestPayloads { .. }
                | Job::RequestWholeMessage { .. }
                | Job::SeedBackfill { .. }
                | Job::LinkState { .. }
                | Job::BackfillProgress { .. }
                | Job::Sleeping { .. }
                | Job::Woke { .. }
        )
    }

    fn asks_for_a_body(&self) -> bool {
        matches!(
            self,
            Job::RequestBody { .. } | Job::RequestPayloads { .. } | Job::RequestWholeMessage { .. }
        )
    }
}

/// Retained for the session so [`stop`] can join them: a sync pass may be mid-commit at exit, and
/// the
/// store's WAL recovery is not worth betting on.
static RETAINED: Mutex<Vec<Engine>> = Mutex::new(Vec::new());

pub fn retain(engine: Engine) {
    RETAINED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push(engine);
}

/// Wind down a replaced engine without waiting: close its channel, drop it from the retained list,
/// and join off the caller's thread, which may be the UI loop (#1986).
pub fn retire(engine: Engine) {
    RETAINED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .retain(|kept| !Arc::ptr_eq(&kept.thread, &engine.thread));
    engine.jobs.close();
    JOB_SENT.notify_waiters();
    std::thread::spawn(move || engine.thread.join_bounded());
}

/// Stop `engines` and join their threads; other retained engines keep running (#1976).
pub fn stop(engines: Vec<Engine>) {
    RETAINED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .retain(|kept| {
            !engines
                .iter()
                .any(|engine| Arc::ptr_eq(&kept.thread, &engine.thread))
        });
    stop_and_wait(engines);
}

fn stop_and_wait(engines: Vec<Engine>) {
    if engines.is_empty() {
        return;
    }
    tracing::debug!(count = engines.len(), "stopping the sync engines");
    // Close every channel before joining, with one shared deadline: N accounts owe one grace, not N
    // (#759).
    for engine in &engines {
        engine.jobs.close();
    }
    let deadline = Instant::now() + SHUTDOWN_GRACE;
    for engine in &engines {
        engine.thread.join_until(deadline);
    }
}

/// Cloning shares the thread; dropping the last handle waits for it to stop.
#[derive(Debug, Clone)]
pub struct Engine {
    /// Declared first so it drops first; reordering these fields reintroduces a deadlock.
    jobs: async_channel::Sender<Job>,
    /// Never read; the last handle to go joins the thread in `Drop`.
    #[allow(dead_code)]
    thread: Arc<EngineThread>,
    filing: FilingSlot,
}

/// Where a Focus-mode host puts the filing pass: one slot shared by every engine it starts, read
/// once as each pass starts.
#[derive(Clone, Default)]
pub struct FilingSlot(Arc<std::sync::RwLock<Option<Arc<dyn FilingPass>>>>);

impl FilingSlot {
    pub fn get(&self) -> Option<Arc<dyn FilingPass>> {
        self.0
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub fn set(&self, pass: Option<Arc<dyn FilingPass>>) {
        *self
            .0
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = pass;
    }
}

impl fmt::Debug for FilingSlot {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("FilingSlot")
            .field("filing", &self.get().is_some())
            .finish()
    }
}

/// Joined when the last handle goes: `exit()` does not stop threads, and a pass mid-commit must not
/// be torn.
/// The wait is bounded by `SHUTDOWN_GRACE` because `Drop` often runs on the GTK main loop; giving
/// up detaches.
#[derive(Debug)]
struct EngineThread {
    handle: Mutex<Option<std::thread::JoinHandle<()>>>,
    busy: Busy,
}

#[derive(Clone, Debug)]
struct Busy(Arc<Mutex<String>>);

impl Busy {
    fn new() -> Self {
        Self(Arc::new(Mutex::new("starting up".to_owned())))
    }

    fn set(&self, what: impl Into<String>) {
        *self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = what.into();
    }

    fn what(&self) -> String {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

/// Normally microseconds; the bound covers a job stuck in a network read.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(5);

impl EngineThread {
    /// Idempotent. The caller must close the job channel first, or this just spends the grace.
    fn join_bounded(&self) {
        self.join_until(Instant::now() + SHUTDOWN_GRACE);
    }

    /// Against a caller-chosen deadline, so N engines share one grace (#759).
    fn join_until(&self, deadline: Instant) {
        let Some(handle) = self
            .handle
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        else {
            return;
        };

        // The engine dropping its own handle: joining would wait on itself.
        if handle.thread().id() == std::thread::current().id() {
            return;
        }

        while !handle.is_finished() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
        if handle.is_finished() {
            let _ = handle.join();
        } else {
            // Detached deliberately: a stalled engine must not hold the window shut.
            tracing::warn!(
                busy = %self.busy.what(),
                "the sync engine did not stop within {SHUTDOWN_GRACE:?}; leaving it running"
            );
        }
    }
}

impl Drop for EngineThread {
    fn drop(&mut self) {
        self.join_bounded();
    }
}

impl fmt::Debug for Job {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Job::Drain { .. } => formatter.write_str("Drain"),
            Job::RetryNow { .. } => formatter.write_str("RetryNow"),
            Job::SetNetwork { state, .. } => write!(formatter, "SetNetwork({state:?})"),
            Job::LinkState { .. } => formatter.write_str("LinkState"),
            Job::Sleeping { .. } => formatter.write_str("Sleeping"),
            Job::Woke { .. } => formatter.write_str("Woke"),
            Job::BackfillProgress { .. } => formatter.write_str("BackfillProgress"),
            Job::Sync { mailbox, .. } => write!(formatter, "Sync({mailbox})"),
            Job::SeedBackfill { mailbox, .. } => write!(formatter, "SeedBackfill({mailbox})"),
            Job::RequestBody { message, .. } => write!(formatter, "RequestBody({message})"),
            Job::RequestPayloads { message, parts, .. } => {
                write!(
                    formatter,
                    "RequestPayloads({message}, {} parts)",
                    parts.len()
                )
            }
            Job::RequestWholeMessage { message, .. } => {
                write!(formatter, "RequestWholeMessage({message})")
            }
        }
    }
}

/// A bare `std::thread` gets 2 MiB, not the main thread's 8 MiB, and `block_on` of the sync loop
/// stacks
/// deep frames: the smallest possible sync peaked near 1 MiB and real ones aborted (#1541).
const ENGINE_STACK: usize = 8 * 1024 * 1024;

impl Engine {
    pub fn spawn(parts: EngineParts) -> Result<Engine, EngineError> {
        Engine::spawn_filing(parts, FilingSlot::default())
    }

    pub fn spawn_filing(parts: EngineParts, filing: FilingSlot) -> Result<Engine, EngineError> {
        // Unbounded: the sender is the UI and must never block on the engine.
        let (jobs, inbox) = async_channel::unbounded::<Job>();
        let store = parts.database.clone();
        let busy = Busy::new();

        let handle = std::thread::Builder::new()
            .name("postio-sync".to_string())
            .stack_size(ENGINE_STACK)
            .spawn({
                let busy = busy.clone();
                let filing = filing.clone();
                move || run(parts, store, inbox, busy, filing)
            })
            .map_err(|error| EngineError::new(format!("the sync engine did not start: {error}")))?;

        Ok(Engine {
            jobs,
            thread: Arc::new(EngineThread {
                handle: Mutex::new(Some(handle)),
                busy,
            }),
            filing,
        })
    }

    #[doc(hidden)]
    pub fn files_arrivals(&self) -> bool {
        self.filing.get().is_some()
    }

    pub fn is_stopped(&self) -> bool {
        self.jobs.is_closed()
    }

    /// Stop and join the thread whatever else holds a handle; the retained handles never drop.
    /// Idempotent; not from the engine's own thread.
    pub fn stop(&self) {
        self.jobs.close();
        JOB_SENT.notify_waiters();
        self.thread.join_bounded();
    }

    pub async fn drain(&self) -> Result<DrainSummary, EngineError> {
        self.ask(|reply| Job::Drain { reply }).await
    }

    /// The one thing that clears `Link::Blocked`: a refused password does not improve on a timer.
    pub async fn retry_now(&self) -> Result<Link, EngineError> {
        self.tell(|reply| Job::RetryNow { reply }).await
    }

    /// `Link::Offline` is not `Link::Waiting`: with no network no attempts are spent.
    pub async fn set_network(&self, state: NetworkState) -> Result<Link, EngineError> {
        self.tell(|reply| Job::SetNetwork { state, reply }).await
    }

    pub async fn sleeping(&self) -> Result<(), EngineError> {
        self.tell(|reply| Job::Sleeping { reply }).await
    }

    pub async fn woke(&self) -> Result<(), EngineError> {
        self.tell(|reply| Job::Woke { reply }).await
    }

    pub async fn link(&self) -> Result<Link, EngineError> {
        self.tell(|reply| Job::LinkState { reply }).await
    }

    /// Every queued message is in exactly one count, so a progress display adds up.
    #[doc(hidden)]
    pub async fn backfill_progress(&self) -> Result<BackfillProgress, EngineError> {
        self.tell(|reply| Job::BackfillProgress { reply }).await
    }

    pub async fn sync(&self, mailbox: MailboxId) -> Result<SyncSummary, EngineError> {
        self.ask(|reply| Job::Sync { mailbox, reply }).await
    }

    #[doc(hidden)]
    pub async fn seed_backfill(
        &self,
        mailbox: MailboxId,
        limit: u32,
    ) -> Result<usize, EngineError> {
        self.ask(|reply| Job::SeedBackfill {
            mailbox,
            limit,
            reply,
        })
        .await
    }

    /// `false` means nothing to fetch: the body is here or the message is gone.
    pub async fn request_body(&self, message: MessageId) -> Result<bool, EngineError> {
        self.ask(|reply| Job::RequestBody { message, reply }).await
    }

    /// Says whether the fetch was queued and, if not, why (#1996); `Unreachable` is queued all the
    /// same
    /// for when the link returns.
    pub async fn request_payloads(
        &self,
        message: MessageId,
        parts: Vec<String>,
    ) -> Result<PayloadAsk, EngineError> {
        self.ask(|reply| Job::RequestPayloads {
            message,
            parts,
            reply,
        })
        .await
    }

    /// Every byte, not only the text sections; on demand only (ADR 0017).
    pub async fn request_whole_message(&self, message: MessageId) -> Result<bool, EngineError> {
        self.ask(|reply| Job::RequestWholeMessage { message, reply })
            .await
    }

    async fn tell<T>(
        &self,
        job: impl FnOnce(tokio::sync::oneshot::Sender<T>) -> Job,
    ) -> Result<T, EngineError> {
        let (reply, answer) = tokio::sync::oneshot::channel();
        self.jobs
            .send(job(reply))
            .await
            .map_err(|_| EngineError::new("the sync engine has stopped"))?;
        JOB_SENT.notify_waiters();
        answer
            .await
            .map_err(|_| EngineError::new("the sync engine dropped the work"))
    }

    async fn ask<T>(
        &self,
        job: impl FnOnce(tokio::sync::oneshot::Sender<Result<T, EngineError>>) -> Job,
    ) -> Result<T, EngineError> {
        let (reply, answer) = tokio::sync::oneshot::channel();
        self.jobs
            .send(job(reply))
            .await
            .map_err(|_| EngineError::new("the sync engine has stopped"))?;
        JOB_SENT.notify_waiters();
        answer
            .await
            .unwrap_or_else(|_| Err(EngineError::new("the sync engine dropped the work")))
    }
}

mod bodies;
mod loop_step;
mod sync_wave;
#[cfg(test)]
mod tests;
mod watch;

use bodies::*;
use loop_step::*;
use sync_wave::*;
use watch::*;

/// Bodies fetched between two sync waves, so a mailbox is readable while the rest is enumerated:
/// zero starves bodies, unbounded starves the headers of a huge folder.
const BODIES_BETWEEN_WAVES: usize = 8;

/// Bodies of one batch written concurrently beside the lanes. Draining the whole queue in the
/// pass-completion handler froze every lane, and a handler must not take the write gate.
const BODIES_BESIDE_A_WAVE: usize = 8;

/// One batch writing while the next is on the wire; a batch not yet started when a job arrives goes
/// back (#1941).
const BATCHES_BESIDE_A_WAVE: usize = 2;

/// **Without this a long download makes the app deaf**: the loop drains the body queue before it
/// watches for arrivals, which on a large first sync is hours. Expiring only asks the watcher
/// whether
/// anything is due, so this is a delivery's latency, not a round-trip rate.
const BACKFILL_SLICE: Duration = POLL_INTERVAL;

/// Public: Focus mode's due timer keeps the same tick (spec 007).
pub const POLL_INTERVAL: Duration = Duration::from_secs(5);

struct State {
    busy: Busy,
    backfill: Backfill,
    backfill_announced: Option<std::time::Instant>,
    /// Cached so a status-line redraw does not cost a table scan.
    footprint: Option<MailFootprint>,
    supervisor: Supervisor,
    /// A `RefCell` because a wave's passes fold batches in concurrently; no borrow is held across
    /// an await.
    /// `Rc` so `sync_wave` can clone a handle each wave (#631).
    status: Rc<RefCell<StatusTracker>>,
    online: bool,
    to_sync: std::collections::VecDeque<MailboxId>,
    /// Keyed on the role, never a folder name.
    inbox_ids: Vec<MailboxId>,
    /// INBOX's headers are done and its first page of bodies is seeded but not fetched; no other
    /// mailbox is admitted until it clears.
    inbox_page_pending: bool,
    /// Mailboxes whose last pass failed with the link up (#1731), so the next completed pass clears
    /// the mark once.
    failing: std::collections::BTreeSet<MailboxId>,
    /// `None` until the first connection reports whether the server offers `IDLE`.
    watcher: Option<Watcher>,
    wake: postio_sync::wake::WakeSettle,
    /// Stops a per-folder query every loop once nothing is owed; opened by a sync that wrote and
    /// by the link coming up.
    backfill_walk: Walk,
    filing: FilingSlot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Walk {
    Open,
    // Nothing left to queue but bodies waiting out a backoff, the first due then: latching here
    // left them unasked until the link dropped or mail came.
    Until(std::time::Instant),
    Covered,
}

impl Walk {
    fn rests(self, now: std::time::Instant) -> bool {
        match self {
            Walk::Open => false,
            Walk::Until(due) => now < due,
            Walk::Covered => true,
        }
    }
}

/// For tests: waits that woke on their own clock rather than on a send or a write.
static IDLE_WAKEUPS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[doc(hidden)]
pub fn idle_wakeups() -> u64 {
    IDLE_WAKEUPS.load(std::sync::atomic::Ordering::Relaxed)
}

/// Each notification costs the list an invalidation and a page read; one per batch would be
/// hundreds of reloads on a first sync.
const REPAINT_INTERVAL: Duration = Duration::from_millis(500);

/// Injected so a test can make the event count a function of the batches synced, not of wall-clock
/// time (#507).
pub trait Clock: Send + Sync {
    fn now(&self) -> Instant;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

/// The first batch is announced immediately and later ones throttled: the first screenful is what
/// the user waits for.
struct Repaint {
    events: EventSink,
    account: AccountId,
    mailbox: MailboxId,
    last: Option<Instant>,
}

impl Repaint {
    fn new(events: EventSink, account: AccountId, mailbox: MailboxId) -> Self {
        Repaint {
            events,
            account,
            mailbox,
            last: None,
        }
    }

    /// Only a full enumeration gets here. The event discards every visible row widget, which is
    /// wrong for
    /// an incremental delivery, so an incremental path must not come through here.
    fn batch_committed(&mut self, now: Instant) {
        if !self.due(now) {
            return;
        }
        self.last = Some(now);
        self.events.emit(Event::MessageListChanged {
            account: self.account,
            mailbox: self.mailbox,
        });
    }

    fn due(&self, now: Instant) -> bool {
        match self.last {
            None => true,
            Some(last) => now.saturating_duration_since(last) >= REPAINT_INTERVAL,
        }
    }
}

/// Both halves happen as the batch lands; folding them in after the pass left the list empty and
/// the
/// status silent. The repaint is held to `REPAINT_INTERVAL`; `StatusTracker` has its own interval
/// and
/// never drops the report that completes a pass.
struct Committed<'a> {
    parts: &'a EngineParts,
    /// A cell because a wave's passes share the tracker; the borrow is taken and returned inside
    /// `batch`, never across an await.
    status: &'a RefCell<StatusTracker>,
    repaint: Repaint,
    yield_point: &'a tokio::sync::Notify,
}

impl Committed<'_> {
    fn batch(&mut self, progress: Progress) {
        self.repaint.batch_committed(self.parts.clock.now());
        self.yield_point.notify_one();
        let reported = self
            .status
            .borrow_mut()
            .on_progress(progress, jiff::Timestamp::now());
        if let Some(status) = reported {
            // Counts and an outcome, all a log may carry about mail.
            tracing::debug!(
                done = progress.fetched,
                total = progress.target,
                "sync progress announced"
            );
            announce_status(self.parts, &status);
        }
    }
}

/// The clock, not an RNG: this only has to stop clients retrying in lockstep.
fn entropy() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.subsec_nanos() as u64)
        .unwrap_or(0)
}
