use std::sync::Arc;

use postio_core::bridge::CommandSender;
use postio_session::Wiring;

use super::blocking;

/// Distinguishable cases because the frontend routes on them: a locked keyring means "unlock this
/// and retry", not "set up an account" (ADR 0014).
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum SessionError {
    #[error("{message}")]
    StoreUnavailable { message: String },
    /// Its own case: the remedy is the user unlocking a keyring, not a broken store.
    #[error("{message}")]
    KeyringLocked { message: String },
    /// Written at a schema this build cannot carry forward (`postio_session::Remedy::StartOver`).
    /// Trying again meets the
    /// same file, so the way forward is starting over, which sets the store aside rather than
    /// deleting it.
    #[error("{message}")]
    StoreFromAnotherBuild { message: String },
    /// Encrypted under a key the keyring does not hold (#1598). Starting over is the way forward,
    /// but nothing decrypts, so no account comes across.
    #[error("{message}")]
    StoreUnderAnotherKey { message: String },
    #[error("{message}")]
    RuntimeUnavailable { message: String },
}

impl SessionError {
    pub(super) fn from_refusal(refusal: postio_session::Refusal) -> Self {
        let message = refusal.sentence;
        match refusal.remedy {
            postio_session::Remedy::TryAgain => SessionError::StoreUnavailable { message },
            postio_session::Remedy::StartOver {
                because: postio_session::Unreadable::AnotherBuild,
                ..
            } => SessionError::StoreFromAnotherBuild { message },
            postio_session::Remedy::StartOver {
                because: postio_session::Unreadable::AnotherKey,
                ..
            } => SessionError::StoreUnderAnotherKey { message },
        }
    }

    /// A match rather than `to_string`: `SecretError::Locked` must survive to the surface that asks
    /// the user to unlock,
    /// not be flattened and sent to onboarding (ADR 0014).
    pub(super) fn from_secret_error(error: postio_account::secret::SecretError) -> Self {
        let message = error.to_string();
        match error {
            postio_account::secret::SecretError::Locked { .. } => {
                SessionError::KeyringLocked { message }
            }
            _ => SessionError::StoreUnavailable { message },
        }
    }
}

/// Not a `uniffi::Record`: it can carry a caller-supplied runtime and command bus, which have no
/// crossing. Swift uses the exported constructor on `Session`.
pub struct SessionOptions {
    pub(super) store_path: Option<std::path::PathBuf>,
    pub(super) bridge: Option<(tokio::runtime::Handle, CommandSender)>,
    pub(super) secrets: Option<Arc<dyn postio_account::secret::SecretStore>>,
    pub(super) system_model: Option<Arc<dyn postio_ai::SystemModel>>,
    pub(super) system_reader: Option<Arc<dyn postio_extract::SystemReader>>,
    pub(super) system_embedding: Option<Arc<dyn postio_ai::SystemEmbedding>>,
    pub(super) translator: Option<Arc<dyn postio_ai::Translator>>,
    #[cfg(feature = "testing")]
    pub(super) in_memory: bool,
    #[cfg(feature = "testing")]
    pub(super) seeded: Option<postio_storage::Store>,
    #[cfg(feature = "testing")]
    pub(super) seeded_blobs: Option<(postio_storage::BlobStore, tempfile::TempDir)>,
    #[cfg(feature = "testing")]
    pub(super) config: ConfigSource,
    #[cfg(feature = "testing")]
    pub(super) discovery: Option<Arc<dyn postio_account::discovery::DiscoveryTransport>>,
    #[cfg(feature = "testing")]
    pub(super) mail: Option<postio_session::MailOverride>,
    #[cfg(feature = "testing")]
    pub(super) agents_at: Option<std::path::PathBuf>,
}

impl SessionOptions {
    pub fn at_default_path() -> Self {
        Self {
            store_path: None,
            bridge: None,
            secrets: None,
            system_model: None,
            system_reader: None,
            system_embedding: None,
            translator: None,
            #[cfg(feature = "testing")]
            in_memory: false,
            #[cfg(feature = "testing")]
            seeded: None,
            #[cfg(feature = "testing")]
            seeded_blobs: None,
            #[cfg(feature = "testing")]
            config: ConfigSource::Installed,
            #[cfg(feature = "testing")]
            discovery: None,
            #[cfg(feature = "testing")]
            mail: None,
            #[cfg(feature = "testing")]
            agents_at: None,
        }
    }

    pub fn at(path: impl Into<std::path::PathBuf>) -> Self {
        Self {
            store_path: Some(path.into()),
            ..Self::at_default_path()
        }
    }

    pub fn with_system_model(mut self, model: Arc<dyn postio_ai::SystemModel>) -> Self {
        self.system_model = Some(model);
        self
    }

    pub fn with_system_embedding(mut self, embedding: Arc<dyn postio_ai::SystemEmbedding>) -> Self {
        self.system_embedding = Some(embedding);
        self
    }

    pub fn with_system_reader(mut self, reader: Arc<dyn postio_extract::SystemReader>) -> Self {
        self.system_reader = Some(reader);
        self
    }

    pub fn with_translator_ffi(mut self, translator: Arc<dyn crate::TranslatorFfi>) -> Self {
        self.translator = Some(Arc::new(crate::translator::Provided(translator)));
        self
    }

    /// Reads the store's key from `secrets` rather than the OS keyring, which would prompt on a
    /// developer's machine and hang on a headless one.
    pub fn with_secrets(mut self, secrets: Arc<dyn postio_account::secret::SecretStore>) -> Self {
        self.secrets = Some(secrets);
        self
    }

    /// Configured by an empty document, not the machine's `config.toml`, so a result means the same
    /// wherever it runs (#1219).
    #[cfg(feature = "testing")]
    pub fn in_memory() -> Self {
        Self {
            in_memory: true,
            config: ConfigSource::Document(String::new()),
            ..Self::at_default_path()
        }
    }

    /// Answer agents' calls on the socket at `path` (ADR 0041), as a session over a store file
    /// always does; for the demo, which has no file.
    #[cfg(feature = "testing")]
    pub fn answering_agents_at(mut self, path: impl Into<std::path::PathBuf>) -> Self {
        self.agents_at = Some(path.into());
        self
    }

    /// An in-memory session over a database the caller already seeded: the store wiring is private,
    /// so rows must exist before the session opens.
    #[cfg(feature = "testing")]
    pub fn in_memory_with(database: postio_storage::Store) -> Self {
        Self {
            seeded: Some(database),
            ..Self::in_memory()
        }
    }

    /// Use a blob store the caller already wrote bodies into: a body written after the session
    /// opens would land in a different directory.
    #[cfg(feature = "testing")]
    pub fn with_blobs_for_test(
        mut self,
        blobs: postio_storage::BlobStore,
        scratch: tempfile::TempDir,
    ) -> Self {
        self.seeded_blobs = Some((blobs, scratch));
        self
    }

    /// Use this `config.toml` text rather than the one on disk; since #1219 it only supplies
    /// content, as in-memory sessions already ignore the installed file.
    #[cfg(feature = "testing")]
    pub fn with_config_for_test(mut self, text: &str) -> Self {
        self.config = ConfigSource::Document(text.to_owned());
        self
    }

    /// Read, and watch, the `config.toml` at `path` rather than the
    /// installed one: how a test edits the file a running session reads.
    #[cfg(feature = "testing")]
    pub fn with_config_file_for_test(mut self, path: &std::path::Path) -> Self {
        self.config = ConfigSource::File(path.to_owned());
        self
    }

    /// An in-memory session on a runtime and command bus the caller owns, or it would end up with
    /// two runtimes and a deadlock.
    #[cfg(feature = "testing")]
    pub fn in_memory_on(runtime: tokio::runtime::Handle, commands: CommandSender) -> Self {
        Self::in_memory().on_bridge(runtime, commands)
    }

    /// Look new accounts' servers up through `discovery` rather than the
    /// network. The first-run wizard's tests answer from the preset table
    /// alone; nothing in the default suite may dial (CLAUDE.md).
    #[cfg(feature = "testing")]
    pub fn with_discovery_for_test(
        mut self,
        discovery: Arc<dyn postio_account::discovery::DiscoveryTransport>,
    ) -> Self {
        self.discovery = Some(discovery);
        self
    }

    /// Sign in, read and send through `mail` rather than the servers an
    /// account names -- what `Connect`'s proof is tested against.
    #[cfg(feature = "testing")]
    pub fn with_mail_for_test(mut self, mail: postio_session::MailOverride) -> Self {
        self.mail = Some(mail);
        self
    }

    /// Run on a runtime the caller owns, keeping whatever store these options name. The host is
    /// adopted onto `runtime`; what
    /// the session sends goes through its client, so a verb reaches real handlers whether or not
    /// the caller's bus has any (#721).
    pub fn on_bridge(mut self, runtime: tokio::runtime::Handle, commands: CommandSender) -> Self {
        self.bridge = Some((runtime, commands));
        self
    }
}

/// Where a session's configuration comes from. Explicit because an absent document used to mean
/// "read the developer's own
/// config", so tests passed on CI and failed on a workstation (#1219). There is no variant meaning

#[derive(Debug, Clone)]
pub(super) enum ConfigSource {
    /// Exactly this document. An empty one is the built-in defaults.
    /// Only a test asks for one, so a build without `testing` never makes it.
    #[cfg_attr(not(feature = "testing"), allow(dead_code))]
    Document(String),
    /// Whatever `config.toml` this installation has, or the defaults if there
    /// is none. What a shipping application wants, and what a test gets only
    /// by asking for it by name.
    Installed,
    /// The `config.toml` at this path, watched like the installed one. Only
    /// a test asks for one: it is how a test edits the file a session reads.
    #[cfg_attr(not(feature = "testing"), allow(dead_code))]
    File(std::path::PathBuf),
}

impl ConfigSource {
    pub(super) fn path(&self) -> Option<std::path::PathBuf> {
        match self {
            ConfigSource::Installed => crate::settings::config_path().ok(),
            ConfigSource::File(path) => Some(path.clone()),
            ConfigSource::Document(_) => None,
        }
    }
}

/// This session's configuration, whole, from one read of `config.toml` (#1219). A config that will
/// not parse falls back to
/// the defaults: a mistyped binding must not stop the application opening.
pub(super) fn load_config(source: &ConfigSource) -> postio_config::Config {
    let parsed = match source {
        ConfigSource::Document(text) => postio_config::Config::from_toml_str(text).ok(),
        ConfigSource::Installed => crate::settings::config_path()
            .ok()
            .and_then(|path| postio_config::Config::load_from_path(&path).ok()),
        ConfigSource::File(path) => postio_config::Config::load_from_path(path).ok(),
    };
    parsed.unwrap_or_else(|| {
        match source {
            ConfigSource::Installed => tracing::warn!(
                "using the built-in configuration: config.toml is absent or unreadable"
            ),
            ConfigSource::Document(_) | ConfigSource::File(_) => tracing::warn!(
                "using the built-in configuration: the given document will not parse"
            ),
        }
        Default::default()
    })
}

/// Without the `testing` feature a shipping session reads the installed file and cannot be handed a
/// document.
#[cfg(feature = "testing")]
pub(super) fn config_source(options: &SessionOptions) -> ConfigSource {
    options.config.clone()
}

#[cfg(not(feature = "testing"))]
pub(super) fn config_source(_options: &SessionOptions) -> ConfigSource {
    ConfigSource::Installed
}

pub(super) type Seams = (
    Option<Arc<dyn postio_account::discovery::DiscoveryTransport>>,
    Option<postio_session::MailOverride>,
);

#[cfg(feature = "testing")]
pub(super) fn seams(options: &SessionOptions) -> Seams {
    (options.discovery.clone(), options.mail.clone())
}

#[cfg(not(feature = "testing"))]
pub(super) fn seams(_options: &SessionOptions) -> Seams {
    (None, None)
}

/// The wiring, looking new accounts up over the network with every connection written to the egress
/// log (#151); the
/// wiring's own default transport records nothing.
pub(super) fn with_onboarding(wiring: Wiring, (discovery, mail): Seams) -> Wiring {
    let discovery = discovery.unwrap_or_else(|| {
        Arc::new(
            postio_account::discovery::PimalayaTransport::new().with_egress(wiring.egress.clone()),
        )
    });
    let wiring = wiring.with_discovery(discovery);
    match mail {
        Some(mail) => wiring.with_mail(mail),
        None => wiring,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct StartedOverFfi {
    /// The directory the old database, sidecars and blobs were moved to, not deleted, so a build of
    /// their schema opens them there.
    pub set_aside: String,
    pub accounts: u32,
}

/// Set aside the store `options` names and start a fresh one, carrying its accounts across
/// (`postio_session::start_over::start_over_at`).
/// The store key is the one the old store was written under, which stays in place. Blocks; refused
/// while another Postio has the store open.
pub fn start_over_with(options: SessionOptions) -> Result<StartedOverFfi, SessionError> {
    let secrets: Arc<dyn postio_account::secret::SecretStore> = match options.secrets {
        Some(secrets) => secrets,
        None => postio_account::secret::platform_keyring(),
    };
    let key = postio_session::store_key_blocking(secrets.as_ref())
        .map_err(SessionError::from_secret_error)?;
    let path = options
        .store_path
        .unwrap_or_else(postio_session::paths::store_path);
    let started = blocking(postio_session::start_over::start_over_at(&path, &key))
        .map_err(|message| SessionError::StoreUnavailable { message })?;
    Ok(StartedOverFfi {
        set_aside: started.set_aside.display().to_string(),
        accounts: u32::try_from(started.accounts).unwrap_or(u32::MAX),
    })
}
