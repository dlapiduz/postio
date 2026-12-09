//! What owns Postio's store in the app's process: one app at a time opens it (Turso's exclusive
//! lock, one queue drainer) and starts a [`Host`] (ADR 0041).
//! Clients reach it only through `postio-client`'s [`Client`] from [`Host::connect`]; each has its
//! own selection, undo history, [`SharedState`] and [`Actions`], and commands from all run one at a
//! time in arrival order.
//! What a command changed is everybody's news; what it says about itself (notices, refusals) is its
//! sender's alone ([`is_feedback`]).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use postio_client::Client;
use postio_client::api::{Call, Disconnected, Transport};
use postio_client::protocol::{ClientId, ClientKind, Req, Resp};
use postio_core::bridge::{Bridge, EventHub, EventSink, event_channel};
use postio_core::dispatch::Dispatcher;
use postio_core::{Command, Event, EventEnvelope, InvocationId, SharedState, StateSnapshot};
use postio_session::Wiring;
use postio_session::actions::{self, Actions};
use postio_session::refresh;
use postio_storage::{BlobStore, Store};

pub use focus::{FocusHandle, FocusSetup};

/// Dropping it stops its runtime, and with it the engines.
pub struct Host {
    inner: Arc<Inner>,
    // Last: the runtime outlives everything spawned on it. `None` for a host
    // over a wiring whose runtime somebody else holds ([`Host::over`]).
    _bridge: Option<Bridge>,
}

struct Inner {
    wiring: Wiring,
    offers: Mutex<HashMap<String, Option<postio_account::discovery::JmapOffer>>>,
    oauth_offers: Mutex<HashMap<String, postio_account::discovery::OAuthOffer>>,
    sign_ins: Mutex<HashMap<String, SignIn>>,
    hub: EventSink,
    clients: Mutex<HashMap<ClientId, Entry>>,
    next_client: AtomicU64,
    queue: async_channel::Sender<Queued>,
    notify: Mutex<postio_config::SyncConfig>,
    engines: Engines,
    focus: Mutex<Option<FocusHandle>>,
    suggest_stamp: std::sync::atomic::AtomicU64,
    config_path: Mutex<Option<std::path::PathBuf>>,
    contacts_moved: std::sync::atomic::AtomicBool,
    treatments_moved: std::sync::atomic::AtomicBool,
    asked_bodies: Arc<reading::AskedBodies>,
    links: Arc<reading::Links>,
    calendars: postio_session::calendar_sync::Polling,
    places: Arc<LatestPlaceWins>,
    #[cfg(feature = "test-support")]
    searches_in_flight: AtomicU64,
    #[cfg(feature = "test-support")]
    body_requests_in_flight: Arc<(AtomicU64, tokio::sync::Notify)>,
    #[cfg(feature = "test-support")]
    ceiling_passes: tokio::sync::watch::Sender<u64>,
    #[cfg(feature = "test-support")]
    auto_empty_passes: tokio::sync::watch::Sender<u64>,
}

#[derive(Default)]
struct LatestPlaceWins {
    asked: AtomicU64,
    landed: tokio::sync::Mutex<u64>,
}

#[cfg(feature = "test-support")]
struct SearchProbe<'a>(&'a AtomicU64);

#[cfg(feature = "test-support")]
impl SearchProbe<'_> {
    fn start(counter: &AtomicU64) -> SearchProbe<'_> {
        counter.fetch_add(1, Ordering::SeqCst);
        SearchProbe(counter)
    }
}

#[cfg(feature = "test-support")]
impl Drop for SearchProbe<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

#[cfg(feature = "test-support")]
struct InFlightGuard(Arc<(AtomicU64, tokio::sync::Notify)>);

#[cfg(feature = "test-support")]
impl InFlightGuard {
    fn start(counter: &Arc<(AtomicU64, tokio::sync::Notify)>) -> Self {
        counter.0.fetch_add(1, Ordering::SeqCst);
        Self(Arc::clone(counter))
    }
}

#[cfg(feature = "test-support")]
impl Drop for InFlightGuard {
    fn drop(&mut self) {
        if self.0.0.fetch_sub(1, Ordering::SeqCst) == 1 {
            self.0.1.notify_waiters();
        }
    }
}

type Engines = Arc<EngineTable>;

#[derive(Default)]
struct EngineTable {
    running: Mutex<HashMap<postio_model::AccountId, postio_runtime::Engine>>,
    /// A request waits in an engine's memory, so a new engine starts without the old one's; what
    /// was asked is asked again ([`adopt`], #1986).
    asked: Arc<reading::AskedBodies>,
    /// Held while engines start, so two simultaneous asks cannot both find none running.
    starting: tokio::sync::Mutex<()>,
    #[cfg(feature = "test-support")]
    sync_starts_in_flight: Arc<(AtomicU64, tokio::sync::Notify)>,
}

#[derive(Clone)]
struct Entry {
    kind: ClientKind,
    state: SharedState,
    verbs: Arc<Dispatcher>,
    actions: Actions,
    sink: EventSink,
    outbox: async_channel::Sender<EventEnvelope>,
    /// Stopped when the client leaves: the hub never closes a subscription on its own.
    tasks: Vec<tokio::task::AbortHandle>,
    drafts: compose::DraftWriter,
}

/// From nothing, every account starts together under the connection budget's judgement; later, each
/// missing one joins.
/// An account never gets a second engine.
async fn start_sync(wiring: Wiring, engines: Engines) {
    let _starting = engines.starting.lock().await;
    let accounts = match wiring.database.read().await {
        Ok(connection) => postio_storage::repository::AccountRepository::new(&connection)
            .list_enabled()
            .await
            .unwrap_or_else(|error| {
                tracing::error!(%error, "cannot read the accounts: {error}");
                Vec::new()
            }),
        Err(error) => {
            tracing::error!(%error, "cannot read the accounts: {error}");
            Vec::new()
        }
    };
    if accounts.is_empty() {
        return;
    }
    let running = engines.running.lock().expect("never poisoned").len();
    if running == 0 {
        match postio_session::engine::start_all(&accounts, &wiring).await {
            Ok(started) => {
                for (account, engine) in started {
                    adopt(&wiring, &engines, account, engine);
                }
            }
            Err(refusal) => {
                tracing::error!(%refusal, "not starting the sync engines: {refusal}");
            }
        }
        return;
    }
    let total = accounts.len();
    for account in accounts {
        if engines
            .running
            .lock()
            .expect("never poisoned")
            .contains_key(&account.id)
        {
            continue;
        }
        match postio_session::engine::start_joining(&account, total, &wiring).await {
            Ok(Some(engine)) => adopt(&wiring, &engines, account.id, engine),
            Ok(None) => {}
            Err(refusal) => {
                tracing::error!(%refusal, "not starting an account's sync: {refusal}");
            }
        }
    }
}

fn adopt(
    wiring: &Wiring,
    engines: &Engines,
    account: postio_model::AccountId,
    engine: postio_runtime::Engine,
) {
    postio_runtime::retain(engine.clone());
    wiring.engine.fill(account, engine.clone());
    let replaced = engines
        .running
        .lock()
        .expect("never poisoned")
        .insert(account, engine);
    if let Some(old) = replaced {
        // Two engines on one account would hold two connections, poll twice and drain one queue
        // twice.
        postio_runtime::retire(old);
        // What the old engine had queued went with it; ask again, or the host would take the ask as
        // standing for a minute.
        for message in engines.asked.forget_account(account) {
            wiring
                .events
                .emit(Event::BodyReachable { account, message });
        }
    }
}

async fn start_engine_for(wiring: &Wiring, engines: &Engines, address: &str) {
    let Ok(connection) = wiring.database.read().await else {
        return;
    };
    let account = postio_storage::repository::AccountRepository::new(&connection)
        .list()
        .await
        .ok()
        .and_then(|accounts| {
            accounts
                .into_iter()
                .find(|account| account.address.address.eq_ignore_ascii_case(address))
        });
    if let Some(account) = account
        && let Some(engine) = postio_session::engine::start(&account, wiring)
    {
        adopt(wiring, engines, account.id, engine);
    }
}

/// Progress is [`Event::BackfillProgress`] on the account's own id: one progress channel, not two
/// (#981).
async fn rebuild(database: Store, events: EventSink, account: postio_model::AccountId) {
    let rebuilt = postio_session::reindex_account(&database, account, |done, total| {
        events.emit(Event::BackfillProgress {
            account,
            done,
            total,
            footprint: None,
        });
    });
    if let Err(error) = rebuilt.await {
        tracing::warn!(%error, "could not rebuild an account's local search index");
    }
}

fn done(written: Result<(), postio_model::listing::StoreError>) -> Resp {
    written.map_or_else(Resp::Failed, |()| Resp::Done)
}

struct SignIn {
    cancel: postio_account::cancel::CancelToken,
    done: tokio::sync::watch::Receiver<Option<Result<(), String>>>,
}

/// Opens nothing: reports the URL to the asking frontend, which opens it only when the person does.
struct Announcer(Mutex<Option<tokio::sync::oneshot::Sender<postio_account::oauth::Url>>>);

impl postio_account::oauth::BrowserOpener for Announcer {
    fn open(&self, url: &postio_account::oauth::Url) -> std::io::Result<()> {
        if let Some(announce) = self.0.lock().expect("never poisoned").take() {
            let _ = announce.send(url.clone());
        }
        Ok(())
    }
}

enum InOrder {
    Answered(Resp),
    Later(Req),
    /// A draft write, which must not overtake the one before it.
    Pending(std::pin::Pin<Box<dyn std::future::Future<Output = Resp> + Send>>),
}

struct Queued {
    client: ClientId,
    command: Command,
    aim: StateSnapshot,
    invocation: Option<InvocationId>,
    matching: Option<Matching>,
}

struct Matching {
    account: postio_model::AccountScope,
    query: postio_search::ParsedQuery,
    except: Vec<postio_model::MessageId>,
}

pub fn is_feedback(event: &Event) -> bool {
    matches!(
        event,
        Event::ActionCompleted { .. }
            | Event::UndoPerformed { .. }
            | Event::CommandRejected { .. }
            | Event::Error { .. }
            | Event::InvocationFinished { .. }
    )
}

/// The work is I/O-bound command handling, and every idle worker is another malloc arena kept after
/// a burst (#1502).
const WORKER_THREADS: usize = 2;

/// Bounded rather than tokio's default of 512 in a burst.
const BLOCKING_THREADS: usize = 8;

fn verbs(wiring: &Wiring, state: &SharedState) -> Dispatcher {
    verbs_over(wiring, state, actions_for(wiring, state))
}

/// Kept beside its dispatcher so the host can read its undo stack without running a command.
fn actions_for(wiring: &Wiring, state: &SharedState) -> Actions {
    Actions::new(wiring.database.clone(), state.clone())
        .with_blob_store(wiring.blobs.clone())
        .with_focus(wiring.focus.clone())
}

fn verbs_over(wiring: &Wiring, state: &SharedState, actions: Actions) -> Dispatcher {
    let builder = actions::wire(Dispatcher::builder(), actions);
    refresh::wire(
        builder,
        wiring.engine.clone(),
        wiring.database.clone(),
        state.clone(),
    )
    .build()
}

impl Host {
    pub fn start(
        database: Store,
        blobs: BlobStore,
        configure: impl FnOnce(Wiring) -> Wiring,
    ) -> Result<Host, String> {
        let hub = EventHub::new();
        let engine = refresh::EngineSlot::default();
        let host_state = SharedState::default();
        let host_verbs = refresh::wire(
            actions::wire(
                Dispatcher::builder(),
                Actions::new(database.clone(), host_state.clone()),
            ),
            engine.clone(),
            database.clone(),
            host_state,
        )
        .build();
        let bridge = Bridge::builder()
            .worker_threads(WORKER_THREADS)
            .max_blocking_threads(BLOCKING_THREADS)
            .build_with_events(host_verbs, hub.sink())
            .map_err(|error| format!("Postio could not start its runtime: {error}"))?;
        let wiring = configure(Wiring {
            engine,
            ..Wiring::new(
                database,
                blobs,
                bridge.handle(),
                hub.sink(),
                bridge.commands(),
            )
        });

        Ok(Host::serving(wiring, hub.sink(), Some(bridge)))
    }

    /// `Err` is a sentence for a person and the way past it: a keyring that will not answer, a
    /// store another Postio has open (trying again gets past), or a schema no migration reaches
    /// (only starting over does). `report` hears each wait before it starts. Blocks the calling
    /// thread.
    pub fn open(
        config_path: Option<&std::path::Path>,
        secrets: Arc<dyn postio_account::secret::SecretStore>,
        report: &dyn Fn(postio_ui::list_state::Waiting),
    ) -> Result<Host, postio_session::Refusal> {
        Host::open_at(
            config_path,
            &postio_session::paths::store_path(),
            secrets,
            report,
        )
    }

    /// For a suite that needs a store per case, which a process-wide `POSTIO_STORE` cannot give.
    pub fn open_at(
        config_path: Option<&std::path::Path>,
        store: &std::path::Path,
        secrets: Arc<dyn postio_account::secret::SecretStore>,
        report: &dyn Fn(postio_ui::list_state::Waiting),
    ) -> Result<Host, postio_session::Refusal> {
        use postio_session::Refusal;
        use postio_ui::list_state::Waiting;

        report(Waiting::Keyring);
        let key = postio_session::store_key_blocking(secrets.as_ref())
            .map_err(|error| postio_session::key_refusal(&error))?;
        let (database, blobs) = {
            // Its own runtime, dropped before the host's exists: opening the store is async and
            // nothing else is running to host it.
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
                .map_err(|error| {
                    Refusal::try_again(format!(
                        "Postio could not start the worker that opens its store: {error}"
                    ))
                })?;
            runtime.block_on(postio_session::open_store_at_reporting(
                store,
                &key,
                &|stage| {
                    report(match stage {
                        postio_session::Opening::Store => Waiting::Store,
                        postio_session::Opening::Migrating => Waiting::Migrating,
                        postio_session::Opening::Indexing => Waiting::Indexing,
                    })
                },
            ))?
        };

        let sync_config = config_path
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|text| postio_config::Config::from_toml_str(&text).ok())
            .map(|config| config.sync)
            .unwrap_or_default();
        let mailbox_roles = config_path
            .map(postio_session::mailbox_roles_at)
            .unwrap_or_default();
        let storage_ceiling = config_path.and_then(postio_session::storage_ceiling_at);
        let gnupg_keyring = config_path
            .and_then(|path| postio_config::Config::load_from_path(path).ok())
            .is_some_and(|config| config.signatures.gnupg_keyring);

        let host = Host::start(database, blobs, |wiring| {
            wiring
                .with_mailbox_roles(mailbox_roles)
                .with_backfill(postio_session::backfill_policy(&sync_config))
                .with_watch(postio_session::watch_policy(&sync_config))
                .with_storage_ceiling(storage_ceiling)
                .with_gnupg_keyring(gnupg_keyring)
                .with_auto_empty(postio_core::retention::AutoEmpty {
                    junk_days: sync_config.empty_junk_after_days,
                    trash_days: sync_config.empty_trash_after_days,
                })
                .with_secrets(secrets)
        })
        .map_err(Refusal::try_again)?;
        host.notify_with(sync_config);
        *host.inner.config_path.lock().expect("never poisoned") =
            config_path.map(std::path::Path::to_path_buf);
        Ok(host)
    }

    pub fn read_config_at(&self, path: std::path::PathBuf) {
        *self.inner.config_path.lock().expect("never poisoned") = Some(path);
    }

    /// A wiring whose events go to a single reader rather than a hub still has its store served;
    /// its clients hear only what their own commands say about themselves.
    pub fn over(wiring: Wiring) -> Host {
        let hub = wiring.events.clone();
        Host::serving(wiring, hub, None)
    }

    fn serving(wiring: Wiring, hub: EventSink, bridge: Option<Bridge>) -> Host {
        let (queue, commands) = async_channel::unbounded::<Queued>();
        let engines = Engines::default();
        let calendars = postio_session::calendar_sync::spawn(
            wiring.database.clone(),
            wiring.calendars.backends(),
            hub.clone(),
            false,
            Arc::new(jiff::Timestamp::now),
            &wiring.runtime,
        );
        let inner = Arc::new(Inner {
            wiring,
            hub,
            clients: Mutex::new(HashMap::new()),
            next_client: AtomicU64::new(1),
            queue,
            notify: Mutex::new(postio_config::SyncConfig::default()),
            asked_bodies: Arc::clone(&engines.asked),
            engines,
            focus: Mutex::new(None),
            suggest_stamp: std::sync::atomic::AtomicU64::new(0),
            config_path: Mutex::new(None),
            contacts_moved: std::sync::atomic::AtomicBool::new(false),
            treatments_moved: std::sync::atomic::AtomicBool::new(false),
            offers: Mutex::new(HashMap::new()),
            oauth_offers: Mutex::new(HashMap::new()),
            sign_ins: Mutex::new(HashMap::new()),
            links: Arc::default(),
            calendars,
            places: Arc::default(),
            #[cfg(feature = "test-support")]
            searches_in_flight: AtomicU64::new(0),
            #[cfg(feature = "test-support")]
            body_requests_in_flight: Arc::default(),
            #[cfg(feature = "test-support")]
            ceiling_passes: tokio::sync::watch::channel(0u64).0,
            #[cfg(feature = "test-support")]
            auto_empty_passes: tokio::sync::watch::channel(0u64).0,
        });
        let connecting = Arc::clone(&inner);
        inner.runtime().spawn(async move {
            let wiring = &connecting.wiring;
            let connected = wiring
                .calendars
                .load(&wiring.database, wiring.secrets.as_ref())
                .await;
            if connected > 0 {
                connecting.calendars.sync_now();
            }
        });
        let pump = Arc::clone(&inner);
        inner.runtime().spawn(async move {
            while let Ok(queued) = commands.recv().await {
                pump.run(queued).await;
            }
        });
        // Heard once for the host, not per client: the word is kept before the panes are told to
        // read again.
        if let Some(news) = inner.hub.subscribe("host:links") {
            let links = Arc::clone(&inner.links);
            let hub = inner.hub.clone();
            inner.runtime().spawn(async move {
                while let Some(envelope) = news.next_tracked().await {
                    if let Event::ConnectionChanged { account, state } = envelope.event {
                        for message in links.changed(account, state) {
                            hub.emit(Event::BodyReachable { account, message });
                        }
                    }
                }
            });
        }
        Host {
            inner,
            _bridge: bridge,
        }
    }

    pub fn notify_with(&self, config: postio_config::SyncConfig) {
        *self.inner.notify.lock().expect("never poisoned") = config;
    }

    /// Read on the host's runtime; the answer is awaited anywhere.
    pub fn notification(
        &self,
        mailbox: postio_model::MailboxId,
        messages: Vec<postio_model::MessageId>,
        attention: postio_ui::notify::Attention,
    ) -> impl std::future::Future<Output = Option<postio_ui::notify::Notification>> + Send + 'static
    {
        let inner = Arc::clone(&self.inner);
        let deciding = self.inner.runtime().spawn(async move {
            let config = inner.notify.lock().expect("never poisoned").clone();
            notify::decide_arrival(
                &inner.wiring.database,
                inner.wiring.store.as_ref(),
                &config,
                mailbox,
                &messages,
                attention,
            )
            .await
        });
        async move { deciding.await.ok().flatten() }
    }

    /// Only about arrivals Focus's inbox still lists, never mail it filtered or held. `None` when
    /// none stayed.
    pub fn focus_notification(
        &self,
        mailbox: postio_model::MailboxId,
        messages: Vec<postio_model::MessageId>,
        attention: postio_ui::notify::Attention,
    ) -> impl std::future::Future<Output = Option<postio_ui::notify::Notification>> + Send + 'static
    {
        let inner = Arc::clone(&self.inner);
        let deciding = self.inner.runtime().spawn(async move {
            let stayed = async {
                let reader = inner.wiring.database.read().await?;
                postio_storage::repository::ThreadRepository::new(&reader)
                    .stayed_in_focus(mailbox, &messages)
                    .await
            };
            let stayed = stayed.await.unwrap_or_else(|error| {
                tracing::warn!(%error, "could not read which arrivals stayed in Focus");
                Vec::new()
            });
            if stayed.is_empty() {
                return None;
            }
            let config = inner.notify.lock().expect("never poisoned").clone();
            notify::decide_arrival(
                &inner.wiring.database,
                inner.wiring.store.as_ref(),
                &config,
                mailbox,
                &stayed,
                attention,
            )
            .await
        });
        async move { deciding.await.ok().flatten() }
    }

    pub fn wired(&self) -> Vec<postio_core::CommandId> {
        verbs(&self.inner.wiring, &SharedState::default())
            .wired()
            .collect()
    }

    pub fn wiring(&self) -> &Wiring {
        &self.inner.wiring
    }

    #[doc(hidden)]
    pub fn focus_enabled(&self) -> bool {
        self.inner.focus.lock().expect("never poisoned").is_some()
    }

    pub fn start_syncing(&self) {
        let wiring = self.inner.wiring.clone();
        let engines = Arc::clone(&self.inner.engines);
        #[cfg(feature = "test-support")]
        let guard = InFlightGuard::start(&engines.sync_starts_in_flight);
        self.inner.runtime().spawn(async move {
            #[cfg(feature = "test-support")]
            let _guard = guard;
            start_sync(wiring, engines).await
        });
    }

    pub fn start_idle_passes(&self) {
        #[cfg(not(feature = "test-support"))]
        maintenance::spawn_idle_passes(&self.inner.wiring);
        #[cfg(feature = "test-support")]
        maintenance::spawn_idle_passes_notifying(
            &self.inner.wiring,
            self.inner.auto_empty_passes.clone(),
        );
    }

    /// Delayed so the first frontend's first pages have the runtime to themselves (#1604).
    pub fn start_idle_passes_after(&self, delay: std::time::Duration) {
        let wiring = self.inner.wiring.clone();
        self.inner.runtime().spawn(async move {
            tokio::time::sleep(delay).await;
            maintenance::spawn_idle_passes(&wiring);
        });
    }

    pub fn runtime(&self) -> tokio::runtime::Handle {
        self.inner.runtime().clone()
    }

    /// Engines first: they are the one thing still writing on threads of their own. Only this
    /// host's are stopped;
    /// a process with several hosts (a test suite) once stopped every one whenever one ended
    /// (#1976).
    pub fn stop(&self) {
        let engines: Vec<_> =
            std::mem::take(&mut *self.inner.engines.running.lock().expect("never poisoned"))
                .into_values()
                .collect();
        postio_runtime::stop(engines);
        self.close();
    }

    /// Kept apart so a test can close a host and launch the next session over the same store.
    pub(crate) fn close(&self) {
        self.keep_focus_mark();
        postio_session::blocking::now(postio_session::end_session(&self.inner.wiring.database));
    }

    pub fn connector(&self) -> Connector {
        Connector {
            inner: Arc::clone(&self.inner),
        }
    }

    pub fn connect(&self, kind: ClientKind) -> Client {
        let (id, events) = self.inner.join(kind);
        Client::new(Arc::new(Local {
            inner: Arc::clone(&self.inner),
            client: id,
            events,
        }))
    }
}

#[derive(Clone)]
pub struct Connector {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for Connector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Connector").finish_non_exhaustive()
    }
}

impl Connector {
    pub fn connect(&self, kind: ClientKind) -> Client {
        let (id, events) = self.inner.join(kind);
        Client::new(Arc::new(Local {
            inner: Arc::clone(&self.inner),
            client: id,
            events,
        }))
    }

    /// Shares the window's verbs, so what the agent does is on the window's undo stack and `u`
    /// there takes it back.
    /// With no window connected it is an ordinary client with its own undo. Answers the client, and
    /// whether it stands beside a window.
    pub fn connect_agent(&self) -> (Client, bool) {
        let window = self.inner.window();
        let beside = window.is_some();
        let (id, events) = self.inner.join_beside(ClientKind::Mcp, window);
        let client = Client::new(Arc::new(Local {
            inner: Arc::clone(&self.inner),
            client: id,
            events,
        }));
        (client, beside)
    }
}

impl Inner {
    fn runtime(&self) -> &tokio::runtime::Handle {
        &self.wiring.runtime
    }

    fn join(&self, kind: ClientKind) -> (ClientId, async_channel::Receiver<EventEnvelope>) {
        self.join_beside(kind, None)
    }

    fn window(&self) -> Option<Entry> {
        let clients = self.clients.lock().expect("never poisoned");
        clients
            .iter()
            .filter(|(_, entry)| {
                matches!(
                    entry.kind,
                    ClientKind::Focus | ClientKind::Ffi | ClientKind::Tui
                )
            })
            .max_by_key(|(id, _)| id.0)
            .map(|(_, entry)| entry.clone())
    }

    fn join_beside(
        &self,
        kind: ClientKind,
        beside: Option<Entry>,
    ) -> (ClientId, async_channel::Receiver<EventEnvelope>) {
        let id = ClientId(self.next_client.fetch_add(1, Ordering::Relaxed));
        let (state, actions, verbs) = match &beside {
            Some(window) => (
                window.state.clone(),
                window.actions.clone(),
                Arc::clone(&window.verbs),
            ),
            None => {
                let state = SharedState::default();
                let actions = actions_for(&self.wiring, &state);
                let verbs = Arc::new(verbs_over(&self.wiring, &state, actions.clone()));
                (state, actions, verbs)
            }
        };
        let also_told = beside.map(|window| window.outbox);
        let (outbox, events) = async_channel::unbounded::<EventEnvelope>();

        let label = format!("client:{kind:?}:{}", id.0).to_lowercase();
        // With events going to one reader there is no news to subscribe to.
        let everybody = self.hub.subscribe(&label);
        let to_client = outbox.clone();
        let asked_bodies = Arc::clone(&self.asked_bodies);
        let hearing = self.runtime().spawn(async move {
            let Some(everybody) = everybody else {
                return;
            };
            while let Some(envelope) = everybody.next_tracked().await {
                // A fetch that ended without the body ends the ask (#1985); only for the words: a
                // part refused says nothing of them.
                if let Event::BodyFailed {
                    message, sections, ..
                } = &envelope.event
                    && sections.holds_text()
                {
                    asked_bodies.failed(*message, std::time::Instant::now());
                }
                if to_client.send(envelope).await.is_err() {
                    return;
                }
            }
        });

        // What a client's verbs say about themselves goes to this client alone; what they changed
        // goes to everybody.
        let (sink, own) = event_channel();
        let hub = self.hub.clone();
        let own_outbox = outbox.clone();
        let sorting = self.runtime().spawn(async move {
            while let Some(envelope) = own.next_tracked().await {
                if is_feedback(&envelope.event) {
                    // The window an agent acts beside hears it too, untracked: the tracked send is
                    // the agent's to hear.
                    if let Some(window) = &also_told {
                        let _ = window
                            .send(EventEnvelope::untracked(envelope.event.clone()))
                            .await;
                    }
                    if own_outbox.send(envelope).await.is_err() {
                        return;
                    }
                } else {
                    let hub = match envelope.origin {
                        Some(origin) => hub.with_origin(origin),
                        None => hub.clone(),
                    };
                    hub.emit(envelope.event);
                }
            }
        });

        self.clients.lock().expect("never poisoned").insert(
            id,
            Entry {
                kind,
                state,
                verbs,
                actions,
                sink,
                outbox,
                tasks: vec![hearing.abort_handle(), sorting.abort_handle()],
                drafts: compose::DraftWriter::spawn(self.wiring.database.clone(), self.runtime()),
            },
        );
        self.calendars.shown(self.window().is_some());
        tracing::info!(client = id.0, ?kind, "a frontend connected");
        (id, events)
    }

    async fn calendar_sync(&self) -> Resp {
        match calendar::calendar_sync(&self.wiring.database, &self.calendars.troubles()).await {
            Ok(sync) => Resp::CalendarSync(sync),
            Err(error) => Resp::Failed(error),
        }
    }

    fn leave(&self, client: ClientId) {
        let entry = self.clients.lock().expect("never poisoned").remove(&client);
        if let Some(entry) = entry {
            for task in &entry.tasks {
                task.abort();
            }
            tracing::info!(client = client.0, kind = ?entry.kind, "a frontend left");
        }
        self.calendars.shown(self.window().is_some());
    }

    /// Commands answer in order: two keystrokes must run in order, and spawning each would let the
    /// second overtake the first.
    fn answer_in_order(&self, client: ClientId, request: Req) -> InOrder {
        match request {
            Req::Send(command, aim) => InOrder::Answered(self.enqueue(client, command, aim, None)),
            Req::SendTracked(command, aim) => {
                let invocation = InvocationId::next();
                InOrder::Answered(match self.enqueue(client, command, aim, Some(invocation)) {
                    Resp::Done => Resp::Tracked(invocation),
                    refused => refused,
                })
            }
            Req::SendMatching {
                command,
                account,
                query,
                except,
            } => InOrder::Answered(self.queue_command(Queued {
                client,
                command,
                aim: StateSnapshot::default(),
                invocation: None,
                matching: Some(Matching {
                    account,
                    query,
                    except,
                }),
            })),
            Req::NoteRemoved(mailbox, messages) => {
                self.wiring.store.note_removed(mailbox, messages);
                InOrder::Answered(Resp::Done)
            }
            Req::SetLastPlace(place) => {
                let turn = self.places.asked.fetch_add(1, Ordering::SeqCst) + 1;
                let places = Arc::clone(&self.places);
                let database = self.wiring.database.clone();
                InOrder::Pending(Box::pin(async move {
                    let mut landed = places.landed.lock().await;
                    if *landed > turn {
                        return Resp::Done;
                    }
                    *landed = turn;
                    match postio_session::last_place::set_last_place(&database, place).await {
                        Ok(()) => Resp::Done,
                        Err(error) => Resp::Failed(error),
                    }
                }))
            }
            Req::SaveDraft { generation, draft } => {
                let Some(entry) = self.entry(client) else {
                    return InOrder::Answered(Resp::Stopped);
                };
                let saved = entry.drafts.save(generation, *draft);
                InOrder::Pending(Box::pin(async move {
                    saved.await.map_or_else(Resp::Failed, Resp::DraftSaved)
                }))
            }
            Req::QueueSend {
                generation,
                draft,
                at,
            } => {
                let Some(entry) = self.entry(client) else {
                    return InOrder::Answered(Resp::Stopped);
                };
                let account = draft.account_id;
                let queued = entry.drafts.send(generation, *draft, at);
                // The row left Drafts for the Outbox, so everybody's list moved: the news goes to
                // the hub.
                let hub = self.hub.clone();
                InOrder::Pending(Box::pin(async move {
                    match queued.await {
                        Ok(queued) => {
                            if let Some(mailbox) = queued.drafts {
                                hub.emit(Event::MessageListChanged { account, mailbox });
                            }
                            Resp::Queued(queued)
                        }
                        Err(error) => Resp::Failed(error),
                    }
                }))
            }
            Req::DiscardDraft { generation, known } => {
                let Some(entry) = self.entry(client) else {
                    return InOrder::Answered(Resp::Stopped);
                };
                let discarded = entry.drafts.discard(generation, known);
                InOrder::Pending(Box::pin(async move {
                    discarded.await;
                    Resp::Done
                }))
            }
            other => InOrder::Later(other),
        }
    }

    fn entry(&self, client: ClientId) -> Option<Entry> {
        self.clients
            .lock()
            .expect("never poisoned")
            .get(&client)
            .cloned()
    }

    async fn run(&self, mut queued: Queued) {
        let Some(entry) = self.entry(queued.client) else {
            return;
        };
        if let Some(matching) = queued.matching.take() {
            // A whole search's selection is resolved here, on the command queue, as one target so
            // one undo takes it all back.
            // A match that cannot be walked aims at nothing, which the verb refuses aloud.
            let messages = match self.wiring.database.read().await {
                Ok(reader) => postio_session::search::matching(
                    &reader,
                    matching.account,
                    &matching.query,
                    &matching.except,
                )
                .await
                .unwrap_or_default(),
                Err(error) => {
                    tracing::warn!(%error, "no connection to walk the match with");
                    Vec::new()
                }
            };
            queued.command = queued
                .command
                .with_target(postio_core::MessageTarget::Messages(messages));
        }
        let (quiet, _) = event_channel();
        entry.state.update(&quiet, |app| {
            app.adopt(queued.aim);
            Vec::new()
        });
        let sink = match queued.invocation {
            Some(invocation) => entry.sink.with_origin(invocation),
            None => entry.sink.clone(),
        };
        tracing::debug!(
            client = queued.client.0,
            kind = ?entry.kind,
            command = %queued.command.id(),
            "running a command"
        );
        entry.verbs.dispatch(queued.command, sink).await;
    }

    async fn mute(&self, client: ClientId, thread: postio_model::ThreadId, muted: bool) -> Resp {
        let Some(entry) = self.entry(client) else {
            return Resp::Stopped;
        };
        match entry.actions.mute_thread(thread, muted, &entry.sink).await {
            Ok(()) => Resp::Done,
            Err(error) => Resp::Failed(postio_model::listing::StoreError::new(
                error.message().to_owned(),
            )),
        }
    }

    /// Nothing here waits on the network: a remote effect is a command, queued.
    async fn answer(&self, client: ClientId, request: Req) -> Resp {
        #[cfg(feature = "test-support")]
        let _search = matches!(&request, Req::Conversations { .. })
            .then(|| SearchProbe::start(&self.searches_in_flight));
        let request = match self.answer_in_order(client, request) {
            InOrder::Answered(answered) => return answered,
            InOrder::Pending(landing) => return landing.await,
            InOrder::Later(request) => request,
        };
        let store = &self.wiring.store;
        match request {
            Req::Send(..)
            | Req::SendTracked(..)
            | Req::SendMatching { .. }
            | Req::NoteRemoved(..)
            | Req::SetLastPlace(..)
            | Req::SaveDraft { .. }
            | Req::QueueSend { .. }
            | Req::DiscardDraft { .. } => {
                unreachable!("answered in order above")
            }
            Req::Recipients { account, prefix } => {
                Resp::Recipients(compose::recipients(&self.wiring.database, account, &prefix).await)
            }
            Req::ContactForAddress(address) => Resp::ContactFor(
                contacts::contact_for_address(&self.wiring.database, &address)
                    .await
                    .map(Box::new),
            ),
            Req::ContactGlance(address) => Resp::ContactGlance(
                contacts::contact_glance(&self.wiring.database, &address, jiff::Timestamp::now())
                    .await
                    .map(Box::new),
            ),
            Req::ContactsPage {
                tab,
                after,
                skip,
                limit,
            } => {
                match contacts::contacts_page(&self.wiring.database, tab, after, skip, limit).await
                {
                    Ok(page) => Resp::ContactsPage(page),
                    Err(error) => Resp::Failed(error),
                }
            }
            Req::AgendaPage { anchor, limit } => match calendar::agenda_page(
                &self.wiring.database,
                anchor,
                limit,
                &jiff::tz::TimeZone::system(),
                jiff::Timestamp::now(),
            )
            .await
            {
                Ok(page) => Resp::AgendaPage(page),
                Err(error) => Resp::Failed(error),
            },
            Req::Calendars => match calendar::calendars(&self.wiring.database).await {
                Ok(list) => Resp::Calendars(list),
                Err(error) => Resp::Failed(error),
            },
            Req::SetCalendarShown { calendar, shown } => {
                match calendar::set_calendar_shown(&self.wiring.database, calendar, shown).await {
                    Ok(list) => Resp::Calendars(list),
                    Err(error) => Resp::Failed(error),
                }
            }
            Req::SetCalendarReminder { calendar, minutes } => {
                match calendar::set_calendar_reminder(&self.wiring.database, calendar, minutes)
                    .await
                {
                    Ok(list) => Resp::Calendars(list),
                    Err(error) => Resp::Failed(error),
                }
            }
            Req::CalendarOffers => {
                match postio_session::calendar_servers::offers(&self.wiring.database).await {
                    Ok(offers) => Resp::CalendarOffers(offers),
                    Err(error) => {
                        Resp::Failed(postio_model::listing::StoreError::new(error.to_string()))
                    }
                }
            }
            Req::TurnOnCalendars(asked) => {
                let turned = self
                    .wiring
                    .calendars
                    .turn_on(
                        &self.wiring.database,
                        self.wiring.secrets.as_ref(),
                        self.wiring.discovery.as_ref(),
                        asked,
                    )
                    .await;
                if turned.is_ok() {
                    self.calendars.sync_now();
                }
                Resp::TurnedOn(turned)
            }
            Req::TurnOffCalendars(account) => match self
                .wiring
                .calendars
                .turn_off(&self.wiring.database, self.wiring.secrets.as_ref(), account)
                .await
            {
                Ok(()) => {
                    self.wiring.events.emit(postio_core::Event::CalendarChanged);
                    Resp::Done
                }
                Err(error) => Resp::Failed(error),
            },
            Req::CalendarSync => self.calendar_sync().await,
            Req::SnoozeReminder { event, starts, due } => {
                let reminder = postio_storage::repository::DueReminder {
                    event,
                    occurrence: starts,
                    due,
                    title: String::new(),
                };
                match postio_session::reminders::snooze(
                    &self.wiring.database,
                    &reminder,
                    jiff::Timestamp::now(),
                )
                .await
                {
                    Ok(()) => {
                        self.wiring.events.emit(postio_core::Event::CalendarChanged);
                        Resp::Done
                    }
                    Err(error) => Resp::Failed(error),
                }
            }
            Req::SyncCalendarsNow => {
                self.calendars.sync_now();
                self.calendar_sync().await
            }
            Req::SetCalendarDefault {
                calendar,
                default_for,
            } => match calendar::set_calendar_default(&self.wiring.database, calendar, default_for)
                .await
            {
                Ok(list) => Resp::Calendars(list),
                Err(error) => Resp::Failed(error),
            },
            Req::OccurrencesIn { from, to } => match calendar::occurrences_in(
                &self.wiring.database,
                from,
                to,
                &jiff::tz::TimeZone::system(),
                jiff::Timestamp::now(),
            )
            .await
            {
                Ok(found) => Resp::OccurrencesIn(found),
                Err(error) => Resp::Failed(error),
            },
            Req::EventConflict(event) => {
                match calendar::event_conflict(&self.wiring.database, event).await {
                    Ok(found) => Resp::EventConflict(found.map(Box::new)),
                    Err(error) => Resp::Failed(error),
                }
            }
            Req::ResolveConflict { event, resolution } => match calendar::resolve_conflict(
                &self.wiring.database,
                event,
                &resolution,
                &jiff::tz::TimeZone::system(),
                jiff::Timestamp::now(),
            )
            .await
            {
                Ok(()) => Resp::Done,
                Err(error) => Resp::Failed(error),
            },
            Req::Clashes(query) => match calendar::clashes(
                &self.wiring.database,
                query,
                &jiff::tz::TimeZone::system(),
                jiff::Timestamp::now(),
            )
            .await
            {
                Ok(found) => Resp::Clashes(found),
                Err(error) => Resp::Failed(error),
            },
            Req::EventSearch { text, limit } => match calendar::search_events(
                &self.wiring.database,
                &text,
                &jiff::tz::TimeZone::system(),
                jiff::Timestamp::now(),
                limit,
            )
            .await
            {
                Ok(found) => Resp::EventSearch {
                    entries: found.entries,
                    ignored: found.ignored,
                },
                Err(error) => Resp::Failed(error),
            },
            Req::CalendarWindow => match calendar::calendar_window(&self.wiring.database).await {
                Ok(state) => Resp::CalendarWindow(state),
                Err(error) => Resp::Failed(error),
            },
            Req::LastPlace => {
                match postio_session::last_place::last_place(&self.wiring.database).await {
                    Ok(place) => Resp::LastPlace(place),
                    Err(error) => Resp::Failed(error),
                }
            }
            Req::SetCalendarWindow(state) => {
                match calendar::set_calendar_window(&self.wiring.database, state).await {
                    Ok(()) => Resp::Done,
                    Err(error) => Resp::Failed(error),
                }
            }
            Req::EventDetail(cursor) => {
                match calendar::event_detail(&self.wiring.database, cursor).await {
                    Ok(detail) => Resp::EventDetail(detail.map(Box::new)),
                    Err(error) => Resp::Failed(error),
                }
            }
            Req::ContactsFiltered { tab, text, cap } => {
                match contacts::contacts_filtered(&self.wiring.database, tab, &text, cap).await {
                    Ok(rows) => Resp::ContactsFiltered(rows),
                    Err(error) => Resp::Failed(error),
                }
            }
            Req::ContactsOverview => match contacts::contacts_overview(&self.wiring.database).await
            {
                Ok(overview) => Resp::ContactsOverview(overview),
                Err(error) => Resp::Failed(error),
            },
            Req::ContactCard(person) => {
                match contacts::contact_card(&self.wiring.database, person, jiff::Timestamp::now())
                    .await
                {
                    Ok(card) => Resp::ContactCard(card.map(Box::new)),
                    Err(error) => Resp::Failed(error),
                }
            }
            Req::ContactsSyncPlan {
                records,
                scope,
                mode,
            } => {
                match contacts::contacts_sync_plan(&self.wiring.database, &records, scope, mode)
                    .await
                {
                    Ok(plan) => Resp::ContactsSyncPlan(Box::new(plan)),
                    Err(reason) => Resp::Failed(postio_model::listing::StoreError::new(reason)),
                }
            }
            Req::ContactsSyncBringIn {
                records,
                scope,
                mode,
                shown,
            } => {
                match contacts::contacts_sync_bring_in(
                    &self.wiring.database,
                    &records,
                    scope,
                    mode,
                    shown,
                )
                .await
                {
                    Ok(done) => {
                        self.hub.emit(Event::ContactsChanged {
                            names_changed: true,
                        });
                        Resp::ContactsBroughtIn(Box::new(done))
                    }
                    Err(reason) => Resp::Failed(postio_model::listing::StoreError::new(reason)),
                }
            }
            Req::ContactsImport(bytes) => {
                match contacts::import_vcards(&self.wiring.database, &bytes).await {
                    Ok(summary) => {
                        self.hub.emit(Event::ContactsChanged {
                            names_changed: true,
                        });
                        Resp::ContactsImported(Box::new(summary))
                    }
                    Err(reason) => Resp::Failed(postio_model::listing::StoreError::new(reason)),
                }
            }
            Req::ContactsExport => match contacts::export_vcards(
                &self.wiring.database,
                contacts::ExportScope::View(postio_model::ContactView::Written),
            )
            .await
            {
                Ok((text, count)) => Resp::ContactsExported(text, count),
                Err(reason) => Resp::Failed(postio_model::listing::StoreError::new(reason)),
            },
            Req::ContactReview(first) => {
                Resp::ContactReview(contacts::contact_review(&self.wiring.database, &first).await)
            }
            Req::ContactPosition(person, tab) => Resp::ContactPosition(
                contacts::contact_position(&self.wiring.database, person, tab).await,
            ),
            Req::ContactMergeOf(ids) => Resp::ContactMergeOf(
                contacts::contact_merge_of(&self.wiring.database, &ids)
                    .await
                    .map(Box::new),
            ),
            Req::ContactSuggestions => {
                Resp::ContactSuggestions(contacts::contact_suggestions(&self.wiring.database).await)
            }
            Req::ContactSuggestionSet(which, on) => {
                match contacts::set_contact_suggestion(&self.wiring.database, which, on).await {
                    Ok(switches) => {
                        self.hub.emit(Event::ContactsChanged {
                            names_changed: false,
                        });
                        Resp::ContactSuggestions(switches)
                    }
                    Err(reason) => Resp::Failed(postio_model::listing::StoreError::new(reason)),
                }
            }
            Req::ContactSeen(person) => {
                Resp::ContactSeen(contacts::contact_seen(&self.wiring.database, person).await)
            }
            Req::ContactGroups => {
                match contacts::contact_group_names(&self.wiring.database).await {
                    Ok(names) => Resp::ContactGroups(names),
                    Err(error) => Resp::Failed(error),
                }
            }
            Req::RecipientDirectory(account) => Resp::RecipientDirectory(
                compose::recipient_directory(&self.wiring.database, account).await,
            ),
            Req::Correspondents(account) => {
                Resp::Correspondents(compose::correspondents(&self.wiring.database, account).await)
            }
            Req::Labels(account) => {
                Resp::Labels(compose::labels(&self.wiring.database, account).await)
            }
            Req::LabelCounts(account) => {
                Resp::LabelCounts(compose::label_counts(&self.wiring.database, account).await)
            }
            Req::CreateLabel { account, name } => {
                Resp::Label(compose::create_label(&self.wiring.database, account, &name).await)
            }
            Req::ThreadLabels(threads) => {
                Resp::ThreadLabels(compose::thread_labels(&self.wiring.database, &threads).await)
            }
            Req::UndoTop => match self.entry(client) {
                Some(entry) => Resp::UndoTop(entry.actions.peek_description()),
                None => Resp::Stopped,
            },
            Req::NeedsYou { now } => compose::needs_you(&self.wiring.database, now)
                .await
                .map_or_else(Resp::Failed, Resp::NeedsYou),
            Req::FocusCounts => compose::focus_counts(&self.wiring.database)
                .await
                .map_or_else(Resp::Failed, Resp::FocusCounts),
            Req::ReplySource(message) => Resp::ReplySource(
                compose::reply_source(&self.wiring.database, message)
                    .await
                    .map(Box::new),
            ),
            Req::DraftBehind(message) => Resp::Draft(
                compose::draft_behind(&self.wiring.database, message)
                    .await
                    .map(Box::new),
            ),
            Req::DraftById(draft) => Resp::Draft(
                compose::draft_by_id(&self.wiring.database, draft)
                    .await
                    .map(Box::new),
            ),
            Req::CancelSend(draft) => Resp::Draft(
                compose::cancel_queued_send(&self.wiring.database, draft)
                    .await
                    .map(Box::new),
            ),
            Req::SendFailure(draft) => {
                Resp::SendFailure(compose::why_the_send_failed(&self.wiring.database, draft).await)
            }
            Req::DefaultSignature { account, selected } => Resp::Signature(
                compose::default_signature(&self.wiring.database, account, selected).await,
            ),
            Req::AttachmentBytes(blob) => {
                let blobs = self.wiring.blobs.clone();
                let read = tokio::task::spawn_blocking(move || compose::blob_bytes(&blobs, &blob))
                    .await
                    .ok()
                    .flatten();
                Resp::Bytes(read)
            }
            Req::RecoverDraft(account) => Resp::Draft(
                compose::recover(&self.wiring.database, account)
                    .await
                    .map(Box::new),
            ),
            Req::Attach { path, mime_type } => {
                let blobs = self.wiring.blobs.clone();
                let stored = tokio::task::spawn_blocking(move || {
                    let mime_type = mime_type.unwrap_or_else(|| compose::guess_mime_type(&path));
                    compose::attach_file(&blobs, &path, mime_type)
                })
                .await
                .ok()
                .flatten();
                Resp::Attached(stored)
            }
            Req::Search(search) => Resp::Found(self.search(search).await),
            Req::SearchPage {
                account,
                query,
                mailboxes,
                newest_first,
                offset,
                limit,
            } => Resp::SearchPage(
                self.search_page(account, &query, &mailboxes, newest_first, offset, limit)
                    .await,
            ),
            Req::MailStats {
                account,
                query,
                mailboxes,
                group_by,
                groups,
            } => Resp::Stats(
                self.mail_stats(account, &query, &mailboxes, group_by, groups)
                    .await,
            ),
            Req::SearchHits {
                account,
                query,
                scope,
                order,
                snippets,
            } => Resp::Hits(
                search::hits(
                    &self.wiring.database,
                    account,
                    &query,
                    scope,
                    order,
                    snippets as usize,
                )
                .await
                .map(|results| Box::new(postio_client::protocol::Hits(results))),
            ),
            Req::Facets {
                account,
                query,
                scope,
            } => Resp::Facets(search::facets(&self.wiring.database, account, &query, scope).await),
            Req::Conversations {
                account,
                query,
                order,
                offset,
                limit,
            } => Resp::Conversations(
                self.conversations(account, &query, order, offset, limit)
                    .await
                    .map(|found| Box::new(postio_client::protocol::Conversations(found))),
            ),
            Req::Passages {
                query,
                hits,
                first_line,
            } => Resp::Passages(
                search::passages(&self.wiring.database, &query, &hits, first_line).await,
            ),
            Req::ConversationMatches { query, key } => Resp::Matches(
                search::conversation_matches(&self.wiring.database, &query, key).await,
            ),
            Req::Files {
                account,
                query,
                offset,
                limit,
            } => Resp::Files(
                search::files(&self.wiring.database, account, &query, offset, limit).await,
            ),
            Req::People {
                account,
                query,
                offset,
                limit,
            } => Resp::People(
                search::people(&self.wiring.database, account, &query, offset, limit).await,
            ),
            Req::AttachmentCopy { attachment, dir } => Resp::Path(
                parts::local_copy(&self.wiring.database, &self.wiring.blobs, attachment, &dir)
                    .await,
            ),
            Req::Relaxations {
                account,
                query,
                today,
            } => Resp::Relaxed(
                search::relaxations(&self.wiring.database, account, &query, today).await,
            ),
            Req::Suggest {
                account,
                prefix,
                field,
            } => Resp::Suggestions(Box::new(
                search::suggest(&self.wiring.database, account, &prefix, field).await,
            )),
            Req::RecentSearches => search::recent(&self.wiring.database)
                .await
                .map_or_else(Resp::Failed, Resp::Recent),
            Req::RememberSearch {
                query,
                hits,
                capped,
            } => done(search::remember(&self.wiring.database, &query, hits, capped).await),
            Req::ForgetSearch(query) => done(search::forget(&self.wiring.database, &query).await),
            Req::MarkSeen(key) => done(search::mark_seen(&self.wiring.database, &key).await),
            Req::SavedCounts {
                account,
                today,
                searches,
            } => Resp::SavedCounts(
                search::saved_counts(&self.wiring.database, account, today, &searches).await,
            ),
            Req::StoredBody(message) => {
                Resp::StoredBody(search::stored_body(&self.wiring.database, message).await)
            }
            Req::ExportMessages(messages) => match self.export_messages(&messages).await {
                Ok(written) => Resp::Exported(written),
                Err(reason) => Resp::Failed(postio_model::listing::StoreError::new(reason)),
            },
            Req::Account(op) => match self.account(op).await {
                Ok(()) => Resp::Done,
                Err(error) => Resp::Failed(error),
            },
            Req::BeginOAuth { submission, then } => match self.begin_oauth(*submission, then).await
            {
                Ok(consent) => Resp::Consent(Box::new(consent)),
                Err(sentence) => Resp::Failed(postio_model::listing::StoreError::new(sentence)),
            },
            Req::FinishOAuth(address) => match self.finish_oauth(&address).await {
                Ok(()) => Resp::Done,
                Err(sentence) => Resp::Failed(postio_model::listing::StoreError::new(sentence)),
            },
            Req::CancelOAuth(address) => {
                if let Some(sign_in) = self
                    .sign_ins
                    .lock()
                    .expect("never poisoned")
                    .get(&address.to_ascii_lowercase())
                {
                    sign_in.cancel.cancel();
                }
                Resp::Done
            }
            Req::Discover { address, stop } => {
                Resp::Onboarding(Box::new(self.discover(&address, stop).await))
            }
            Req::AddAccount { submission, then } => match self.add_account(*submission, then).await
            {
                Ok(()) => Resp::Done,
                Err(sentence) => Resp::Failed(postio_model::listing::StoreError::new(sentence)),
            },
            Req::AccountSettings { weights } => settings::accounts(&self.wiring.database, weights)
                .await
                .map_or_else(Resp::Failed, Resp::AccountSettings),
            Req::EditAccount(account, field) => {
                done(settings::edit(&self.wiring.database, account, field).await)
            }
            Req::SaveSignature {
                account,
                signature,
                name,
                text,
            } => done(
                settings::save_signature(&self.wiring.database, account, signature, &name, &text)
                    .await,
            ),
            Req::DeleteSignature(signature) => {
                done(settings::delete_signature(&self.wiring.database, signature).await)
            }
            Req::RebuildIndex(account) => {
                self.rebuild_index(account).await;
                Resp::Done
            }
            Req::EgressLog(limit) => settings::egress(&self.wiring.database, limit)
                .await
                .map_or_else(Resp::Failed, Resp::Egress),
            Req::PrivacyLog => settings::privacy(&self.wiring.database)
                .await
                .map_or_else(Resp::Failed, Resp::Privacy),
            Req::SetBackfillExcluded { mailbox, excluded } => {
                settings::set_backfill_excluded(&self.wiring.database, mailbox, excluded)
                    .await
                    .map_or_else(Resp::Failed, Resp::Mailboxes)
            }
            Req::OrientationSeen => settings::orientation_seen(&self.wiring.database)
                .await
                .map_or_else(Resp::Failed, Resp::Seen),
            Req::RetireOrientation => {
                done(settings::retire_orientation(&self.wiring.database).await)
            }
            Req::MoveRecent => settings::move_recent(&self.wiring.database)
                .await
                .map_or_else(Resp::Failed, Resp::MoveRecent),
            Req::NoteMove(mailbox) => {
                done(settings::note_move(&self.wiring.database, mailbox).await)
            }
            Req::SaveAccount {
                submission,
                backend,
            } => done(
                postio_session::onboarding::persist(
                    &self.wiring.database,
                    self.wiring.secrets.as_ref(),
                    &submission,
                    backend,
                )
                .await
                .map_err(postio_model::listing::StoreError::new),
            ),
            // POSTIO-CONSENT: the handler of `attach_remote_image`, the one
            // place a composer's request reaches the network, and only on
            // its press (spec 014 FR-031). `check-remote-image-fetch-site.py`
            // holds that this is fetch_remote_image's only caller.
            Req::AttachRemoteImage { draft, href } => {
                let blobs = self.wiring.blobs.clone();
                let images = Arc::clone(&self.wiring.images);
                let outcome = tokio::task::spawn_blocking(move || {
                    let Some(href) = postio_body::WebHref::parse(&href) else {
                        return Err(postio_ui::compose::RemoteRefusal::NotAnImage);
                    };
                    postio_session::attaching::fetch_remote_image(
                        images.as_ref(),
                        &blobs,
                        draft,
                        &href,
                        true,
                    )
                    .map_err(compose::remote_refusal)
                })
                .await
                .unwrap_or(Err(postio_ui::compose::RemoteRefusal::Unreachable(
                    "the download stopped".to_owned(),
                )));
                Resp::RemoteImage(outcome)
            }
            Req::InlineImage { bytes, mime_type } => {
                let blobs = self.wiring.blobs.clone();
                let stored = tokio::task::spawn_blocking(move || {
                    compose::inline_attachment(&blobs, bytes, &mime_type)
                })
                .await
                .ok()
                .flatten();
                Resp::Attached(stored)
            }
            Req::Page(page) => store
                .list_page(page)
                .await
                .map_or_else(Resp::Failed, Resp::Page),
            Req::Count(scope) => store
                .list_count(scope)
                .await
                .map_or_else(Resp::Failed, Resp::Count),
            Req::Rows(ids) => store
                .message_rows(ids)
                .await
                .map_or_else(Resp::Failed, Resp::Rows),
            Req::RowsIn(scope, ids) => store
                .rows_in(scope, ids)
                .await
                .map_or_else(Resp::Failed, Resp::ListRows),
            Req::Mailboxes(account) => store
                .mailboxes(account)
                .await
                .map_or_else(Resp::Failed, Resp::Mailboxes),
            // A removed account is gone for every frontend until the removal is undone or carried
            // out.
            Req::Accounts => match self.wiring.database.read().await {
                Ok(connection) => postio_storage::repository::AccountRepository::new(&connection)
                    .list()
                    .await
                    .map_or_else(
                        |error| Resp::Failed(postio_model::listing::StoreError::from(error)),
                        |accounts| {
                            Resp::Accounts(
                                accounts
                                    .into_iter()
                                    .filter(|account| !account.pending_deletion)
                                    .collect(),
                            )
                        },
                    ),
                Err(error) => Resp::Failed(postio_model::listing::StoreError::from(error)),
            },
            Req::Body(message) => self.body(message).await,
            Req::PrintMessages(message) => {
                match printing::messages(&self.wiring.database, message).await {
                    Ok(printed) => Resp::PrintMessages(Box::new(printed)),
                    Err(error) => Resp::Failed(error),
                }
            }
            Req::Conversation(thread) => self.conversation(thread).await,
            Req::Thread(thread) => match threads::view(&self.wiring.database, thread).await {
                Ok(view) => Resp::Thread(view.map(Box::new)),
                Err(error) => Resp::Failed(error),
            },
            Req::Mute(thread) => self.mute(client, thread, true).await,
            Req::Unmute(thread) => self.mute(client, thread, false).await,
            Req::Split(message) => match self.entry(client) {
                Some(entry) => match entry.actions.split_thread(message, &entry.sink).await {
                    Ok(thread) => Resp::Split(thread),
                    Err(error) => Resp::Failed(postio_model::listing::StoreError::new(
                        error.message().to_owned(),
                    )),
                },
                None => Resp::Stopped,
            },
            Req::MutedOf(threads) => match threads::muted_of(&self.wiring.database, &threads).await
            {
                Ok(muted) => Resp::Muted(muted),
                Err(error) => Resp::Failed(error),
            },
            Req::ForwardThread { thread, form } => forwarded(
                postio_session::thread_compose::forward_thread(
                    &self.wiring.database,
                    &self.wiring.blobs,
                    thread,
                    form,
                )
                .await,
            ),
            Req::SetForwardForm { draft, form } => forwarded(
                postio_session::thread_compose::set_forward_form(
                    &self.wiring.database,
                    &self.wiring.blobs,
                    *draft,
                    form,
                )
                .await,
            ),
            Req::ReplyToLatest { draft } => {
                match postio_session::thread_compose::reply_to_latest(&self.wiring.database, *draft)
                    .await
                {
                    Ok(draft) => Resp::Draft(Some(Box::new(draft))),
                    Err(reason) => Resp::Failed(postio_model::listing::StoreError::new(reason)),
                }
            }
            Req::Unsubscribe(message) => self.unsubscribe(message).await,
            Req::ListMail(message) => self.list_mail(message).await,
            Req::Parts(message) => {
                match parts::read_message(&self.wiring.database, message).await {
                    Ok(found) => Resp::Parts(found.attachments),
                    Err(reason) => Resp::Failed(postio_model::listing::StoreError::new(reason)),
                }
            }
            Req::SavePart {
                message,
                attachment,
                to,
            } => self.write_part(message, attachment, to).await,
            Req::OpenPart {
                message,
                attachment,
            } => match self.private_copy_path(message, attachment).await {
                Ok(to) => self.write_part(message, attachment, to).await,
                Err(reason) => Resp::Failed(postio_model::listing::StoreError::new(reason)),
            },
            Req::Readings { messages, offline } => {
                match reading::readings(&self.wiring.database, &messages, offline, &self.links)
                    .await
                {
                    Ok(read) => self.opened(read).await,
                    Err(error) => Resp::Failed(error),
                }
            }
            Req::ThreadReadings {
                thread,
                limit,
                offline,
            } => match reading::thread_readings(
                &self.wiring.database,
                thread,
                limit as usize,
                offline,
                &self.links,
            )
            .await
            {
                Ok(read) => self.opened(read).await,
                Err(error) => Resp::Failed(error),
            },
            Req::InlinePart {
                message,
                content_id,
            } => Resp::InlinePart(
                postio_session::reading::resolve_cid(
                    &self.wiring.database,
                    &self.wiring.blobs,
                    message,
                    &content_id,
                )
                .await,
            ),
            Req::SaveParts { message, parts } => {
                let failed = parts::save_parts(
                    &self.wiring.database,
                    &self.wiring.blobs,
                    self.engine_for_message(message).await,
                    &self.wiring.events,
                    message,
                    &parts,
                )
                .await;
                Resp::SavedParts(u32::try_from(failed).unwrap_or(u32::MAX))
            }
            Req::FetchBody(message) => {
                self.fetch_body(message).await;
                Resp::Done
            }
            Req::FetchCarried { message, parts } => {
                match self.fetch_carried(message, parts).await {
                    Ok(asked) => Resp::Carried(asked),
                    Err(why) => Resp::Failed(postio_model::listing::StoreError::new(why)),
                }
            }
            Req::StorageCeiling(max_bytes) => {
                #[cfg(not(feature = "test-support"))]
                maintenance::enforce_ceiling(&self.wiring, max_bytes);
                #[cfg(feature = "test-support")]
                maintenance::enforce_ceiling_notifying(
                    &self.wiring,
                    max_bytes,
                    self.ceiling_passes.clone(),
                );
                Resp::Done
            }
            Req::DraftCounts(account) => store
                .draft_counts(account)
                .await
                .map_or_else(Resp::Failed, Resp::DraftCounts),
            Req::DigestPreview { queries, since } => focus::rules::preview(self, &queries, since)
                .await
                .map_or_else(Resp::Failed, Resp::DigestPreview),
            Req::SaveDigestRule { replacing, rule } => {
                done(focus::rules::save(self, replacing, rule).await)
            }
            Req::TakeBackFilter { entry, kind } => done(
                match kind {
                    None => {
                        self.wiring
                            .focus
                            .pin(&self.wiring.database, &entry, false)
                            .await
                    }
                    Some(kind) => {
                        self.wiring
                            .focus
                            .stop_marker(&self.wiring.database, &entry, &kind, false)
                            .await
                    }
                }
                .map(|_| ())
                .map_err(postio_model::listing::StoreError::new),
            ),
            Req::Treatments => contacts::treatments(&self.wiring.database)
                .await
                .map_or_else(Resp::Failed, Resp::Treatments),
            Req::SetTreatment { address, treatment } => {
                let set =
                    contacts::set_treatment(&self.wiring.database, &address, treatment.as_deref())
                        .await;
                if set.is_ok() {
                    let _ = self.wiring.focus.load_contacts(&self.wiring.database).await;
                }
                done(set)
            }
            Req::DeleteDigestRule(name) => focus::rules::delete(self, name)
                .await
                .map_or_else(Resp::Failed, Resp::Count),
            Req::RawSource(message) => match parts::raw_source(
                &self.wiring.database,
                &self.wiring.blobs,
                self.engine_for_message(message).await,
                message,
            )
            .await
            {
                Ok(bytes) => Resp::RawSource(bytes),
                Err(reason) => Resp::Failed(postio_model::listing::StoreError::new(reason)),
            },
            Req::SourceView { message, offline } => {
                let engine = if offline {
                    None
                } else {
                    self.engine_for_message(message).await
                };
                let absent = match (offline, &engine) {
                    (true, _) => postio_ui::source::RawState::Offline,
                    (false, None) => postio_ui::source::RawState::Unreachable,
                    (false, Some(_)) => postio_ui::source::RawState::Fetching,
                };
                match source::view(&self.wiring.database, &self.wiring.blobs, message, absent).await
                {
                    Ok(opened) => {
                        if opened.fetch
                            && let Some(engine) = engine
                        {
                            tokio::spawn(async move {
                                if let Err(error) = engine.request_whole_message(message).await {
                                    tracing::warn!(
                                        message = message.get(),
                                        cause = %error.message(),
                                        "the source fetch was not queued"
                                    );
                                }
                            });
                        }
                        Resp::SourceView(Box::new(opened.view))
                    }
                    Err(reason) => Resp::Failed(postio_model::listing::StoreError::new(reason)),
                }
            }
            Req::ImportKeys(from) => match self.import_keys(from).await {
                Ok(imported) => Resp::Imported(imported),
                Err(reason) => Resp::Failed(postio_model::listing::StoreError::new(reason)),
            },
            Req::GnupgKeyring { on } => match self.write_gnupg_switch(on) {
                Err(reason) => Resp::Failed(postio_model::listing::StoreError::new(reason)),
                Ok(()) => match gnupg::sync(
                    &self.wiring.database,
                    &self.wiring.blobs,
                    gnupg::home_of_this_user().as_deref(),
                    on,
                )
                .await
                {
                    Ok(state) => Resp::GnupgKeyring(state),
                    Err(error) => {
                        Resp::Failed(postio_model::listing::StoreError::new(error.to_string()))
                    }
                },
            },
            Req::FollowUpsWaiting => compose::follow_ups_waiting(&self.wiring.database)
                .await
                .map_or_else(Resp::Failed, Resp::FollowUpsWaiting),
            Req::BillsDue => compose::bills_due(&self.wiring.database)
                .await
                .map_or_else(Resp::Failed, Resp::BillsDue),
            Req::OnTheWay { now } => compose::on_the_way(&self.wiring.database, now)
                .await
                .map_or_else(Resp::Failed, Resp::OnTheWay),
            Req::TodayWhy(messages) => focus::today_why(self, messages)
                .await
                .map_or_else(Resp::Failed, Resp::TodayWhy),
            Req::TodayOrder(messages) => focus::today_order(self, messages)
                .await
                .map_or_else(Resp::Failed, Resp::TodayOrder),
            Req::OrderReading(orders) => focus::order_reading(self, orders)
                .await
                .map_or_else(Resp::Failed, Resp::OrderReading),
            Req::ComposeCheck {
                account,
                text,
                answering,
                attached,
            } => Resp::ComposeCheck(
                focus::compose_check(self, account, text, answering, attached).await,
            ),
            Req::ComposeSubject { account, text } => {
                Resp::ComposeSubject(focus::compose_subject(self, account, text).await)
            }
            Req::DigestLikeThis(message) => focus::like_this(self, message)
                .await
                .map_or_else(Resp::Failed, Resp::DigestLikeThis),
            Req::DescribeImage(attachment) => focus::describe_image(self, attachment)
                .await
                .map_or_else(Resp::Failed, Resp::ImageDescription),
            Req::RulesFromWords(sentence) => focus::rules::from_words(self, sentence)
                .await
                .map_or_else(Resp::Failed, Resp::RulesFromWords),
            Req::ComingUp(now) => focus::event::coming_up(self, now)
                .await
                .map_or_else(Resp::Failed, Resp::ComingUp),
            Req::EventFromProse(message) => focus::event::from_prose(self, message)
                .await
                .map_or_else(Resp::Failed, Resp::EventFromProse),
            Req::ContactFromSignature(message) => {
                focus::event::contact_from_signature(self, message)
                    .await
                    .map_or_else(Resp::Failed, Resp::ContactFromSignature)
            }
            Req::SaveFilterRules(rules) => done(focus::rules::save_filter_rules(self, rules).await),
            Req::UnsaveFilterRules(rules) => {
                done(focus::rules::unsave_filter_rules(self, rules).await)
            }
            Req::SuggestReply { message, draft } => focus::suggest_reply(self, message, draft)
                .await
                .map_or_else(Resp::Failed, Resp::SuggestReply),
            Req::Rewrite { style, text } => focus::rewrite(self, style, text)
                .await
                .map_or_else(Resp::Failed, Resp::Rewrite),
            Req::CatchUp { away } => focus::catch_me_up(self, away)
                .await
                .map_or_else(Resp::Failed, Resp::CaughtUp),
            Req::AskMail { question, query } => focus::ask_mail(self, question, query)
                .await
                .map_or_else(Resp::Failed, Resp::AskedMail),
            Req::SuggestQuery {
                words,
                saved,
                stamp,
            } => Resp::SuggestedQuery(focus::suggest_query(self, words, saved, stamp).await),
            Req::ModelInput => Resp::ModelInput(focus::last_model_input(self)),
            Req::ThreadSummary(message) => focus::thread_summary(self, message)
                .await
                .map_or_else(Resp::Failed, Resp::ThreadSummary),
            Req::AttachmentSummary(attachment) => focus::attachment_summary(self, attachment)
                .await
                .map_or_else(Resp::Failed, Resp::AttachmentSummary),
            Req::DigestSummary(delivery) => focus::digest_summary(self, delivery)
                .await
                .map_or_else(Resp::Failed, Resp::DigestSummary),
            Req::EarlierAbout(message) => self.earlier_about(message).await,
            Req::Watched(message) => focus::watched(self, message)
                .await
                .map_or_else(Resp::Failed, Resp::Watched),
            Req::DismissWarning(message) => focus::dismiss_warning(self, message)
                .await
                .map_or_else(Resp::Failed, |()| Resp::Done),
            Req::CanTranslate => Resp::Translates(focus::can_translate(self)),
            Req::TranslateMessage { message, target } => {
                focus::translate_message(self, message, target).await
            }
            Req::TranslateReply { answering, draft } => {
                focus::translate_reply(self, answering, draft).await
            }
            Req::EmbeddingProgress => focus::embedding_progress(self)
                .await
                .map_or_else(Resp::Failed, Resp::EmbeddingProgress),
            Req::Surfaced => focus::surfaced(self)
                .await
                .map_or_else(Resp::Failed, Resp::Surfaced),
            Req::AccountOf(message) => {
                let found = async {
                    let reader = self.wiring.database.read().await?;
                    postio_storage::repository::MessageRepository::new(&reader)
                        .get(message)
                        .await
                };
                found.await.map_or_else(
                    |error| Resp::Failed(error.into()),
                    |found| Resp::AccountOf(found.map(|message| message.account_id)),
                )
            }
            Req::Held(messages) => focus::digests::held(self, &messages)
                .await
                .map_or_else(Resp::Failed, Resp::Held),
            Req::DigestWaiting(rules) => focus::digests::waiting(self, &rules)
                .await
                .map_or_else(Resp::Failed, Resp::Counts),
            Req::DeliveryMessages(delivery) => focus::digests::delivery_messages(self, delivery)
                .await
                .map_or_else(Resp::Failed, Resp::Rows),
            Req::FilteredTabs => focus::filtered::tabs(self)
                .await
                .map_or_else(Resp::Failed, Resp::FilteredTabs),
            Req::Filtered {
                reason,
                offset,
                limit,
            } => focus::filtered::page(self, reason, offset, limit)
                .await
                .map_or_else(Resp::Failed, Resp::Filtered),
            Req::Vault { subject } => focus::vault::picture(self, subject)
                .await
                .map_or_else(Resp::Failed, Resp::Vault),
            Req::CaptureTask { project, task } => focus::vault::capture_task(self, project, task)
                .await
                .map_or_else(Resp::Failed, Resp::Captured),
            Req::CaptureNote { note, entry } => focus::vault::capture_note(self, note, entry)
                .await
                .map_or_else(Resp::Failed, Resp::Captured),
            Req::SweepPreview => match self.wiring.focus.config() {
                Some(config) => {
                    postio_session::focus::sweep_preview(&self.wiring.database, &config)
                        .await
                        .map_or_else(
                            |sentence| {
                                Resp::Failed(postio_model::listing::StoreError::new(sentence))
                            },
                            Resp::Count,
                        )
                }
                None => Resp::Failed(postio_model::listing::StoreError::new(
                    "Filtering the inbox needs Postio Focus",
                )),
            },
            Req::Propose { account, query } => {
                let config = self.config_path.lock().expect("never poisoned").clone();
                let proposed =
                    proposals::propose(&self.wiring.database, config.as_deref(), account, &query)
                        .await;
                if proposed.is_ok() {
                    self.hub.emit(Event::ProposalsChanged);
                }
                Resp::Proposed(proposed)
            }
            Req::Proposals => Resp::Proposals(proposals::list(&self.wiring.database).await),
            Req::ReviewProposal(id) => {
                let config = self.config_path.lock().expect("never poisoned").clone();
                Resp::ProposalReview(
                    proposals::review(&self.wiring.database, config.as_deref(), id)
                        .await
                        .map(Box::new),
                )
            }
            Req::AcceptProposal { id, expect } => {
                Resp::ProposalAccepted(self.accept_proposal(client, id, expect).await)
            }
            Req::DismissProposal(id) => {
                let dismissed = proposals::settle(
                    &self.wiring.database,
                    id,
                    postio_model::proposal::ProposalState::Dismissed,
                )
                .await;
                if dismissed.is_ok() {
                    self.hub.emit(Event::ProposalsChanged);
                }
                Resp::ProposalDismissed(dismissed)
            }
        }
    }

    async fn accept_proposal(
        &self,
        client: ClientId,
        id: postio_model::ProposalId,
        expect: u64,
    ) -> Result<InvocationId, postio_model::proposal::ProposalRefusal> {
        let config = self.config_path.lock().expect("never poisoned").clone();
        let messages =
            proposals::to_accept(&self.wiring.database, config.as_deref(), id, expect).await?;
        proposals::settle(
            &self.wiring.database,
            id,
            postio_model::proposal::ProposalState::Accepted,
        )
        .await?;
        self.hub.emit(Event::ProposalsChanged);
        let invocation = InvocationId::next();
        let delete = Command::Delete {
            target: postio_core::MessageTarget::Messages(messages),
        };
        match self.enqueue(client, delete, StateSnapshot::default(), Some(invocation)) {
            Resp::Done => Ok(invocation),
            _ => Err(postio_model::proposal::ProposalRefusal::Store(
                "Postio is shutting down and did not take that.".to_owned(),
            )),
        }
    }

    async fn account(
        &self,
        op: postio_client::protocol::AccountOp,
    ) -> Result<(), postio_model::listing::StoreError> {
        use postio_client::protocol::AccountOp;
        use postio_storage::repository::AccountRepository;
        let connection = self.wiring.database.connect().await?;
        let accounts = AccountRepository::new(&connection);
        match op {
            AccountOp::SetEnabled { account, enabled } => {
                accounts.set_enabled(account, enabled).await?;
            }
            AccountOp::Remove(account) => {
                accounts.mark_pending_deletion(account).await?;
            }
            AccountOp::Restore(account) => {
                accounts.restore(account).await?;
            }
            AccountOp::SetDefault(account) => accounts.set_default(account).await?,
            AccountOp::RebuildIndex(account) => {
                drop(connection);
                self.runtime().spawn(rebuild(
                    self.wiring.database.clone(),
                    self.wiring.events.clone(),
                    account,
                ));
                return Ok(());
            }
        }
        let account = match op {
            AccountOp::SetEnabled { account, .. }
            | AccountOp::Remove(account)
            | AccountOp::Restore(account)
            | AccountOp::SetDefault(account)
            | AccountOp::RebuildIndex(account) => account,
        };
        self.hub.emit(Event::MailboxesChanged { account });
        Ok(())
    }

    /// The pane is a person opening the message (#1788).
    async fn opened(&self, readings: Vec<postio_client::protocol::Reading>) -> Resp {
        for message in self
            .asked_bodies
            .to_ask(&readings, std::time::Instant::now())
        {
            self.fetch_body(message).await;
        }
        Resp::Readings(readings)
    }

    /// UIDs and mailbox paths are scoped to an account: another engine can fetch unrelated bytes
    /// under the same identity.
    async fn import_keys(
        &self,
        from: postio_client::protocol::ImportFrom,
    ) -> Result<postio_ui::source::Imported, String> {
        use postio_client::protocol::ImportFrom;
        use postio_storage::repository::KeySource;
        let (database, blobs) = (&self.wiring.database, &self.wiring.blobs);
        let failed = |error: postio_storage::Error| error.to_string();
        match from {
            ImportFrom::File(path) => {
                let bytes = tokio::fs::read(&path)
                    .await
                    .map_err(|error| format!("Postio couldn't read that file: {error}"))?;
                postio_session::signature::import_keys(
                    database,
                    blobs,
                    &bytes,
                    KeySource::File,
                    None,
                )
                .await
                .map_err(failed)
            }
            ImportFrom::Message(message) => {
                let engine = self.engine_for_message(message).await;
                let mut total = postio_ui::source::Imported::default();
                for part in parts::read_message(database, message)
                    .await?
                    .attachments
                    .iter()
                    .filter(|part| {
                        postio_ui::reader::parts::is_key(&part.mime_type, part.filename.as_deref())
                    })
                {
                    let bytes =
                        parts::part_bytes(database, blobs, engine.clone(), None, message, part.id)
                            .await?;
                    let imported = postio_session::signature::import_keys(
                        database,
                        blobs,
                        &bytes,
                        KeySource::Attachment,
                        Some(message),
                    )
                    .await
                    .map_err(failed)?;
                    total.keys += imported.keys;
                    for address in imported.addresses {
                        if !total.addresses.contains(&address) {
                            total.addresses.push(address);
                        }
                    }
                }
                Ok(total)
            }
        }
    }

    fn write_gnupg_switch(&self, on: bool) -> Result<(), String> {
        let Some(path) = self.config_path.lock().expect("never poisoned").clone() else {
            return Ok(());
        };
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        match postio_config::signatures::set_gnupg_keyring(&text, on) {
            Ok(Some(written)) => postio_config::save::write_atomically(&path, &written)
                .map_err(|error| error.to_string()),
            Ok(None) => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }

    async fn engine_for_message(
        &self,
        message: postio_model::MessageId,
    ) -> Option<postio_runtime::Engine> {
        let account = parts::account_of(&self.wiring.database, message).await?;
        let engines = self.engines.running.lock().expect("never poisoned");
        if engines.is_empty() {
            self.wiring.engine.get(account)
        } else {
            engines.get(&account).cloned()
        }
    }

    async fn fetch_body(&self, message: postio_model::MessageId) {
        let Some(engine) = self.engine_for_message(message).await else {
            tracing::debug!(message = message.get(), "no engine to fetch that body");
            return;
        };
        #[cfg(feature = "test-support")]
        let guard = InFlightGuard::start(&self.body_requests_in_flight);
        self.runtime().spawn(async move {
            #[cfg(feature = "test-support")]
            let _guard = guard;
            if let Err(error) = engine.request_body(message).await {
                tracing::warn!(message = message.get(), %error, "cannot fetch that body");
            }
        });
    }

    /// Says whether they are coming: the composer draws them downloading only then (#1690).
    async fn fetch_carried(
        &self,
        message: postio_model::MessageId,
        parts: Vec<String>,
    ) -> Result<postio_model::fetch::PayloadAsk, String> {
        let Some(engine) = self.engine_for_message(message).await else {
            return Err("This account is not syncing, so its parts cannot be fetched".to_owned());
        };
        let asked = engine
            .request_payloads(message, parts)
            .await
            .map_err(|error| {
                tracing::warn!(message = message.get(), %error, "cannot fetch a forward's parts");
                error.message().to_owned()
            })?;
        tracing::debug!(
            message = message.get(),
            ?asked,
            "asked the engine for a forward's parts"
        );
        Ok(asked)
    }

    async fn export_messages(
        &self,
        messages: &[(postio_model::MessageId, std::path::PathBuf)],
    ) -> Result<Vec<std::path::PathBuf>, String> {
        let mut written = Vec::with_capacity(messages.len());
        for entry in messages {
            written.extend(
                export::write_messages(
                    &self.wiring.database,
                    &self.wiring.blobs,
                    self.engine_for_message(entry.0).await,
                    std::slice::from_ref(entry),
                )
                .await?,
            );
        }
        Ok(written)
    }

    async fn rebuild_index(&self, account: postio_model::AccountId) {
        rebuild(
            self.wiring.database.clone(),
            self.wiring.events.clone(),
            account,
        )
        .await;
    }

    /// What the probe offered for JMAP is kept for the submission that follows. `stop` cancels the
    /// probe's token on the spot, so a probe the person has moved on from holds no socket open
    /// (#57); it answers as one that found nothing.
    async fn discover(
        &self,
        address: &str,
        stop: postio_client::protocol::Stop,
    ) -> postio_ui::onboarding::Status {
        let probe = postio_account::discovery::Probe::with_options(
            self.wiring.discovery.clone(),
            postio_session::onboarding::probe_options(),
        );
        let cancel = postio_account::discovery::CancelToken::new();
        stop.on_stop({
            let cancel = cancel.clone();
            move || cancel.cancel()
        });
        match probe.run(address, &cancel).await {
            Ok(report) => {
                let jmap = report.settings().and_then(|settings| {
                    (settings.backends.first().map(String::as_str) == Some("jmap"))
                        .then(|| settings.jmap.clone())
                        .flatten()
                });
                self.offers
                    .lock()
                    .expect("never poisoned")
                    .insert(address.to_ascii_lowercase(), jmap);
                if let Some(oauth) = report
                    .settings()
                    .and_then(|settings| settings.oauth.clone())
                {
                    self.oauth_offers
                        .lock()
                        .expect("never poisoned")
                        .insert(address.to_ascii_lowercase(), oauth);
                }
                postio_session::onboarding::status_for(&report)
            }
            Err(error) => {
                tracing::info!(%error, "autoconfig found nothing");
                postio_ui::onboarding::Status::Manual { suggestion: None }
            }
        }
    }

    /// Nothing is opened here: the host's opener only reports the URL; the frontend opens or copies
    /// it when the person asks.
    /// The sign-in runs on at its loopback redirect; [`finish_oauth`](Self::finish_oauth) reports
    /// its end.
    async fn begin_oauth(
        &self,
        submission: postio_ui::onboarding::Submission,
        then: postio_client::protocol::AfterSave,
    ) -> Result<postio_ui::onboarding::BrowserSignIn, String> {
        let key = submission.address.to_ascii_lowercase();
        let probed = self
            .oauth_offers
            .lock()
            .expect("never poisoned")
            .get(&key)
            .cloned();
        let offer = match probed {
            Some(offer) => Some(offer),
            None => self.stored_offers(&key).await.1,
        }
        .ok_or_else(|| "This address's provider has no browser sign-in.".to_owned())?;
        let client = submission
            .oauth_client
            .clone()
            .ok_or_else(|| "A browser sign-in needs the OAuth client's id.".to_owned())?;
        let cancel = postio_account::cancel::CancelToken::new();
        let (announce, announced) = tokio::sync::oneshot::channel();
        let (finished, done) = tokio::sync::watch::channel(None);
        self.sign_ins.lock().expect("never poisoned").insert(
            key.clone(),
            SignIn {
                cancel: cancel.clone(),
                done,
            },
        );
        let opener = Announcer(Mutex::new(Some(announce)));
        let wiring = self.wiring.clone();
        let engines = Arc::clone(&self.engines);
        let scopes = offer.scopes.clone();
        let refresh = offer.refresh_token_lifetime_days;
        let provider = postio_session::onboarding::provider_name(&submission.settings);
        let saved_scopes = scopes.clone();
        self.runtime().spawn(async move {
            let scopes = saved_scopes;
            use postio_session::signin;
            let settings = postio_session::onboarding::account_settings(&submission, &offer);
            let own_client = signin::OAuthClient {
                client_id: client.client_id.clone(),
                client_secret: client.client_secret.clone(),
            };
            let outcome = async {
                let endpoints = signin::endpoints_for(
                    offer.authorize.as_deref(),
                    offer.token.as_deref(),
                    offer.issuer.as_deref(),
                    &cancel,
                )
                .await?;
                let signed_in = signin::sign_in(
                    &settings,
                    &own_client,
                    &endpoints,
                    &scopes,
                    &opener,
                    &cancel,
                    &|_| {},
                )
                .await?;
                signin::provision_oauth(
                    &wiring.database,
                    wiring.secrets.clone(),
                    &settings,
                    &own_client,
                    signed_in,
                    &scopes,
                    refresh,
                    &submission.name,
                )
                .await
                .map_err(signin::SignInError::Failed)
            }
            .await
            .map(|_| ())
            .map_err(|error| match error {
                signin::SignInError::Cancelled => "The sign-in was cancelled.".to_owned(),
                signin::SignInError::Failed(reason) => reason,
            });
            if outcome.is_ok() && then == postio_client::protocol::AfterSave::Sync {
                start_engine_for(&wiring, &engines, &submission.address).await;
            }
            let _ = finished.send(Some(outcome));
        });
        let url = announced
            .await
            .map_err(|_| "The sign-in ended before it reached the browser step.".to_owned())?;
        let redirect_uri = url
            .query_pairs()
            .find(|(key, _)| key == "redirect_uri")
            .map(|(_, value)| value.into_owned())
            .unwrap_or_default();
        Ok(postio_ui::onboarding::BrowserSignIn {
            provider,
            scopes,
            redirect_uri,
            authorize_url: url.to_string(),
        })
    }

    async fn finish_oauth(&self, address: &str) -> Result<(), String> {
        let done = self
            .sign_ins
            .lock()
            .expect("never poisoned")
            .get(&address.to_ascii_lowercase())
            .map(|sign_in| sign_in.done.clone());
        let Some(mut done) = done else {
            return Err("There is no sign-in under way for that address.".to_owned());
        };
        loop {
            if let Some(outcome) = done.borrow().clone() {
                self.sign_ins
                    .lock()
                    .expect("never poisoned")
                    .remove(&address.to_ascii_lowercase());
                return outcome;
            }
            if done.changed().await.is_err() {
                return Err("The sign-in stopped without an answer.".to_owned());
            }
        }
    }

    /// Proves the credentials before saving, so a refused sign-in writes nothing. `then` says
    /// whether the host starts the account's sync or leaves it to the frontend.
    async fn add_account(
        &self,
        submission: postio_ui::onboarding::Submission,
        then: postio_client::protocol::AfterSave,
    ) -> Result<(), String> {
        let key = submission.address.to_ascii_lowercase();
        let probed = self
            .offers
            .lock()
            .expect("never poisoned")
            .get(&key)
            .cloned();
        let jmap = match probed {
            Some(offer) => offer,
            None => self.stored_offers(&key).await.0,
        };
        let backend = match &self.wiring.mail {
            Some(mail) => postio_account::backend::MailBackend::connect(mail.backend.as_ref())
                .await
                .map(|_| postio_model::account::Backend::Imap)
                .map_err(|error| postio_session::onboarding::explain(&error))?,
            None => postio_session::onboarding::prove(&submission, jmap.as_ref()).await?,
        };
        postio_session::onboarding::persist(
            &self.wiring.database,
            self.wiring.secrets.as_ref(),
            &submission,
            backend,
        )
        .await?;
        if then == postio_client::protocol::AfterSave::Sync {
            start_engine_for(&self.wiring, &self.engines, &submission.address).await;
        }
        Ok(())
    }

    /// A credential update proves over what the account already uses, with no probe first.
    async fn stored_offers(
        &self,
        address: &str,
    ) -> (
        Option<postio_account::discovery::JmapOffer>,
        Option<postio_account::discovery::OAuthOffer>,
    ) {
        let Ok(connection) = self.wiring.database.read().await else {
            return (None, None);
        };
        let Some(account) = postio_storage::repository::AccountRepository::new(&connection)
            .list()
            .await
            .ok()
            .and_then(|accounts| {
                accounts
                    .into_iter()
                    .find(|account| account.address.address.eq_ignore_ascii_case(address))
            })
        else {
            return (None, None);
        };
        let jmap = match &account.backend {
            postio_model::account::Backend::Jmap { session_url } => {
                Some(postio_account::discovery::JmapOffer {
                    session_url: session_url.clone(),
                })
            }
            // A Gmail-REST repair re-proves through OAuth; a maildir has no server to prove
            // against.
            postio_model::account::Backend::Imap
            | postio_model::account::Backend::Gmail
            | postio_model::account::Backend::Maildir { .. } => None,
        };
        let oauth = account
            .oauth
            .as_ref()
            .map(|oauth| postio_account::discovery::OAuthOffer {
                issuer: None,
                authorize: Some(oauth.authorize_url.clone()),
                token: Some(oauth.token_url.clone()),
                scopes: oauth.scopes.split_whitespace().map(str::to_owned).collect(),
                refresh_token_lifetime_days: oauth.refresh_token_lifetime_days,
            });
        (jmap, oauth)
    }

    async fn search_page(
        &self,
        account: postio_model::AccountScope,
        query: &str,
        mailboxes: &[postio_model::MailboxId],
        newest_first: bool,
        offset: u32,
        limit: u32,
    ) -> Option<postio_search::results::SearchPage> {
        let parsed = postio_search::parse(query, jiff::ZonedDateTime::now().date());
        let order = if newest_first {
            postio_search::ResultOrder::Newest
        } else {
            postio_search::ResultOrder::Relevance
        };
        let connection = self
            .wiring
            .database
            .read()
            .await
            .map_err(|error| tracing::warn!(%error, "could not open the store to search"))
            .ok()?;
        postio_session::search::page(
            &connection,
            account,
            &parsed,
            mailboxes,
            order,
            offset,
            limit,
        )
        .await
    }

    async fn mail_stats(
        &self,
        account: postio_model::AccountScope,
        query: &str,
        mailboxes: &[postio_model::MailboxId],
        group_by: postio_search::results::GroupBy,
        groups: u32,
    ) -> Option<postio_search::results::MailStats> {
        let connection = self
            .wiring
            .database
            .read()
            .await
            .map_err(|error| tracing::warn!(%error, "could not open the store to count"))
            .ok()?;
        postio_session::search::stats(
            &connection,
            account,
            query,
            mailboxes,
            group_by,
            groups as usize,
            jiff::ZonedDateTime::now().date(),
        )
        .await
    }

    /// Scope is every folder but drafts, junk and trash unless the query names one; no excerpts, a
    /// terminal list shows none.
    async fn search(
        &self,
        search: postio_client::protocol::Search,
    ) -> Option<postio_client::protocol::Found> {
        let query = postio_search::parse(&search.query, jiff::ZonedDateTime::now().date());
        let order = if search.newest_first {
            postio_search::ResultOrder::Newest
        } else {
            postio_search::ResultOrder::Relevance
        };
        let connection = self
            .wiring
            .database
            .read()
            .await
            .map_err(|error| tracing::warn!(%error, "could not open the store to search"))
            .ok()?;
        let results = postio_session::search::execute_with_snippets(
            &connection,
            search.account,
            &query,
            search.scope,
            order,
            0,
        )
        .await?;
        Some(postio_client::protocol::Found {
            ids: results.hits.iter().map(|hit| hit.message_id).collect(),
            hits: results.total_hits,
            capped: results.total_hits_capped,
            corpus_complete: results.corpus_complete,
            elapsed: results.elapsed,
        })
    }

    /// "Offline" is not told apart from "not fetched yet": the host has no reachability signal, and
    /// saying "downloading" wrongly is the milder mistake.
    async fn body(&self, message: postio_model::MessageId) -> Resp {
        let connection = match self.wiring.database.read().await {
            Ok(connection) => connection,
            Err(error) => return Resp::Failed(postio_model::listing::StoreError::from(error)),
        };
        Resp::Body(reading::wire_body(
            postio_session::reading::load_body_or_reason(&connection, message, false).await,
        ))
    }

    async fn conversations(
        &self,
        account: postio_model::AccountScope,
        query: &postio_search::ParsedQuery,
        order: postio_search::results::ConversationOrder,
        offset: u32,
        limit: u32,
    ) -> Option<postio_search::results::ConversationResults> {
        let meaning = focus::meaning_of(self, query);
        let nearest = meaning
            .as_ref()
            .and_then(|meaning| focus::nearest_of(self, query, meaning));
        let semantic = meaning
            .as_ref()
            .zip(nearest.as_deref())
            .map(|(meaning, nearest)| postio_index::Semantic {
                vector: &meaning.vector,
                model: &meaning.model,
                scan_cap: postio_index::SCAN_CAP,
                known: Some(nearest),
            });
        search::conversations(
            &self.wiring.database,
            account,
            query,
            order,
            offset,
            limit,
            semantic.as_ref(),
        )
        .await
    }

    async fn earlier_about(&self, message: postio_model::MessageId) -> Resp {
        use postio_model::listing::StoreError;
        use postio_storage::repository::{ThreadOrder, ThreadRepository};
        let nearest = match focus::earlier_about(self, message).await {
            Ok(ids) => ids,
            Err(error) => return Resp::Failed(error),
        };
        let newest = async {
            let reader = self.wiring.database.read().await?;
            let threads = ThreadRepository::new(&reader);
            let messages = postio_storage::repository::MessageRepository::new(&reader);
            let mut ids = Vec::new();
            for id in nearest {
                let thread = messages.get(id).await?.and_then(|row| row.thread_id);
                let named = match thread {
                    Some(thread) => threads
                        .messages(thread, ThreadOrder::Newest)
                        .await?
                        .first()
                        .map_or(id, |row| row.id),
                    None => id,
                };
                ids.push(named);
            }
            Ok::<_, postio_storage::Error>(ids)
        }
        .await;
        let ids = match newest {
            Ok(ids) => ids,
            Err(error) => return Resp::Failed(StoreError::from(error)),
        };
        self.wiring
            .store
            .message_rows(ids)
            .await
            .map_or_else(Resp::Failed, Resp::Rows)
    }

    async fn conversation(&self, thread: postio_model::ThreadId) -> Resp {
        use postio_model::listing::StoreError;
        use postio_storage::repository::{ThreadOrder, ThreadRepository};
        let ids = match self.wiring.database.read().await {
            Ok(connection) => match ThreadRepository::new(&connection)
                .messages(thread, ThreadOrder::Oldest)
                .await
            {
                Ok(rows) => rows.into_iter().map(|row| row.id).collect::<Vec<_>>(),
                Err(error) => return Resp::Failed(StoreError::from(error)),
            },
            Err(error) => return Resp::Failed(StoreError::from(error)),
        };
        self.wiring
            .store
            .message_rows(ids)
            .await
            .map_or_else(Resp::Failed, Resp::Rows)
    }

    /// Filed under the list's `List-Id`, else the sender's domain (#971). The answer names what the
    /// offer after it acts on: the `List-Id`, else the sender's exact address (#1952), so the log
    /// needs no address. Only answered for a deliberate act.
    async fn unsubscribe(&self, message: postio_model::MessageId) -> Resp {
        use postio_model::listing::StoreError;
        use postio_storage::repository::{MessageRepository, UnsubscribeRepository};
        let connection = match self.wiring.database.connect().await {
            Ok(connection) => connection,
            Err(error) => return Resp::Failed(StoreError::from(error)),
        };
        let found = match MessageRepository::new(&connection).get(message).await {
            Ok(found) => found,
            Err(error) => return Resp::Failed(StoreError::from(error)),
        };
        let Some(found) = found else {
            return Resp::Failed(StoreError::new("That message is gone."));
        };
        let list = found.list_id.clone().or_else(|| {
            found
                .from
                .first()
                .and_then(|from| from.domain())
                .map(str::to_owned)
        });
        let Some(list) = list else {
            return Resp::Failed(StoreError::new("This message names no list to leave."));
        };
        let mut activation = postio_model::UnsubscribeActivation::new(
            found.account_id,
            list.clone(),
            jiff::Timestamp::now(),
        );
        let said = postio_ui::unsubscribe::confirmation_name(found.list_id.as_deref(), &found.from)
            .unwrap_or(list);
        match UnsubscribeRepository::new(&connection)
            .record(&mut activation)
            .await
        {
            Ok(_) => Resp::Unsubscribed(said),
            Err(error) => Resp::Failed(StoreError::from(error)),
        }
    }

    /// Reads only; the verb that acts on them is an ordinary command, so it is queued and undoable
    /// (#1931).
    async fn list_mail(&self, message: postio_model::MessageId) -> Resp {
        use postio_model::listing::StoreError;
        let connection = match self.wiring.database.connect().await {
            Ok(connection) => connection,
            Err(error) => return Resp::Failed(StoreError::from(error)),
        };
        match postio_session::list_mail::find(&connection, message).await {
            Ok(found) => Resp::ListMail(postio_client::protocol::ListMailFound {
                name: found.name,
                ids: found.ids,
                more: found.more,
            }),
            Err(refusal) => Resp::Failed(StoreError::new(refusal.said())),
        }
    }

    /// The one reading path allowed to reach the network, and only because a person asked for these
    /// bytes.
    async fn write_part(
        &self,
        message: postio_model::MessageId,
        attachment: postio_model::ids::AttachmentId,
        to: std::path::PathBuf,
    ) -> Resp {
        let written = parts::save_part(
            &self.wiring.database,
            &self.wiring.blobs,
            self.engine_for_message(message).await,
            &self.wiring.events,
            message,
            attachment,
            &to,
        )
        .await;
        match written {
            Ok(()) => Resp::Saved(to),
            Err(reason) => Resp::Failed(postio_model::listing::StoreError::new(reason)),
        }
    }

    /// Only the sender's file name is used, so a hostile name cannot write anywhere else.
    async fn private_copy_path(
        &self,
        message: postio_model::MessageId,
        attachment: postio_model::ids::AttachmentId,
    ) -> Result<std::path::PathBuf, String> {
        let found = parts::read_message(&self.wiring.database, message).await?;
        let name = found
            .attachments
            .iter()
            .find(|part| part.id == attachment)
            .and_then(|part| part.filename.clone());
        let base = std::env::var_os("XDG_RUNTIME_DIR")
            .filter(|dir| !dir.is_empty())
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        parts::private_copy_path(&base, message, attachment, name.as_deref())
    }

    fn enqueue(
        &self,
        client: ClientId,
        command: Command,
        aim: StateSnapshot,
        invocation: Option<InvocationId>,
    ) -> Resp {
        self.queue_command(Queued {
            client,
            command,
            aim,
            invocation,
            matching: None,
        })
    }

    fn queue_command(&self, queued: Queued) -> Resp {
        match self.queue.try_send(queued) {
            Ok(()) => Resp::Done,
            Err(_) => Resp::Stopped,
        }
    }
}

/// Answers through a oneshot so a caller on any executor can await.
struct Local {
    inner: Arc<Inner>,
    client: ClientId,
    events: async_channel::Receiver<EventEnvelope>,
}

impl Drop for Local {
    fn drop(&mut self) {
        self.inner.leave(self.client);
    }
}

impl Transport for Local {
    fn call(&self, request: Req) -> Call<'static> {
        let request = match self.inner.answer_in_order(self.client, request) {
            InOrder::Answered(answered) => return Box::pin(async move { Ok(answered) }),
            InOrder::Pending(landing) => {
                let (answer, answered) = tokio::sync::oneshot::channel();
                self.inner.runtime().spawn(async move {
                    let _ = answer.send(landing.await);
                });
                return Box::pin(async move { answered.await.map_err(|_| Disconnected) });
            }
            InOrder::Later(request) => request,
        };
        let (mut answer, answered) = tokio::sync::oneshot::channel();
        let inner = Arc::clone(&self.inner);
        let client = self.client;
        if request.cancellable() {
            // A search whose caller has gone stops at its next await: a superseded keystroke's
            // future is dropped and its replacement should not wait behind it. Dropping a read
            // mid-match leaves its connection clean.
            let family = request.family();
            self.inner.runtime().spawn(async move {
                let resp = tokio::select! {
                    biased;
                    () = answer.closed() => None,
                    resp = inner.answer(client, request) => Some(resp),
                };
                match resp {
                    Some(resp) => {
                        let _ = answer.send(resp);
                    }
                    None => tracing::debug!(family, "a search was abandoned"),
                }
            });
        } else {
            self.inner.runtime().spawn(async move {
                let _ = answer.send(inner.answer(client, request).await);
            });
        }
        Box::pin(async move { answered.await.map_err(|_| Disconnected) })
    }

    fn post(&self, request: Req) {
        let request = match self.inner.answer_in_order(self.client, request) {
            InOrder::Answered(_) => return,
            InOrder::Pending(landing) => {
                self.inner.runtime().spawn(landing);
                return;
            }
            InOrder::Later(request) => request,
        };
        let inner = Arc::clone(&self.inner);
        let client = self.client;
        self.inner.runtime().spawn(async move {
            inner.answer(client, request).await;
        });
    }

    fn events(&self) -> async_channel::Receiver<EventEnvelope> {
        self.events.clone()
    }
}

pub mod anchors;
pub use postio_session::calendar;
pub mod compose;
pub mod contacts;
pub mod export;
mod focus;
pub mod gnupg;
pub mod maintenance;
pub mod notify;
pub mod parts;
pub mod printing;
pub mod proposals;
pub mod reading;
pub mod search;
pub mod settings;
pub mod source;
pub mod startup;
#[cfg(feature = "test-support")]
#[doc(hidden)]
pub mod test_support;
pub mod threads;
pub mod vcard;

fn forwarded(built: Result<postio_model::Forwarded, String>) -> Resp {
    match built {
        Ok(forwarded) => Resp::Forwarded(forwarded),
        Err(reason) => Resp::Failed(postio_model::listing::StoreError::new(reason)),
    }
}
