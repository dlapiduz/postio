//! Focus mode: what the Focus apps (`postio-gtk`, `postio-tui`) switch on in the host via
//! [`Host::enable_focus`]; the classic app never does. It installs a filing pass in every sync
//! engine, a body stage ([`body`]) and one due timer ([`due`]) for the store, which first sorts
//! what another app filed while Focus was closed ([`catch_up`]).

mod ask_mail;
mod body;
mod brief;
mod catch_up;
pub(crate) mod contacts_move;
pub(crate) mod digests;
mod due;
mod embedding;
pub(crate) mod event;
pub(crate) mod filtered;
pub(crate) mod model;
mod mute;
pub(crate) mod query_suggestion;
mod reply_wakes;
pub(crate) mod rules;
pub(crate) mod suggest;
mod summary;
mod surfaced;
mod thread_summary;
mod translate;
pub(crate) mod vault;
mod watching;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

pub(crate) use ask_mail::ask_mail;
pub(crate) use brief::catch_me_up;
#[cfg(feature = "test-support")]
pub(crate) use catch_up::FILED_THROUGH;
pub(crate) use due::{deliver_due, fire_reminders, settle_answers, settle_replied};
#[cfg(feature = "test-support")]
pub(crate) use embedding::earlier_within;
pub(crate) use embedding::{earlier_about, meaning_of, nearest_of, progress as embedding_progress};
pub(crate) use query_suggestion::suggest_query;
pub(crate) use rules::{
    compose_check, compose_subject, like_this, order_reading, today_order, today_why,
};
pub(crate) use suggest::{rewrite, suggest_reply};
pub(crate) use summary::{attachment_summary, describe_image, digest_summary};
pub(crate) use surfaced::surfaced;
pub(crate) use thread_summary::{last_model_input, thread_summary};
pub(crate) use translate::{can_translate, translate_message, translate_reply};
pub(crate) use watching::{dismiss_warning, watched};

use postio_config::FocusConfig;
use postio_sync::{FilingPass, FocusFiling};

use crate::{Host, Inner};

#[derive(Debug, Clone, Default)]
pub struct FocusSetup {
    config: FocusConfig,
    config_path: Option<std::path::PathBuf>,
    /// For a test that watches what the engines hand over.
    filing: Option<Arc<dyn FilingPass>>,
    model_transport: Option<Arc<dyn postio_ai::Transport>>,
    system_model: Option<Arc<dyn postio_ai::SystemModel>>,
    translator: Option<Arc<dyn postio_ai::Translator>>,
    system_embedding: Option<Arc<dyn postio_ai::SystemEmbedding>>,
    /// Nothing is moved without it, so a test never reads the machine's own.
    remote_images: Option<std::path::PathBuf>,
}

impl FocusSetup {
    pub fn from_config(focus: FocusConfig, config_path: Option<&std::path::Path>) -> Self {
        let setup = FocusSetup::default().with_config(focus);
        match config_path {
            Some(path) => setup.with_config_path(path.to_path_buf()),
            None => setup,
        }
    }

    pub fn with_config(mut self, config: FocusConfig) -> Self {
        self.config = config;
        self
    }

    pub fn with_config_path(mut self, path: std::path::PathBuf) -> Self {
        self.config_path = Some(path);
        self
    }

    pub fn with_remote_images_path(mut self, path: std::path::PathBuf) -> Self {
        self.remote_images = Some(path);
        self
    }

    /// What a test does, so nothing it runs opens a connection.
    #[cfg(feature = "storyboard-model")]
    pub fn with_canned_model(self) -> Self {
        self.with_model_transport(std::sync::Arc::new(postio_ai::fake::FakeRuntime::new(
            canned_answer,
        )))
    }

    pub fn with_model_transport(mut self, transport: Arc<dyn postio_ai::Transport>) -> Self {
        self.model_transport = Some(transport);
        self
    }

    /// What `endpoint = "system"` asks. Without it, `system` names no model.
    pub fn with_system_model(mut self, model: Arc<dyn postio_ai::SystemModel>) -> Self {
        self.system_model = Some(model);
        self
    }

    pub fn with_translator(mut self, translator: Arc<dyn postio_ai::Translator>) -> Self {
        self.translator = Some(translator);
        self
    }

    #[cfg(feature = "storyboard-model")]
    pub fn with_canned_translator(self) -> Self {
        self.with_translator(Arc::new(CannedTranslator))
    }

    /// What `endpoint = "system"` embeds with. Without it, `system` names no embedder.
    pub fn with_system_embedding(mut self, embedding: Arc<dyn postio_ai::SystemEmbedding>) -> Self {
        self.system_embedding = Some(embedding);
        self
    }

    pub fn filing(mut self, pass: Arc<dyn FilingPass>) -> Self {
        self.filing = Some(pass);
        self
    }

    /// So the arrival takes the path every arrival takes (a muted thread's reply is archived, a
    /// snoozed one wakes).
    pub async fn file_stored(
        &self,
        database: &postio_storage::Store,
        message: postio_model::MessageId,
        thread: postio_model::ThreadId,
    ) -> Result<postio_sync::FilingEffects, postio_sync::SyncError> {
        let connection = database.connect().await?;
        let stored = postio_storage::repository::MessageRepository::new(&connection)
            .get(message)
            .await?
            .ok_or(postio_storage::Error::NotFound {
                entity: "message",
                id: message.get(),
            })?;
        let filed = postio_sync::FiledMessage {
            message: &stored,
            thread: Some(thread),
            role: postio_model::MailboxRole::Inbox,
        };
        let pass = self.pass();
        postio_storage::transaction(&connection, move |scope| async move {
            pass.file(&scope, &[filed]).await
        })
        .await
    }

    fn pass(&self) -> Arc<dyn FilingPass> {
        let own = self
            .filing
            .clone()
            .unwrap_or_else(|| Arc::new(FocusFiling::from_config(&self.config)));
        reply_wakes::ReplyWakes::wrapping(own)
    }
}

/// Dropping it switches nothing off; the tasks stop with the host's runtime.
#[derive(Debug, Clone)]
pub struct FocusHandle {
    body_stage: tokio::task::AbortHandle,
    due_timer: tokio::task::AbortHandle,
    caught_up: Arc<AtomicBool>,
    /// Until the catch-up has sorted, moving the mark would forget what it has yet to sort.
    marking: Arc<AtomicBool>,
    config: Arc<RwLock<FocusConfig>>,
    pub(crate) models: Arc<model::Models>,
    pub(crate) meanings: Arc<embedding::QueryVectors>,
    translator: Option<Arc<dyn postio_ai::Translator>>,
    #[cfg(feature = "test-support")]
    pub(crate) catch_up_done: tokio::sync::watch::Receiver<bool>,
    #[cfg(feature = "test-support")]
    pub(crate) embedding_passes: tokio::sync::watch::Receiver<u64>,
    #[cfg(feature = "test-support")]
    pub(crate) watching_passes: tokio::sync::watch::Receiver<u64>,
}

impl FocusHandle {
    pub fn running(&self) -> bool {
        !self.body_stage.is_finished() && !self.due_timer.is_finished()
    }

    pub fn caught_up(&self) -> bool {
        self.caught_up.load(Ordering::Acquire)
    }
}

impl Host {
    /// Nothing when Focus mode is off, or when the catch-up had not finished and the mark still
    /// says where to start.
    pub(crate) fn keep_focus_mark(&self) {
        let marking = self
            .inner
            .focus
            .lock()
            .expect("never poisoned")
            .as_ref()
            .is_some_and(|focus| focus.marking.load(Ordering::Acquire));
        if !marking {
            return;
        }
        let database = self.inner.wiring.database.clone();
        if let Err(error) =
            postio_session::blocking::now(async move { catch_up::mark_newest(&database).await })
        {
            tracing::warn!(%error, "Focus could not keep its mark as it stopped: {error}");
        }
    }

    /// Called at startup, after the host starts and before [`Host::start_syncing`], by the Focus
    /// apps only.
    /// A second call replaces the filing pass and answers the tasks the first started.
    pub fn enable_focus(&self, setup: FocusSetup) -> FocusHandle {
        let mut setup = setup;
        let path = setup.config_path.clone().or_else(|| {
            self.inner
                .config_path
                .lock()
                .expect("never poisoned")
                .clone()
        });
        if let Some(path) = path.as_deref()
            && !self.inner.contacts_moved.swap(true, Ordering::AcqRel)
        {
            let (database, file) = (self.inner.wiring.database.clone(), path.to_path_buf());
            match postio_session::blocking::now(async move {
                contacts_move::run(&database, &file).await
            }) {
                Ok(Some((_, focus))) => setup.config = focus,
                Ok(None) => {}
                Err(error) => {
                    tracing::warn!(%error, "Focus could not move senders' settings: {error}");
                }
            }
        }
        if let Some(list) = setup.remote_images.clone()
            && !self.inner.treatments_moved.swap(true, Ordering::AcqRel)
        {
            let database = self.inner.wiring.database.clone();
            if let Err(error) = postio_session::blocking::now(async move {
                contacts_move::run_treatments(&database, &list).await
            }) {
                tracing::warn!(%error, "Focus could not move senders' treatments: {error}");
            }
        }
        let database = self.inner.wiring.database.clone();
        let settings = self.inner.wiring.focus.clone();
        if let Err(error) =
            postio_session::blocking::now(async move { settings.load_contacts(&database).await })
        {
            tracing::warn!(%error, "Focus could not read what you decided about senders: {error}");
        }
        let raw = setup.config.clone();
        let setup = {
            let overlaid = self.inner.wiring.focus.overlaid(&raw);
            setup.with_config(overlaid)
        };
        self.inner.wiring.filing.set(Some(setup.pass()));
        let mut focus = self.inner.focus.lock().expect("never poisoned");
        let handle = match &*focus {
            Some(running) => {
                *running.config.write().expect("never poisoned") = setup.config.clone();
                running.clone()
            }
            None => {
                let caught_up = Arc::new(AtomicBool::new(false));
                let said = Arc::new(tokio::sync::Notify::new());
                let marking = Arc::new(AtomicBool::new(false));
                let config = Arc::new(RwLock::new(setup.config.clone()));
                let models = Arc::new(model::Models::new(
                    setup.model_transport.clone(),
                    self.inner.wiring.egress.clone(),
                    setup.system_model.clone(),
                    setup.system_embedding.clone(),
                ));
                #[cfg(feature = "test-support")]
                let (catch_up_tx, catch_up_done) = tokio::sync::watch::channel(false);
                #[cfg(feature = "test-support")]
                let (embedding_tx, embedding_passes) = tokio::sync::watch::channel(0u64);
                #[cfg(feature = "test-support")]
                let (watching_tx, watching_passes) = tokio::sync::watch::channel(0u64);
                let handle = FocusHandle {
                    body_stage: body::spawn(
                        &self.inner,
                        Arc::clone(&config),
                        Arc::clone(&models),
                        Arc::clone(&caught_up),
                        Arc::clone(&said),
                    ),
                    due_timer: due_timer(
                        &self.inner,
                        Arc::clone(&config),
                        Arc::clone(&models),
                        Arc::clone(&marking),
                        (Arc::clone(&caught_up), said),
                        #[cfg(feature = "test-support")]
                        (catch_up_tx, embedding_tx, watching_tx),
                    ),
                    caught_up,
                    marking,
                    config,
                    models,
                    meanings: Arc::default(),
                    translator: setup.translator.clone(),
                    #[cfg(feature = "test-support")]
                    catch_up_done,
                    #[cfg(feature = "test-support")]
                    embedding_passes,
                    #[cfg(feature = "test-support")]
                    watching_passes,
                };
                *focus = Some(handle.clone());
                handle
            }
        };
        // What they write reaches the filing pass and the tasks at once, as a reload from the file
        // would.
        let tasks = Arc::clone(&handle.config);
        let filing = self.inner.wiring.filing.clone();
        let chosen = setup.filing.clone();
        self.inner.wiring.focus.install(
            path,
            raw,
            Arc::new(move |written: &FocusConfig| {
                *tasks.write().expect("never poisoned") = written.clone();
                filing.set(Some(reply_wakes::ReplyWakes::wrapping(
                    chosen.clone().unwrap_or_else(|| {
                        Arc::new(FocusFiling::from_config(written)) as Arc<dyn FilingPass>
                    }),
                )));
            }),
        );
        handle
    }
}

/// A page of the inbox reads in milliseconds, so a person reading without pause cannot hold a pass
/// up longer than this.
const READ_PATIENCE: std::time::Duration = std::time::Duration::from_millis(50);

pub(crate) async fn yield_to_reads(database: &postio_storage::Store) {
    let until = tokio::time::Instant::now() + READ_PATIENCE;
    while database.reading() && tokio::time::Instant::now() < until {
        tokio::time::sleep(std::time::Duration::from_millis(2)).await;
    }
}

/// Before its first tick, once the body stage has caught up, it sorts what another app filed while
/// Focus was closed ([`catch_up`]), so a digest due at once holds that mail too. The first tick is
/// at once.
fn emit_filed(inner: &Inner, filed: Vec<postio_session::focus::WaitedFiling>) {
    for waited in filed {
        if let Some(archive) = waited.archive {
            inner.hub.emit(postio_core::Event::MessageListChanged {
                account: waited.account,
                mailbox: archive,
            });
        }
        inner.hub.emit(postio_core::Event::MessagesRemoved {
            account: waited.account,
            mailbox: waited.inbox,
            messages: waited.messages,
        });
    }
}

const TICK: std::time::Duration = if cfg!(feature = "test-support") {
    std::time::Duration::from_millis(100)
} else {
    postio_runtime::POLL_INTERVAL
};

fn due_timer(
    inner: &Arc<Inner>,
    config: Arc<RwLock<FocusConfig>>,
    models: Arc<model::Models>,
    marking: Arc<AtomicBool>,
    (read, said): (Arc<AtomicBool>, Arc<tokio::sync::Notify>),
    #[cfg(feature = "test-support")] (catch_up_tx, embedding_tx, watching_tx): (
        tokio::sync::watch::Sender<bool>,
        tokio::sync::watch::Sender<u64>,
        tokio::sync::watch::Sender<u64>,
    ),
) -> tokio::task::AbortHandle {
    let inner = Arc::clone(inner);
    let summarising = Arc::new(AtomicBool::new(false));
    let filing_by_model = Arc::new(AtomicBool::new(false));
    let embedding = Arc::new(AtomicBool::new(false));
    let watching = Arc::new(AtomicBool::new(false));
    let runtime = inner.runtime().clone();
    runtime
        .spawn(async move {
            // The body stage's catch-up goes first: it is by far the smaller pass, and run together
            // the two took turns at the one writer. `notify_one` keeps its permit for a late
            // waiter.
            if !read.load(Ordering::Acquire) {
                said.notified().await;
            }
            let mut marked = match catch_up::catch_up(&inner).await {
                Ok(newest) => {
                    marking.store(true, Ordering::Release);
                    newest
                }
                Err(error) => {
                    tracing::warn!(%error, "Focus could not sort what was filed while it was closed: {error}");
                    None
                }
            };
            #[cfg(feature = "test-support")]
            let _ = catch_up_tx.send(true);
            let database = inner.wiring.database.clone();
            let mut standing: Option<Vec<postio_model::ReminderId>> = None;
            let mut tick = tokio::time::interval(TICK);
            let mut filing_was_on = false;
            let mut filing_noted = None;
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tick.tick().await;
                let config = config.read().expect("never poisoned").clone();
                let mut surfaced_changed = false;
                match deliver_due(&database, &config, &jiff::ZonedDateTime::now()).await {
                    Ok(0) => {}
                    Ok(delivered) => {
                        tracing::debug!(delivered, "Focus delivered digests");
                        surfaced_changed = true;
                    }
                    Err(error) => {
                        tracing::warn!(%error, "Focus could not deliver its digests: {error}");
                    }
                }
                match postio_session::focus::file_waiting(&database, &config, jiff::Timestamp::now())
                    .await
                {
                    Ok(filed) => emit_filed(&inner, filed),
                    Err(error) => {
                        tracing::warn!(%error, "Focus could not file what had waited: {error}");
                    }
                }
                let filing_on = config
                    .model
                    .as_ref()
                    .is_some_and(|model| model.switched_on(postio_config::ModelFeature::Filing));
                if filing_was_on && !filing_on
                    && let Err(error) = postio_session::focus::forget_model_queue(&database).await
                {
                    tracing::warn!(%error, "Focus could not empty the model's queue: {error}");
                }
                filing_was_on = filing_on;
                if filing_noted != Some(filing_on) {
                    match postio_session::focus::note_filing_switch(
                        &database,
                        filing_on,
                        jiff::Timestamp::now(),
                    )
                    .await
                    {
                        Ok(()) => filing_noted = Some(filing_on),
                        Err(error) => {
                            tracing::warn!(%error, "Focus could not note the Filing switch: {error}");
                        }
                    }
                }
                if let Some(model) = models.filing(&config)
                    && !filing_by_model.swap(true, Ordering::AcqRel)
                {
                    let (inner, database, config, busy) = (
                        Arc::clone(&inner),
                        database.clone(),
                        config.clone(),
                        Arc::clone(&filing_by_model),
                    );
                    inner.runtime().clone().spawn(async move {
                        let now = jiff::Timestamp::now();
                        let stopped =
                            postio_session::focus::model_filing_stopped(&database, now).await;
                        let filed = match stopped {
                            Ok(false) => {
                                postio_session::focus::file_by_model(&database, &config, model, now)
                                    .await
                            }
                            Ok(true) => postio_session::focus::forget_model_queue(&database)
                                .await
                                .map(|()| Vec::new()),
                            Err(error) => Err(error),
                        };
                        match filed {
                            Ok(filed) => emit_filed(&inner, filed),
                            Err(error) => {
                                tracing::warn!(%error, "Focus's model could not file new mail: {error}");
                            }
                        }
                        busy.store(false, Ordering::Release);
                    });
                }
                match fire_reminders(&database, jiff::Timestamp::now()).await {
                    Ok(0) => {}
                    Ok(fired) => {
                        tracing::debug!(fired, "Focus surfaced reminders");
                        surfaced_changed = true;
                    }
                    Err(error) => {
                        tracing::warn!(%error, "Focus could not fire its reminders: {error}");
                    }
                }
                // The person's own reply is filed in Sent, so a surfaced reminder stops standing.
                if let Err(error) = settle_replied(&database, jiff::Timestamp::now()).await {
                    tracing::warn!(%error, "Focus could not settle its answered reminders: {error}");
                }
                // The filing pass settles one when its reply arrives, so the timer asks the store
                // each tick (one seek).
                if let Ok(now_standing) = standing_reminders(&database).await {
                    if standing
                        .as_ref()
                        .is_some_and(|before| *before != now_standing)
                    {
                        surfaced_changed = true;
                    }
                    standing = Some(now_standing);
                }
                if surfaced_changed {
                    inner.hub.emit(postio_core::Event::SurfacedChanged);
                }
                // Written in the background so the row never waits for the model.
                summary::summarise_in_background(&inner, &models, &config, &summarising);
                embedding::embed_in_background(
                    &inner,
                    &models,
                    &config,
                    &embedding,
                    #[cfg(feature = "test-support")]
                    &embedding_tx,
                );
                watching::watch_in_background(
                    &inner,
                    &models,
                    &config,
                    &watching,
                    #[cfg(feature = "test-support")]
                    &watching_tx,
                );
                match settle_answers(&database, jiff::Timestamp::now()).await {
                    Ok(settled) => {
                        for (account, message) in settled {
                            inner.hub.emit(postio_core::Event::MessagesChanged {
                                account,
                                messages: vec![message],
                            });
                        }
                    }
                    Err(error) => {
                        tracing::warn!(%error, "Focus could not settle its answers: {error}");
                    }
                }
                if let Err(error) = catch_up::keep_mark(&database, &mut marked).await {
                    tracing::warn!(%error, "Focus could not keep its mark: {error}");
                }
            }
        })
        .abort_handle()
}

async fn standing_reminders(
    database: &postio_storage::Store,
) -> Result<Vec<postio_model::ReminderId>, postio_storage::Error> {
    let reader = database.read().await?;
    Ok(postio_storage::repository::ReminderRepository::new(&reader)
        .surfaced()
        .await?
        .into_iter()
        .map(|reminder| reminder.id)
        .collect())
}

#[cfg(feature = "storyboard-model")]
const BOOKING: &str = "Your flight to Lisbon leaves Thursday at 9 am from Gate 4.";

#[cfg(feature = "storyboard-model")]
const CREW: &str = "Crew arrives Monday 8 am for the demo of the old uppers.";

#[cfg(feature = "storyboard-model")]
fn canned_answer(request: &postio_ai::fake::Request) -> postio_ai::fake::Reply {
    let text = request.data();
    let signed: Vec<&str> = text
        .lines()
        .map(str::trim)
        .skip_while(|line| *line != "Best,")
        .skip(1)
        .take_while(|line| !line.starts_with("DATA-"))
        .collect();
    let mut rows = Vec::new();
    if let [name, role, phone, site, ..] = signed.as_slice() {
        let (title, company) = role.split_once(" \u{b7} ").unwrap_or((role, ""));
        for (kind, value) in [
            ("name", *name),
            ("title", title),
            ("company", company),
            ("phone", phone),
            ("website", site),
        ] {
            if !value.is_empty() {
                rows.push(serde_json::json!({"kind": kind, "value": value}));
            }
        }
    }
    let schema = &request.body["response_format"]["json_schema"]["name"];
    postio_ai::fake::Reply::content(
        match schema.as_str() {
            Some("event_from_prose") if text.contains(CREW) => serde_json::json!({
                "kind": "event",
                "title": "Crew arrives",
                "day": "2026-06-08",
                "start": "08:00",
                "end": "",
                "location": "",
                "quote": CREW,
            }),
            Some("event_from_prose") if text.contains(BOOKING) => serde_json::json!({
                "kind": "event",
                "title": "Flight to Lisbon",
                "day": "2026-06-04",
                "start": "09:00",
                "end": "",
                "location": "Gate 4",
                "quote": BOOKING,
            }),
            Some("event_from_prose") => serde_json::json!({"kind": "none"}),
            Some("contact_from_signature") => serde_json::json!({
                "details": rows,
            }),
            _ => serde_json::json!({}),
        }
        .to_string(),
    )
}

#[cfg(feature = "storyboard-model")]
#[derive(Debug)]
struct CannedTranslator;

#[cfg(feature = "storyboard-model")]
impl postio_ai::Translator for CannedTranslator {
    fn language_of(&self, text: &str) -> Option<String> {
        let german = text.contains("Die Mannschaft kommt") || text.contains("Danke");
        Some(if german { "de" } else { "en" }.to_owned())
    }

    fn installed(&self, _: &str, _: &str) -> bool {
        true
    }

    fn translate(&self, _: &str, _: &str, to: &str) -> Option<String> {
        Some(if to.starts_with("de") {
            "Danke, Montag um 8 Uhr passt. Ich lasse die Tür offen.".to_owned()
        } else {
            "The crew arrives Monday at 8 am to take down the old upper cabinets.".to_owned()
        })
    }
}
