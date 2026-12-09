use std::sync::{Arc, Mutex};

use postio_core::bridge::{CommandSender, EventStream};
use postio_host::Host;
use postio_session::Wiring;

use crate::event::UiEvent;

mod accounts;
mod commands;
mod compose;
mod options;
mod privacy;
mod reader;

pub use options::{SessionError, SessionOptions, StartedOverFfi, start_over_with};

use commands::FinderSources;
use options::{ConfigSource, config_source, load_config, seams, with_onboarding};

/// Monotonic and never reused: a closed session may still have a hand-off file somebody is editing
/// (`Session::serial`).
fn next_serial() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

fn engage_focus(
    host: &Host,
    focus: &postio_config::FocusConfig,
    source: &ConfigSource,
    remote_images: &std::path::Path,
    system_model: Option<Arc<dyn postio_ai::SystemModel>>,
    translator: Option<Arc<dyn postio_ai::Translator>>,
    system_embedding: Option<Arc<dyn postio_ai::SystemEmbedding>>,
) -> postio_host::FocusHandle {
    let path = source.path();
    // The Filtering pane reads a file and a person's pin is not in it: it
    // reads, and takes back, what people decided from here.
    let (focus_settings, database) = (host.wiring().focus.clone(), host.wiring().database.clone());
    let (reader, writer) = (focus_settings.clone(), (focus_settings, database));
    crate::settings::follow_contacts(crate::settings::ContactFilters {
        rules: Box::new(move || {
            reader
                .config()
                .map(|config| config.contacts().to_vec())
                .unwrap_or_default()
        }),
        take_back: Box::new(move |undo| {
            let (focus, database) = &writer;
            blocking(async {
                match undo {
                    postio_ui::filtering::Undo::Never(entry) => {
                        focus.pin(database, entry, false).await
                    }
                    postio_ui::filtering::Undo::Marker { sender, kind } => {
                        focus.stop_marker(database, sender, kind, false).await
                    }
                }
            })
            .is_ok()
        }),
    });
    let setup = postio_host::FocusSetup::from_config(focus.clone(), path.as_deref())
        .with_remote_images_path(remote_images.to_path_buf());
    let setup = match system_model {
        Some(model) => setup.with_system_model(model),
        None => setup,
    };
    let setup = match translator {
        Some(translator) => setup.with_translator(translator),
        None => setup,
    };
    let setup = match system_embedding {
        Some(embedding) => setup.with_system_embedding(embedding),
        None => setup,
    };
    #[cfg(feature = "demo")]
    let setup = match crate::demo::model_transport() {
        Some(transport) => setup.with_model_transport(transport),
        None => setup,
    };
    host.enable_focus(setup)
}

/// Start the store's owner over an open store (ADR 0041): nothing else on macOS can share the
/// store, so the host runs in
/// this process and this frontend is its one client. Over the caller's runtime when it supplied
/// one, adopted rather than starting a second.
fn serve(
    database: postio_storage::Store,
    blobs: postio_storage::BlobStore,
    caller: Option<(tokio::runtime::Handle, CommandSender)>,
    configure: impl FnOnce(Wiring) -> Wiring,
) -> Result<Host, SessionError> {
    match caller {
        None => Host::start(database, blobs, configure)
            .map_err(|message| SessionError::RuntimeUnavailable { message }),
        Some((runtime, commands)) => {
            // A hub, so the host can subscribe each client and the body
            // indexer to it; a direct sink would give them nothing to hear.
            let hub = postio_core::bridge::EventHub::new();
            Ok(Host::over(configure(Wiring::new(
                database,
                blobs,
                runtime,
                hub.sink(),
                commands,
            ))))
        }
    }
}

/// Answer agents on the socket at `socket` with `host` while the session lasts (ADR 0041). `[mcp]`
/// is read from the session's
/// `config.toml`, or the installation's when it has none; the access log is kept beside the store.
fn answer_agents(
    socket: std::path::PathBuf,
    host: &Host,
    source: &ConfigSource,
) -> Mutex<Option<postio_mcp::socket::Listener>> {
    let audit = socket
        .parent()
        .and_then(std::path::Path::parent)
        .map(|store_dir| postio_mcp::Audit::to_file(store_dir.join("mcp-access.log")))
        .unwrap_or_else(postio_mcp::Audit::none);
    let config = source
        .path()
        .or_else(|| crate::settings::config_path().ok());
    Mutex::new(
        postio_mcp::socket::listen(socket, host.connector(), config, audit)
            .inspect_err(|error| {
                tracing::warn!(%error, "agents will not be answered by this app: {error}");
            })
            .ok(),
    )
}

type Aimed = (postio_core::Command, postio_core::state::SharedState);

/// This session's line to the host. Dropped by `Session::shutdown`, which ends both.
struct Link {
    client: postio_client::Client,
    outbox: async_channel::Sender<Aimed>,
    /// Held only to be dropped: the task feeding the session's event stream stops when this goes.
    _hearing: async_channel::Sender<()>,
}

/// Connect this frontend to `host` as its client. Each command crosses with the aim it was issued
/// under, so two quick
/// verbs each act on the row they were pressed on.
fn connect(host: &Host) -> (Wiring, EventStream, Link) {
    let client = host.connect(postio_client::protocol::ClientKind::Ffi);
    let runtime = host.wiring().runtime.clone();

    let (outbox, queued) = async_channel::unbounded::<Aimed>();
    runtime.spawn({
        let client = client.clone();
        async move {
            while let Ok((command, aim)) = queued.recv().await {
                if client.clone().with_state(aim).send(command).await.is_err() {
                    return;
                }
            }
        }
    });

    let (sink, stream) = postio_core::bridge::event_channel();
    let arriving = client.events();
    let (hearing, stopped) = async_channel::bounded::<()>(1);
    runtime.spawn(async move {
        loop {
            tokio::select! {
                envelope = arriving.recv() => {
                    let Ok(envelope) = envelope else { return };
                    if !sink.emit(envelope.event) {
                        return;
                    }
                }
                _ = stopped.recv() => return,
            }
        }
    });

    let wiring = Wiring {
        store: Arc::new(client.clone()),
        ..host.wiring().clone()
    };
    (
        wiring,
        stream,
        Link {
            client,
            outbox,
            _hearing: hearing,
        },
    )
}

/// The frontend's handle on the engine: commands down, events up. The `Wiring` is behind an
/// `Option` so `shutdown`
/// can drop it, which ends the event stream and the frontend's drain loop.
#[derive(uniffi::Object)]
pub struct Session {
    wiring: Mutex<Option<Wiring>>,
    /// The accounts an aggregate view could show when `Ctrl+A` was pressed, fixed at the gesture
    /// rather than looked up
    /// when the verb runs (#811, ADR 0005 Q10). Empty makes `Ctrl+A` in the aggregate a rejection.
    reachable: Mutex<Vec<postio_model::ids::AccountId>>,
    finder_sources: Mutex<Option<(std::time::Instant, FinderSources)>>,
    pub(crate) recipient_directories: crate::contacts::Directories,
    /// The conversation the reading pane is showing, held whole rather than paged through Focus's
    /// list: a thread is bounded.
    conversation: Arc<Mutex<Option<crate::ConversationFfi>>>,
    /// The store this session opened, for the composer's footer to name where a draft lives.
    store_at: std::path::PathBuf,
    /// The agent socket, while this session answers agents (ADR 0041). Taken at shutdown, before
    /// the store goes.
    agents: Mutex<Option<postio_mcp::socket::Listener>>,
    /// The sign-in in flight, so closing the sheet can cancel it: a token unwinds the loopback
    /// listener and stops a token exchange.
    sign_in: Mutex<Option<postio_account::cancel::CancelToken>>,
    sign_in_port: Arc<std::sync::atomic::AtomicU16>,
    /// Where the remote-image grants live, beside the store: resolved once at open, since an
    /// in-memory store has no
    /// directory and deriving one gave every test the same file.
    allow_list_at: std::path::PathBuf,
    /// The grants and treatments at `allow_list_at`, read once and kept (#1589). Every write goes
    /// through here; `None`
    /// until first asked and after a failed write.
    allow_list_kept: Mutex<Option<postio_ui::allowlist::RemoteImageAllowList>>,
    /// This session's number within the process, so two sessions never share one hand-off
    /// directory.
    serial: u64,
    /// Each message's drawn body in the conversation document, so a redraw sanitises only what
    /// changed (#1595).
    thread_renders: Mutex<postio_ui::reader::document::RenderCache>,
    in_flight: Arc<(Mutex<usize>, std::sync::Condvar)>,
    /// How many reconnects this session has asked for, so a test can see the nudge.
    reconnects: Arc<std::sync::atomic::AtomicUsize>,
    /// Whether the engine currently has no connection at all. Pushed down by the frontend
    /// (`NWPathMonitor`); it only
    /// changes which absence the reader reports, so being briefly wrong costs a word.
    offline: Arc<std::sync::atomic::AtomicBool>,
    /// The engines this session started, kept alive: dropping one at exit can tear a sync pass's
    /// write mid-commit. Keyed
    /// by account so `start_syncing` can tell a running account from one added while the app was
    /// up.
    engines: Mutex<Vec<(postio_model::ids::AccountId, postio_runtime::Engine)>>,
    /// `[keys]` as this installation has it, read once at open: re-reading `config.toml` on every
    /// menu draw would be a file read per repaint.
    keys: Mutex<postio_config::keys::KeyBindings>,
    /// The `[ui]` table this session was opened with, read once so the list and settings pane
    /// cannot disagree.
    ui: postio_config::ui::UiConfig,
    /// The bindings in force, resolved once: see `Session::keymap`. Keyed by how many commands the
    /// registry holds, so a
    /// later-registered extension is not left out.
    keymap: Mutex<Option<(usize, postio_core::Keymap)>>,
    /// Events this boundary raises itself, merged into the drain alongside the engine's: paging is
    /// how this frontend reads
    /// a list, not something the engine does.
    local: (
        async_channel::Sender<UiEvent>,
        async_channel::Receiver<UiEvent>,
    ),
    events: EventStream,
    /// Where commands go, and what keeps `events` fed from the host. Taken by `shutdown`, which
    /// ends the drain.
    link: Mutex<Option<Link>>,
    /// The verbs the host answers. A command outside them is not sent.
    wired: Vec<postio_core::CommandId>,
    can_translate: bool,
    /// The store's owner, in this process (ADR 0041), kept alive as long as the session: dropping
    /// it stops the runtime,
    /// unless the caller supplied its own.
    _host: Host,
    /// Focus's engine, switched on for this host and held as long as the session.
    _focus: postio_host::FocusHandle,
    /// `[focus]` as it stands, kept current by `follow_config`.
    focus_config: Mutex<postio_config::FocusConfig>,
    /// `[sync] notify` and `[sync] badge` as they stand, kept current by `follow_config`.
    notices: Mutex<crate::NoticesFfi>,
    /// `config.toml`, watched while the session lives (`follow_config`); `None` for a session given
    /// a document rather
    /// than a file, or when it cannot be watched.
    config_watch: Mutex<Option<postio_config::watch::ConfigWatcher>>,
    focus_list: Arc<crate::focus_list::FocusDriver>,
    #[cfg(feature = "testing")]
    _scratch: Option<tempfile::TempDir>,
}

#[uniffi::export]
impl Session {
    /// `system_model` is what `endpoint = "system"` asks; with none, `system` names no model.
    #[uniffi::constructor]
    pub fn open_at(
        store_path: Option<String>,
        system_model: Option<Arc<dyn crate::SystemModelFfi>>,
        system_reader: Option<Arc<dyn crate::SystemReaderFfi>>,
        system_embedder: Option<Arc<dyn crate::SystemEmbedderFfi>>,
        translator: Option<Arc<dyn crate::TranslatorFfi>>,
    ) -> Result<Arc<Self>, SessionError> {
        let mut options = match store_path {
            Some(path) => SessionOptions::at(path),
            None => SessionOptions::at_default_path(),
        };
        if let Some(model) = system_model {
            options = options.with_system_model(Arc::new(crate::system_model::Provided(model)));
        }
        if let Some(reader) = system_reader {
            options = options.with_system_reader(Arc::new(crate::system_reader::Provided(reader)));
        }
        if let Some(embedder) = system_embedder {
            options =
                options.with_system_embedding(Arc::new(crate::system_embedder::Provided(embedder)));
        }
        if let Some(translator) = translator {
            options = options.with_translator_ffi(translator);
        }
        Self::open(options)
    }

    /// The next event, or `None` once the session has stopped. Swift drives it as
    /// `Task { @MainActor in while let e = await session.nextEvent() { … } }`.
    #[uniffi::method(name = "nextEvent")]
    pub async fn next_event_ffi(&self) -> Option<UiEvent> {
        self.next_event().await
    }

    /// Drops the store and ends the event drain. Idempotent.
    #[uniffi::method(name = "shutdown")]
    pub fn shutdown_ffi(&self) {
        self.shutdown();
    }

    #[uniffi::method(name = "isOpen")]
    pub fn is_open_ffi(&self) -> bool {
        self.is_open()
    }

    /// The `[ui]` table this session was opened with, so the list and the settings pane cannot
    /// disagree.
    pub fn appearance(&self) -> crate::AppearanceFfi {
        crate::AppearanceFfi {
            density: self.ui.density.into(),
            theme: self.ui.theme.into(),
            show_hover_actions: self.ui.show_hover_actions,
            sender_avatars: self.ui.sender_avatars,
        }
    }
}

impl Session {
    /// Opens a session, or says why it could not. Blocks: reading the store's key from the keyring
    /// can wait on a user
    /// prompt, bounded by its own timeout. A Swift caller must not invoke it on the main actor.
    pub fn open(options: SessionOptions) -> Result<Arc<Self>, SessionError> {
        let source = config_source(&options);
        let seams = seams(&options);
        let caller = options.bridge;
        let system_model = options.system_model;
        let system_reader = options.system_reader;
        let system_embedding = options.system_embedding;
        let translator = options.translator;
        let can_translate = translator.is_some();

        #[cfg(feature = "testing")]
        if options.in_memory {
            let agents_at = options.agents_at.clone();
            let database = match options.seeded {
                Some(database) => database,
                None => {
                    // A fresh key per session from the OS RNG, still on the encrypted path (ADR
                    // 0014 Q3); no keyring is touched.
                    // A file in a temporary directory, not an in-memory database: the engine
                    // refuses to key one.
                    let key = postio_storage::key::StoreKey::generate()
                        .derive(postio_storage::key::Purpose::Database);
                    let scratch =
                        tempfile::tempdir().map_err(|error| SessionError::StoreUnavailable {
                            message: error.to_string(),
                        })?;
                    let store = blocking(postio_storage::Store::open(
                        scratch.path().join("postio.db"),
                        &key,
                    ))
                    .map_err(|error| SessionError::StoreUnavailable {
                        message: error.to_string(),
                    })?;
                    // The directory has to outlive every connection onto it.
                    std::mem::forget(scratch);
                    store
                }
            };
            let (blobs, scratch) = match options.seeded_blobs {
                Some((blobs, scratch)) => (blobs, scratch),
                None => {
                    let scratch =
                        tempfile::tempdir().map_err(|error| SessionError::StoreUnavailable {
                            message: error.to_string(),
                        })?;
                    let blobs = postio_storage::BlobStore::open(
                        scratch.path(),
                        &postio_storage::key::BlobKeys::derive(
                            &postio_storage::key::StoreKey::generate(),
                        ),
                    )
                    .map_err(|error| SessionError::StoreUnavailable {
                        message: error.to_string(),
                    })?;
                    (blobs, scratch)
                }
            };
            // The default secret store is left in place: it does not reach the keyring until asked
            // for a secret, so an
            // in-memory session needs no Secret Service, Keychain or prompt.
            let config = load_config(&source);
            let saved = postio_ui::saved_search::pinned(&config);
            let sync_config = config.sync;
            // Honour `with_secrets` here too: without it an in-memory session handed a test keyring
            // used the login keychain and hung on a macOS prompt.
            let secrets = options.secrets.clone();
            let host = serve(database, blobs, caller, |wiring| {
                let wiring = with_onboarding(wiring, seams)
                    .with_backfill(postio_session::backfill_policy(&sync_config))
                    .with_watch(postio_session::watch_policy(&sync_config));
                match secrets {
                    Some(secrets) => wiring.with_secrets(secrets),
                    None => wiring,
                }
            })?;
            let (wiring, events, link) = connect(&host);
            let local = async_channel::unbounded();
            let (focus_client, focus_runtime) = (link.client.clone(), wiring.runtime.clone());
            let keys = config.keys;
            postio_session::spawn_body_indexer(
                wiring.database.clone(),
                wiring.events.subscribe("indexer"),
                &wiring.runtime,
            );
            postio_session::spawn_attachment_indexer_hearing(
                wiring.database.clone(),
                wiring.blobs.clone(),
                wiring.events.subscribe("attachment-indexer"),
                &wiring.runtime,
                system_reader
                    .clone()
                    .filter(|_| config.focus.text_recognition()),
                system_reader
                    .clone()
                    .filter(|_| config.focus.transcription()),
            );
            // A file of its own per session: an in-memory store has no directory, and one shared
            // path made a grant from one test true for the next.
            let allow_list_at = std::env::temp_dir().join(format!(
                "postio-allowed-{}-{}.toml",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|since| since.as_nanos())
                    .unwrap_or_default()
            ));
            let session = Arc::new(Session {
                wiring: Mutex::new(Some(wiring)),
                keymap: Mutex::new(None),
                ui: config.ui,
                keys: Mutex::new(keys),
                reachable: Mutex::new(Vec::new()),
                finder_sources: Mutex::new(None),
                recipient_directories: crate::contacts::Directories::default(),
                conversation: Arc::default(),
                sign_in: Mutex::new(None),
                sign_in_port: Arc::default(),
                store_at: std::path::PathBuf::from(":memory:"),
                agents: match agents_at {
                    Some(socket) => answer_agents(socket, &host, &source),
                    None => Mutex::new(None),
                },
                // A file of its own per session: an in-memory store has no directory, and one
                // shared path made a grant from one test true for the next.
                allow_list_at: allow_list_at.clone(),
                serial: next_serial(),
                allow_list_kept: Mutex::new(None),
                thread_renders: Mutex::new(postio_ui::reader::document::RenderCache::default()),
                in_flight: Arc::default(),
                reconnects: Arc::default(),
                offline: Arc::default(),
                engines: Mutex::new(Vec::new()),
                local: local.clone(),
                events,
                link: Mutex::new(Some(link)),
                wired: host.wired(),
                can_translate,
                _focus: engage_focus(
                    &host,
                    &config.focus,
                    &source,
                    &allow_list_at,
                    system_model.clone(),
                    translator.clone(),
                    system_embedding.clone(),
                ),
                focus_config: Mutex::new(config.focus.clone()),
                notices: Mutex::new(crate::NoticesFfi::from(&sync_config)),
                _host: host,
                config_watch: Mutex::new(None),
                focus_list: crate::focus_list::FocusDriver::new(
                    focus_client.clone(),
                    focus_runtime.clone(),
                    local.0.clone(),
                    can_translate,
                ),
                _scratch: Some(scratch),
            });
            session.follow_config(&source);
            session.follow_contacts();
            session.prime_focus(saved, &source);
            return Ok(session);
        }

        // The keyring first, then the store (ADR 0014): a keyring that will not answer means no
        // store, and nothing has
        // touched the database, so a locked keyring leaves no half-made store.
        let secrets: Arc<dyn postio_account::secret::SecretStore> = match options.secrets {
            Some(secrets) => secrets,
            None => postio_account::secret::platform_keyring(),
        };
        let key = postio_session::store_key_blocking(secrets.as_ref())
            .map_err(SessionError::from_secret_error)?;

        let path = options
            .store_path
            .unwrap_or_else(postio_session::paths::store_path);
        // Kept before `path` is moved: the composer's footer names where a draft lives, and grants
        // are written beside the store.
        let store_at = path.clone();
        // Blocked on here, before the host exists: this constructor blocks by contract, so not on
        // the main actor.
        let (database, blobs) =
            blocking(postio_session::open_store_at_reporting(path, &key, &|_| {}))
                .map_err(SessionError::from_refusal)?;

        let config = load_config(&source);
        let saved = postio_ui::saved_search::pinned(&config);
        let keys = config.keys;
        let sync_config = config.sync;
        let ui_config = config.ui;
        let focus_config = config.focus;

        let host = serve(database, blobs, caller, |wiring| {
            with_onboarding(wiring, seams)
                .with_secrets(secrets)
                .with_backfill(postio_session::backfill_policy(&sync_config))
                .with_watch(postio_session::watch_policy(&sync_config))
        })?;
        let (wiring, events, link) = connect(&host);
        let local = async_channel::unbounded();
        let (focus_client, focus_runtime) = (link.client.clone(), wiring.runtime.clone());
        postio_session::spawn_body_indexer(
            wiring.database.clone(),
            wiring.events.subscribe("indexer"),
            &wiring.runtime,
        );
        postio_session::spawn_attachment_indexer_hearing(
            wiring.database.clone(),
            wiring.blobs.clone(),
            wiring.events.subscribe("attachment-indexer"),
            &wiring.runtime,
            system_reader
                .clone()
                .filter(|_| focus_config.text_recognition()),
            system_reader.filter(|_| focus_config.transcription()),
        );
        let allow_list_at = store_at
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or(&store_at)
            .join("allowed-senders.toml");
        let session = Arc::new(Session {
            wiring: Mutex::new(Some(wiring)),
            keymap: Mutex::new(None),
            ui: ui_config,
            keys: Mutex::new(keys),
            engines: Mutex::new(Vec::new()),
            reachable: Mutex::new(Vec::new()),
            finder_sources: Mutex::new(None),
            recipient_directories: crate::contacts::Directories::default(),
            conversation: Arc::default(),
            sign_in: Mutex::new(None),
            sign_in_port: Arc::default(),
            allow_list_at: allow_list_at.clone(),
            agents: answer_agents(postio_mcp::socket::path_for(&store_at), &host, &source),
            store_at,
            serial: next_serial(),
            allow_list_kept: Mutex::new(None),
            thread_renders: Mutex::new(postio_ui::reader::document::RenderCache::default()),
            in_flight: Arc::default(),
            reconnects: Arc::default(),
            offline: Arc::default(),
            local: local.clone(),
            events,
            link: Mutex::new(Some(link)),
            wired: host.wired(),
            can_translate,
            _focus: engage_focus(
                &host,
                &focus_config,
                &source,
                &allow_list_at,
                system_model,
                translator,
                system_embedding,
            ),
            focus_config: Mutex::new(focus_config.clone()),
            notices: Mutex::new(crate::NoticesFfi::from(&sync_config)),
            _host: host,
            #[cfg(feature = "testing")]
            _scratch: None,
            config_watch: Mutex::new(None),
            focus_list: crate::focus_list::FocusDriver::new(
                focus_client.clone(),
                focus_runtime.clone(),
                local.0.clone(),
                can_translate,
            ),
        });
        session.follow_config(&source);
        session.follow_contacts();
        session.prime_focus(saved, &source);
        Ok(session)
    }

    /// Watch `source`'s file, if it has one, and follow it: `[keys]` reaches Focus's controller,
    /// which says
    /// `UiEvent::KeymapChanged`; `[focus]` reaches the engine. Mirrors GTK's `follow_config`.
    fn follow_config(self: &Arc<Self>, source: &ConfigSource) {
        let Some(path) = source.path() else { return };
        let mut service = postio_core::ConfigService::load(&path);
        let session = Arc::downgrade(self);
        let watcher = postio_config::watch::ConfigWatcher::new(&path, move |checked| {
            let update = service.apply(checked);
            let Some(session) = session.upgrade() else {
                return;
            };
            if update.changed.keys {
                let keys = service.config().keys.clone();
                *session.keys.lock().expect("keys lock") = keys;
                *session.keymap.lock().expect("keymap lock") = None;
                session
                    .focus_list
                    .input(postio_focus::Input::Keymap(session.keymap()));
                let _ = session.local.0.try_send(UiEvent::KeymapChanged);
            }
            if update.changed.filters {
                session.focus_list.input(postio_focus::Input::SavedSearches(
                    postio_ui::saved_search::pinned(service.config()),
                ));
            }
            if update.changed.sync {
                let notices = crate::NoticesFfi::from(&service.config().sync);
                let mut kept = session.notices.lock().expect("notices lock");
                if *kept != notices {
                    *kept = notices;
                    drop(kept);
                    let _ = session.local.0.try_send(UiEvent::NoticesChanged);
                }
            }
            if update.changed.focus {
                *session.focus_config.lock().expect("focus config lock") =
                    service.config().focus.clone();
                session
                    .focus_list
                    .input(postio_focus::Input::Config(session.focus_config()));
                session
                    ._host
                    .enable_focus(postio_host::FocusSetup::from_config(
                        service.config().focus.clone(),
                        Some(service.path()),
                    ));
            }
        });
        match watcher {
            Ok(watcher) => *self.config_watch.lock().expect("watch lock") = Some(watcher),
            Err(error) => {
                tracing::warn!(%error, "config.toml will not be watched; edits need a restart")
            }
        }
    }

    /// Tell Focus's controller what the configuration says it needs: pinned saved searches, the
    /// keys in force, `[focus]`
    /// and the saved-search file; `follow_config` keeps them current.
    fn prime_focus(
        self: &Arc<Self>,
        saved: Vec<postio_ui::saved_search::SavedSearch>,
        source: &ConfigSource,
    ) {
        let driver = &self.focus_list;
        driver.route_translation(Arc::downgrade(self));
        driver.set_config_path(source.path());
        driver.input(postio_focus::Input::SavedSearches(saved));
        driver.input(postio_focus::Input::Keymap(self.keymap()));
        driver.input(postio_focus::Input::Config(self.focus_config()));
    }

    pub(crate) fn notices_now(&self) -> crate::NoticesFfi {
        self.notices.lock().expect("notices lock").clone()
    }

    /// `[focus]` as it stands, with what people decided added (ADR 0048).
    pub(crate) fn focus_config(&self) -> postio_config::FocusConfig {
        let raw = self.focus_config.lock().expect("focus config lock").clone();
        self._host.wiring().focus.overlaid(&raw)
    }

    /// Hand Focus's controller `[focus]` again whenever a verb changes what
    /// people decided, which no change to the file announces.
    fn follow_contacts(self: &Arc<Self>) {
        let session = Arc::downgrade(self);
        self._host
            .wiring()
            .focus
            .watch(Arc::new(move |config: &postio_config::FocusConfig| {
                if let Some(session) = session.upgrade() {
                    session
                        .focus_list
                        .input(postio_focus::Input::Config(config.clone()));
                }
            }));
    }

    pub(crate) fn focus_driver(&self) -> &Arc<crate::focus_list::FocusDriver> {
        &self.focus_list
    }

    pub(crate) fn client(&self) -> Option<postio_client::Client> {
        self.link
            .lock()
            .expect("link lock")
            .as_ref()
            .map(|link| link.client.clone())
    }

    #[cfg(feature = "testing")]
    pub fn focus_aims_at_has_action_for_test(&self) -> bool {
        matches!(
            self.focus_list.scope(),
            Some(postio_model::ListScope::Focus(
                postio_model::FocusScope::HasAction
            ))
        )
    }

    #[cfg(feature = "testing")]
    pub fn focus_page_reads_for_test(&self) -> usize {
        self.focus_list.page_reads()
    }

    #[cfg(feature = "testing")]
    pub fn focus_search_reads_for_test(&self) -> usize {
        self.focus_list.search_reads()
    }

    #[cfg(feature = "testing")]
    pub fn focus_resident_rows_for_test(&self) -> usize {
        self.focus_list.resident_rows()
    }

    /// Test-only: wait until no conversation read is in flight.
    #[cfg(feature = "testing")]
    pub fn settle_for_test(&self) {
        let guard = self.in_flight.0.lock().expect("in_flight lock");
        let _ = self.in_flight.1.wait_timeout_while(
            guard,
            std::time::Duration::from_secs(10),
            |count| *count > 0,
        );
    }

    /// Test-only: wait until all background Focus driver requests have settled.
    #[cfg(feature = "testing")]
    pub async fn settle_focus_for_test(&self) {
        self.focus_list.settle_for_test().await;
    }

    pub(crate) fn store_and_blobs(
        &self,
    ) -> Option<(postio_storage::Store, postio_storage::BlobStore)> {
        let guard = self.wiring.lock().expect("wiring lock");
        let wiring = guard.as_ref()?;
        Some((wiring.database.clone(), wiring.blobs.clone()))
    }

    /// False after `shutdown`; lets a caller tell a session that holds its store from one that does
    /// not.
    pub fn is_open(&self) -> bool {
        self.wiring
            .lock()
            .map(|guard| guard.is_some())
            .unwrap_or(false)
    }

    /// Drops the store and ends the event drain. Idempotent: a window close racing an explicit quit
    /// can deliver termination twice.
    pub fn shutdown(&self) {
        // Agents first: nothing should be answering once the store goes.
        if let Ok(mut agents) = self.agents.lock() {
            agents.take();
        }
        if let Ok(mut guard) = self.wiring.lock() {
            guard.take();
        }
        if let Ok(mut link) = self.link.lock() {
            link.take();
        }
    }

    /// The next event, or `None` once the session has stopped. UniFFI makes it Swift `async`: the
    /// frontend's drain is
    /// `while let event = await session.nextEvent()`.
    pub async fn next_event(&self) -> Option<UiEvent> {
        // Whichever speaks first. The engine's stream ends when the session
        // shuts down, and that is what must end the frontend's loop -- so a
        // closed engine stream wins even if the local one is merely idle.
        tokio::select! {
            engine = self.events.next() => engine.map(|event| {
                self.focus_list.event(&event);
                UiEvent::from(event)
            }),
            local = self.local.1.recv() => local.ok(),
        }
    }

    pub fn next_event_blocking(&self) -> Option<UiEvent> {
        self.events.next_blocking().map(UiEvent::from)
    }

    /// Test-only, behind the feature: a frontend that can invent events has repaints that mean
    /// nothing.
    #[cfg(feature = "testing")]
    pub fn emit_for_test(&self, event: postio_core::Event) {
        if let Ok(guard) = self.wiring.lock()
            && let Some(wiring) = guard.as_ref()
        {
            wiring.events.emit(event);
        }
    }

    /// Test-only: whether this session's `Wiring` was built with the backfill and watch policy
    /// `[sync]` (as `expected` parses it) implies (#1014).
    #[cfg(feature = "testing")]
    pub fn honors_sync_config_for_test(&self, expected: &postio_config::SyncConfig) -> bool {
        let expected_backfill = postio_session::backfill_policy(expected);
        let expected_watch = postio_session::watch_policy(expected);
        self.wiring.lock().ok().is_some_and(|guard| {
            guard.as_ref().is_some_and(|wiring| {
                wiring.backfill == expected_backfill && wiring.watch == expected_watch
            })
        })
    }
}

/// Run `future` to completion on this thread, on a stack this crate owns: Swift calls in from
/// threads with 512 KiB, which
/// the engine's deepest compile does not fit. The exported surface is synchronous, so callers must
/// not invoke these on the
/// main actor. `postio_session::blocking::now` is the one shared implementation: a runtime built
/// here panics when the caller is already on one.
pub(crate) fn blocking<T>(future: impl std::future::Future<Output = T>) -> T {
    crate::stack::on_engine_stack(|| postio_session::blocking::now(future))
}
