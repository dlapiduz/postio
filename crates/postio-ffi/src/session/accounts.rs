use std::sync::Arc;

use crate::event::UiEvent;

use super::{Session, SessionError, blocking};

/// Refused rather than written: an account naming no server fails later, at sync, as a connection
/// error nobody can act on.
const NO_SERVERS: &str = "Postio needs the incoming and outgoing server names — it will not guess them from your address.";

/// What resuming an account's browser sign-in needs, resolved off its row. Does not cross to Swift:
/// it carries a client
/// secret. Public so a test can assert the right client reaches the provider (#1584).
#[derive(Debug)]
pub struct BrowserReconnect {
    pub address: String,
    pub client_id: String,
    pub client_secret: Option<postio_account::secret::Password>,
}

#[uniffi::export]
impl Session {
    /// What looking `address` up finds. Asked on a deliberate step, never per keystroke: each
    /// lookup is DNS and HTTPS to the
    /// address's domain, written to the egress log. Blocks, so not from the main actor.
    #[uniffi::method(name = "discoverAccount")]
    pub fn discover_account_ffi(&self, address: String) -> crate::DiscoveredFfi {
        blocking(self.discover_account(address))
    }

    /// Sign in to the servers `account` names and, only if that works, add
    /// it. `None` when it was added, a sentence when it was not. Blocks on
    /// the server, so not from the main actor.
    #[uniffi::method(name = "connectAccount")]
    pub fn connect_account_ffi(&self, account: crate::NewAccountFfi) -> Option<String> {
        blocking(self.connect_account(account))
    }

    /// Add an account that is a directory on this machine. `None` when it
    /// was added, a sentence when it was not.
    #[uniffi::method(name = "addLocalAccount")]
    pub fn add_local_account_ffi(&self, address: String, path: String) -> Option<String> {
        blocking(self.add_local_account(address, path))
    }

    /// Whether `path` is a mail store Postio can open: `None` when it is, a sentence naming the
    /// directory when not. Asked
    /// while the field is still showing, so the sheet can say what is wrong before anything is
    /// written.
    #[uniffi::method(name = "inspectLocalStore")]
    pub fn inspect_local_store_ffi(&self, path: String) -> Option<String> {
        self.inspect_local_store(path)
    }

    /// Sign in to `address` through the system browser, and add the account. Returns when the flow
    /// is over: `None` on
    /// success, a sentence on failure or when the user closed the tab. Blocks, so off the main
    /// actor.
    #[uniffi::method(name = "signInWithBrowser")]
    pub fn sign_in_with_browser_ffi(
        &self,
        address: String,
        client_id: String,
        client_secret: Option<String>,
    ) -> Option<String> {
        blocking(self.sign_in_with_browser(address, client_id, client_secret))
    }

    #[uniffi::method(name = "signInProgress")]
    pub fn sign_in_progress_ffi(&self) -> crate::SignInProgressFfi {
        self.sign_in_progress()
    }

    #[uniffi::method(name = "cancelSignIn")]
    pub fn cancel_sign_in_ffi(&self) {
        self.cancel_sign_in();
    }

    /// Open a session against `account`'s server and close it again — what
    /// sync does, and then stops. Blocks; run it off the main actor.
    #[uniffi::method(name = "testConnection")]
    pub fn test_connection_ffi(&self, account: i64) -> crate::ConnectionReportFfi {
        blocking(self.test_connection(account))
    }

    #[uniffi::method(name = "reindexAccount")]
    pub fn reindex_account_ffi(&self, account: i64) -> Option<String> {
        blocking(self.reindex_account(account))
    }

    #[uniffi::method(name = "accountWeight")]
    pub fn account_weight_ffi(&self, account: i64) -> Option<String> {
        blocking(self.account_weight(account))
    }

    #[uniffi::method(name = "setDisplayName")]
    pub fn set_display_name_ffi(&self, account: i64, name: String) -> Option<String> {
        blocking(self.set_display_name(account, name))
    }

    #[uniffi::method(name = "setAccountEnabled")]
    pub fn set_account_enabled_ffi(&self, account: i64, enabled: bool) -> Option<String> {
        blocking(self.set_account_enabled(account, enabled))
    }

    #[uniffi::method(name = "setDefaultAccount")]
    pub fn set_default_account_ffi(&self, account: i64) -> Option<String> {
        blocking(self.set_default_account(account))
    }

    /// Take an account away — its row, and its credentials.
    #[uniffi::method(name = "removeAccount")]
    pub fn remove_account_ffi(&self, account: i64) -> Option<String> {
        blocking(self.remove_account(account))
    }

    /// Tell the engine whether the machine has a connection, pushed down from Swift's
    /// `NWPathMonitor`.
    #[uniffi::method(name = "setOffline")]
    pub fn set_offline_ffi(&self, offline: bool) {
        self.set_offline(offline);
    }

    #[uniffi::method(name = "isOffline")]
    pub fn is_offline_ffi(&self) -> bool {
        self.is_offline()
    }

    pub fn system_will_sleep(&self) -> u32 {
        self.tell_engines(|engine| async move { engine.sleeping().await })
    }

    pub fn system_did_wake(&self) -> u32 {
        self.tell_engines(|engine| async move { engine.woke().await })
    }

    /// Start syncing every configured account; answers how many started. Zero is not an error: no
    /// account is the first-run state. Does not block.
    #[uniffi::method(name = "startSyncing")]
    pub fn start_syncing_ffi(&self) -> Result<u32, SessionError> {
        blocking(self.start_syncing())
    }

    #[uniffi::method(name = "mailboxes")]
    pub fn mailboxes_ffi(&self) -> Vec<crate::MailboxFfi> {
        blocking(self.mailboxes())
    }

    /// Every configured account, in the order the pane lists them. Not from the main actor once an
    /// OAuth account exists:
    /// each costs a keyring read, which can block on a Keychain prompt.
    #[uniffi::method(name = "accounts")]
    pub fn accounts_ffi(&self) -> Vec<crate::AccountFfi> {
        blocking(self.accounts())
    }

    /// Give an account a new password (the repair `AccountFfi.repair` calls `Password`): `None`
    /// when stored, a sentence
    /// when not. Writes the keyring and nothing else. Blocks on the keyring; off the main actor.
    #[uniffi::method(name = "repairCredential")]
    pub fn repair_credential_ffi(&self, account: i64, password: String) -> Option<String> {
        blocking(self.repair_credential(account, password))
    }

    /// Sign an account in again through the system browser (the repair `Browser`): `None` when the
    /// grant was renewed, a
    /// sentence when not. Takes no client id: the account carries the one it registered. Returns
    /// when a person comes back
    /// from the browser: off the main actor.
    #[uniffi::method(name = "reconnectAccount")]
    pub fn reconnect_account_ffi(&self, account: i64) -> Option<String> {
        blocking(self.reconnect_account(account))
    }
}

impl Session {
    /// Every configured account, in the order the pane lists them; disabled ones included. An empty
    /// answer means no store.
    /// Reaches the keyring only for an OAuth account, to learn whether its token expired: the
    /// expiry lives beside the token, not in `config.toml` (#870).
    pub async fn accounts(&self) -> Vec<crate::AccountFfi> {
        let Some((database, _)) = self.store_and_blobs() else {
            return Vec::new();
        };
        let Ok(connection) = database.connect().await else {
            return Vec::new();
        };
        let Ok(accounts) = postio_storage::repository::AccountRepository::new(&connection)
            .list()
            .await
        else {
            return Vec::new();
        };
        drop(connection);

        let secrets = self.secret_store();
        let now = std::time::SystemTime::now();
        let mut rows = Vec::with_capacity(accounts.len());
        for account in &accounts {
            // `None` for everything that is not an OAuth account of Postio's own minting:
            // `TokenStanding::Unknown`, a real answer.
            let expiry = match (&secrets, account.oauth.is_some()) {
                (Some(secrets), true) => {
                    postio_account::oauth::token_source::stored_expiry(
                        secrets.as_ref(),
                        &postio_account::secret::AccountKey::new(account.address.address.clone()),
                    )
                    .await
                }
                _ => None,
            };
            rows.push(crate::AccountFfi::of(
                account,
                postio_ui::account::TokenStanding::of(expiry, now),
            ));
        }
        rows
    }

    /// Put a new password in the keyring for an account already here (`AccountFfi::repair`
    /// `Password`). `None` when stored,
    /// a sentence when not. The password goes to the keyring and nowhere else, never `config.toml`
    /// or a log (ADR 0014).
    pub async fn repair_credential(&self, account: i64, password: String) -> Option<String> {
        // Refused: an empty secret reads as a stored credential, which makes the *Partial* state
        // unreachable for that account.
        if password.is_empty() {
            return Some("Type the password this account signs in with.".to_owned());
        }
        let Some((database, _)) = self.store_and_blobs() else {
            return Some("There is no store open.".to_owned());
        };
        let Some(secrets) = self.secret_store() else {
            return Some("There is no keyring to store the password in.".to_owned());
        };
        postio_session::provision::repair(
            &database,
            secrets.as_ref(),
            postio_model::ids::AccountId::new(account),
            postio_account::secret::Password::new(password),
        )
        .await
        .err()
        .map(|error| error.to_string())
    }

    /// What reconnecting `account` in a browser would sign in with, or why it cannot be: refuses
    /// exactly where the row
    /// offers nothing, so the button is never on a row it does not work on.
    pub async fn browser_sign_in_for(&self, account: i64) -> Result<BrowserReconnect, String> {
        let Some((database, _)) = self.store_and_blobs() else {
            return Err("There is no store open.".to_owned());
        };
        let connection = database
            .connect()
            .await
            .map_err(|error| format!("Postio could not open its local store: {error}"))?;
        let found = postio_storage::repository::AccountRepository::new(&connection)
            .get(postio_model::ids::AccountId::new(account))
            .await
            .map_err(|error| format!("Postio could not read its local store: {error}"))?;
        drop(connection);
        let Some(found) = found else {
            return Err("That account is not in the store.".to_owned());
        };
        let Some(oauth) = found
            .oauth
            .as_ref()
            .filter(|oauth| !oauth.client_id.trim().is_empty())
        else {
            return Err(format!(
                "{} does not sign in through your browser, so there is no \
                 sign-in to resume.",
                found.address.address
            ));
        };
        let key = postio_account::secret::AccountKey::new(found.address.address.clone());
        let client_secret = match self.secret_store() {
            Some(secrets) => {
                postio_account::oauth::token_source::stored_client_secret(secrets.as_ref(), &key)
                    .await
            }
            None => None,
        };
        Ok(BrowserReconnect {
            address: found.address.address.clone(),
            client_id: oauth.client_id.clone(),
            client_secret,
        })
    }

    /// Sign this account in again with the client it signed in with before:
    /// `sign_in_with_browser`'s flow, only the
    /// client's source differs. `provision_oauth` seeds the keyring before noticing the row exists,
    /// so a re-consent lands (#1584).
    pub async fn reconnect_account(&self, account: i64) -> Option<String> {
        let resumed = match self.browser_sign_in_for(account).await {
            Ok(resumed) => resumed,
            Err(complaint) => return Some(complaint),
        };
        self.sign_in_with_browser(
            resumed.address,
            resumed.client_id,
            resumed
                .client_secret
                .as_ref()
                .map(|secret| secret.expose().to_owned()),
        )
        .await
    }

    pub async fn discover_account(&self, address: String) -> crate::DiscoveredFfi {
        let client = self
            .link
            .lock()
            .expect("link lock")
            .as_ref()
            .map(|link| link.client.clone());
        let status = match client {
            Some(client) => client
                .discover(address.trim().to_owned())
                .await
                .unwrap_or_else(|error| {
                    tracing::info!(%error, "the host could not look the address up");
                    postio_ui::onboarding::Status::Manual { suggestion: None }
                }),
            None => postio_ui::onboarding::Status::Manual { suggestion: None },
        };
        crate::provisioning::discovered(&address, status)
    }

    /// The desktop's order (`postio_session::onboarding`): prove the login against the real server,
    /// then the credential to
    /// the keyring, then the row, so a wrong password writes nothing. Not the host's `AddAccount`,
    /// which would start a second engine on one mailbox.
    pub async fn connect_account(&self, account: crate::NewAccountFfi) -> Option<String> {
        if !postio_ui::onboarding::looks_like_an_address(&account.address) {
            return Some(format!(
                "{} does not look like an email address.",
                account.address.trim()
            ));
        }
        if account.imap.host.trim().is_empty() || account.smtp.host.trim().is_empty() {
            return Some(NO_SERVERS.to_owned());
        }
        let wiring = {
            let guard = self.wiring.lock().expect("wiring lock");
            guard.as_ref()?.clone()
        };
        let submission = crate::provisioning::submission(account);
        let proven = match &wiring.mail {
            Some(mail) => postio_account::backend::MailBackend::connect(mail.backend.as_ref())
                .await
                .map(|_| postio_model::account::Backend::Imap)
                .map_err(|error| postio_session::onboarding::explain(&error)),
            None => postio_session::onboarding::prove(&submission, None).await,
        };
        let backend = match proven {
            Ok(backend) => backend,
            Err(reason) => return Some(reason),
        };
        postio_session::onboarding::persist(
            &wiring.database,
            wiring.secrets.as_ref(),
            &submission,
            backend,
        )
        .await
        .err()
    }

    /// One write and no keyring: a maildir account signs in to nothing.
    pub async fn add_local_account(&self, address: String, path: String) -> Option<String> {
        if !address.contains('@') {
            return Some(format!("{address} does not look like an email address."));
        }
        if let Some(complaint) = self.inspect_local_store(path.clone()) {
            return Some(complaint);
        }
        let Some((database, _)) = self.store_and_blobs() else {
            return Some("There is no store open to add an account to.".to_owned());
        };
        match postio_session::provision::provision_local(&database, &address, &path).await {
            Ok(_) => None,
            Err(error) => Some(error.to_string()),
        }
    }

    pub fn inspect_local_store(&self, path: String) -> Option<String> {
        let root = postio_session::provision::absolute(&path);
        postio_account::maildir::LocalStore::looks_like_a_maildir(&root).err()
    }

    fn secret_store(&self) -> Option<Arc<dyn postio_account::secret::SecretStore>> {
        let guard = self.wiring.lock().expect("wiring lock");
        Some(guard.as_ref()?.secrets.clone())
    }

    pub async fn test_connection(&self, account: i64) -> crate::ConnectionReportFfi {
        let refusal = |message: &str| crate::ConnectionReportFfi {
            reachable: false,
            missing_credential: false,
            rejected_credential: false,
            message: message.to_owned(),
        };
        let Some((database, _)) = self.store_and_blobs() else {
            return refusal("There is no store open.");
        };
        let Some(secrets) = self.secret_store() else {
            return refusal("There is no keyring to read the credential from.");
        };
        let Ok(connection) = database.connect().await else {
            return refusal("Postio could not open its local store.");
        };
        let found = postio_storage::repository::AccountRepository::new(&connection)
            .get(postio_model::ids::AccountId::new(account))
            .await;
        let Ok(Some(found)) = found else {
            return refusal("That account is not in the store.");
        };
        drop(connection);

        // Awaited: `testConnection`'s exported wrapper turns the future into a value through
        // `postio_session::blocking`.
        let report = postio_session::checkup::test_connection(&found, secrets).await;
        crate::ConnectionReportFfi {
            reachable: report.reachable,
            missing_credential: report.missing_credential,
            rejected_credential: report.rejected_credential,
            message: report.message,
        }
    }

    pub async fn set_display_name(&self, account: i64, name: String) -> Option<String> {
        let Some((database, _)) = self.store_and_blobs() else {
            return Some("There is no store open.".to_owned());
        };
        postio_session::checkup::set_display_name(
            &database,
            postio_model::ids::AccountId::new(account),
            &name,
        )
        .await
        .err()
    }

    /// What this account's mail weighs; `None` when there is nothing to weigh, rather than `0 B`.
    /// Read fresh each time: a stale size is a claim about a store that has changed.
    pub async fn account_weight(&self, account: i64) -> Option<String> {
        let (database, _) = self.store_and_blobs()?;
        let connection = database.connect().await.ok()?;
        let footprint = postio_storage::repository::MessageRepository::new(&connection)
            .footprint(postio_model::ids::AccountId::new(account))
            .await
            .ok()?;
        postio_ui::format::mail_weight(
            &postio_core::event::MailFootprint {
                total_bytes: footprint.total_bytes,
                attachment_bytes: footprint.attachment_bytes,
                local_bytes: footprint.local_bytes,
                complete: footprint.complete,
            },
            false,
        )
    }

    /// Bounded by the mail already on this machine: nothing here reaches a server. It reports as it
    /// goes (#1284).
    pub async fn reindex_account(&self, account: i64) -> Option<String> {
        let Some((database, _)) = self.store_and_blobs() else {
            return Some("There is no store open.".to_owned());
        };
        let local = self.local.0.clone();
        match postio_session::reindex_account(
            &database,
            postio_model::ids::AccountId::new(account),
            |done, total| {
                // `try_send` fails only when the session has shut down; a re-index reporting to
                // nobody should quietly finish.
                let _ = local.try_send(UiEvent::ReindexProgress {
                    account,
                    done,
                    total,
                });
            },
        )
        .await
        {
            Ok(_) => None,
            Err(error) => Some(format!("The index could not be rebuilt: {error}")),
        }
    }

    /// A single-column write, not routed through the account update path: `update` would rewrite
    /// the identity list from whatever copy the pane was drawing.
    pub async fn set_account_enabled(&self, account: i64, enabled: bool) -> Option<String> {
        let Some((database, _)) = self.store_and_blobs() else {
            return Some("There is no store open.".to_owned());
        };
        let connection = match database.connect().await {
            Ok(connection) => connection,
            Err(error) => return Some(error.to_string()),
        };
        match postio_storage::repository::AccountRepository::new(&connection)
            .set_enabled(postio_model::ids::AccountId::new(account), enabled)
            .await
        {
            // `false` is "no row matched", which the keyboard path can produce when a row was
            // removed in another window;
            // a silent no-op would look like a broken switch.
            Ok(true) => None,
            Ok(false) => Some("That account is no longer here.".to_owned()),
            Err(error) => Some(error.to_string()),
        }
    }

    /// The account new messages come from when the message does not say (#960); it does not order
    /// the sidebar, prioritise
    /// sync, or decide a reply's from address. No way to clear it: marking another is the reversal,
    /// so no undo.
    pub async fn set_default_account(&self, account: i64) -> Option<String> {
        let Some((database, _)) = self.store_and_blobs() else {
            return Some("There is no store open.".to_owned());
        };
        let connection = match database.connect().await {
            Ok(connection) => connection,
            Err(error) => return Some(error.to_string()),
        };
        postio_storage::repository::AccountRepository::new(&connection)
            .set_default(postio_model::ids::AccountId::new(account))
            .await
            .err()
            .map(|error| error.to_string())
    }

    pub async fn remove_account(&self, account: i64) -> Option<String> {
        let Some((database, _)) = self.store_and_blobs() else {
            return Some("There is no store open.".to_owned());
        };
        let Some(secrets) = self.secret_store() else {
            return Some("There is no keyring to take the credential out of.".to_owned());
        };
        postio_session::checkup::remove_account(
            &database,
            secrets,
            postio_model::ids::AccountId::new(account),
        )
        .await
        .err()
    }

    /// Every decision is `postio_session::signin`'s: endpoints, consent, the proof that the token
    /// opens the account's real
    /// IMAP session before anything is written, and the credential-then-row order.
    pub async fn sign_in_with_browser(
        &self,
        address: String,
        client_id: String,
        client_secret: Option<String>,
    ) -> Option<String> {
        use postio_session::signin;

        if client_id.trim().is_empty() {
            // ADR 0006 Q1: Postio ships no client id, so this is a fact about the product, not a
            // validation error.
            return Some(
                "Signing in needs an OAuth client id you registered yourself —                  Postio ships none, because a client id inside an open-source                  application is one every user of it shares."
                    .to_owned(),
            );
        }
        let Some((database, _)) = self.store_and_blobs() else {
            return Some("There is no store open to add an account to.".to_owned());
        };
        let Some(secrets) = self.secret_store() else {
            return Some("There is no keyring to store the token in.".to_owned());
        };

        let domain = address
            .rsplit_once('@')
            .map(|(_, domain)| domain.to_ascii_lowercase())
            .unwrap_or_default();
        let Some(preset) = postio_account::discovery::preset_for_domain(&domain) else {
            return Some(format!(
                "Postio does not know how to sign in to {domain}. Add it as an                  IMAP account with a password instead."
            ));
        };
        let Some(offer) = preset.oauth() else {
            return Some(format!(
                "{} does not offer a browser sign-in. Add it as an IMAP                  account with a password instead.",
                preset.display_name()
            ));
        };
        let settings = preset.settings_for(&address);
        let scopes = offer.scopes.clone();
        let client = signin::OAuthClient {
            client_id: client_id.trim().to_owned(),
            client_secret: client_secret.filter(|secret| !secret.trim().is_empty()),
        };

        let cancel = postio_account::cancel::CancelToken::new();
        *self.sign_in.lock().expect("sign-in lock") = Some(cancel.clone());
        let progress = self.sign_in_port.clone();
        progress.store(0, std::sync::atomic::Ordering::SeqCst);

        // Awaited: `blocking::now` at the FFI edge picks the right runtime, and a private one built
        // while the caller is on one panics.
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
                &client,
                &endpoints,
                &scopes,
                &postio_account::oauth::browser::SystemBrowserOpener,
                &cancel,
                &|port| progress.store(port, std::sync::atomic::Ordering::SeqCst),
            )
            .await?;
            signin::provision_oauth(
                &database, secrets, &settings, &client, signed_in, &scopes, None, "",
            )
            .await
            .map_err(signin::SignInError::Failed)
        }
        .await;

        *self.sign_in.lock().expect("sign-in lock") = None;
        progress.store(0, std::sync::atomic::Ordering::SeqCst);
        match outcome {
            Ok(_) => None,
            // Closing the tab is not a failure; the sheet stays where it was.
            Err(signin::SignInError::Cancelled) => Some("The sign-in was cancelled.".to_owned()),
            Err(signin::SignInError::Failed(message)) => Some(message),
        }
    }

    pub fn sign_in_progress(&self) -> crate::SignInProgressFfi {
        let waiting = self.sign_in.lock().expect("sign-in lock").is_some();
        let port = self.sign_in_port.load(std::sync::atomic::Ordering::SeqCst);
        crate::SignInProgressFfi {
            waiting,
            port,
            message: match (waiting, port) {
                (false, _) => String::new(),
                (true, 0) => "Asking the provider where to send you…".to_owned(),
                (true, port) => format!(
                    "Waiting for your browser. The answer comes back to                      127.0.0.1:{port}, and nowhere else."
                ),
            },
        }
    }

    pub fn cancel_sign_in(&self) {
        if let Some(cancel) = self.sign_in.lock().expect("sign-in lock").take() {
            cancel.cancel();
        }
    }

    /// Every folder of every enabled account, for the sidebar. Blocks on a local read of a few
    /// milliseconds.
    pub async fn mailboxes(&self) -> Vec<crate::MailboxFfi> {
        let mut folders = Vec::new();
        let Some((database, _)) = self.store_and_blobs() else {
            return folders;
        };
        let Ok(connection) = database.connect().await else {
            return folders;
        };
        let Ok(accounts) = postio_storage::repository::AccountRepository::new(&connection)
            .list_enabled()
            .await
        else {
            return folders;
        };
        let Some((store, _runtime)) = self.reader() else {
            return folders;
        };
        for account in accounts {
            if let Ok(mut found) = blocking(store.mailboxes(account.id)) {
                // The rows that are views rather than folders (Flagged, Snoozed, the Outbox when it
                // holds something), built by the shared layer (#1155).
                let counts = postio_ui::sidebar::ViewCounts {
                    flagged: found.iter().map(|folder| folder.counts.flagged).sum(),
                    snoozed: found.iter().map(|folder| folder.counts.snoozed).sum(),
                    outbox: 0,
                    drafts: 0,
                    attention: 0,
                };
                found.extend(postio_ui::sidebar::view_rows(account.id, &found, counts));
                // Ordered and split by `postio_ui::sidebar`, not the frontend: Inbox first, and a
                // role gets one row however
                // many folders carry it (#501, #1155).
                let (special, ordinary) = postio_ui::sidebar::sections(&found);
                // The name is what Postio calls the role, not `mailbox.name`: an iCloud junk folder
                // is "Junk E-mail", and a view row has no server name.
                let named = |mailbox: postio_model::Mailbox, special: bool| crate::MailboxFfi {
                    name: postio_ui::sidebar::display_name(&mailbox, &found),
                    special,
                    ..crate::MailboxFfi::from(mailbox)
                };
                folders.extend(special.into_iter().map(|mailbox| named(mailbox, true)));
                folders.extend(ordinary.into_iter().map(|mailbox| named(mailbox, false)));
            }
        }
        folders
    }

    /// How many accounts are configured and enabled: ADR 0005 Q3, the first account is not special.
    pub async fn configured_accounts(&self) -> u32 {
        let Some((database, _)) = self.store_and_blobs() else {
            return 0;
        };
        let Ok(connection) = database.connect().await else {
            return 0;
        };
        postio_storage::repository::AccountRepository::new(&connection)
            .list_enabled()
            .await
            .map(|accounts| accounts.len() as u32)
            .unwrap_or(0)
    }

    pub fn has_engine(&self) -> bool {
        self.wiring
            .lock()
            .expect("wiring lock")
            .as_ref()
            .is_some_and(|wiring| !wiring.engine.is_empty())
    }

    /// Start syncing every configured account, and answer how many started. Zero accounts is
    /// `Ok(0)`, not an error: it is
    /// the first-run state. Does not block: the connection attempt happens on the session's
    /// runtime.
    pub async fn start_syncing(&self) -> Result<u32, SessionError> {
        // Cloned out and the guard dropped, not held across the awaits: a `MutexGuard` across a
        // network await would block a runtime worker.
        let wiring = {
            let guard = self.wiring.lock().expect("wiring lock");
            match guard.as_ref() {
                Some(wiring) => wiring.clone(),
                None => {
                    return Err(SessionError::StoreUnavailable {
                        message: "the session has been shut down".to_string(),
                    });
                }
            }
        };
        let wiring = &wiring;

        let accounts = {
            let connection = wiring.database.connect().await.map_err(|error| {
                SessionError::StoreUnavailable {
                    message: error.to_string(),
                }
            })?;
            postio_storage::repository::AccountRepository::new(&connection)
                .list_enabled()
                .await
                .map_err(|error| SessionError::StoreUnavailable {
                    message: error.to_string(),
                })?
        };
        // Idempotent per account, not per session: an early return on any engine kept a second set
        // from doubling connections
        // but left an account added while the app is running with no engine.
        let running: std::collections::HashSet<postio_model::ids::AccountId> = self
            .engines
            .lock()
            .expect("engines lock")
            .iter()
            .map(|(account, _)| *account)
            .collect();
        let already = running.len() as u32;
        let accounts: Vec<_> = accounts
            .into_iter()
            .filter(|account| !running.contains(&account.id))
            .collect();
        if accounts.is_empty() {
            return Ok(already);
        }

        let started = postio_session::engine::start_all(&accounts, wiring)
            .await
            .map_err(|refusal| SessionError::StoreUnavailable {
                message: refusal.to_string(),
            })?;

        let count = started.len() as u32;
        for (account, engine) in started {
            // The slot is what `Refresh` reads, and it is pressed long after
            // the bus was built. An engine that ran but never reached it
            // would sync happily and leave the refresh command inert.
            wiring.engine.fill(account, engine.clone());
            postio_runtime::retain(engine.clone());
            self.engines
                .lock()
                .expect("engines lock")
                .push((account, engine));
        }
        Ok(already + count)
    }

    /// Adopt an engine over `MockBackend`, so retaining the engine and filling the slot are
    /// testable without a TLS connect.
    #[cfg(feature = "testing")]
    pub fn adopt_mock_engine_for_test(&self) {
        self.adopt_mock_engine_for(
            postio_model::ids::AccountId::new(1),
            Arc::new(postio_account::backend::MockBackend::new()),
        );
    }

    /// `adopt_mock_engine_for_test` for one named account, over the caller's server: each account's
    /// engine must answer from its own.
    #[cfg(feature = "testing")]
    pub fn adopt_mock_engine_for(
        &self,
        account: postio_model::ids::AccountId,
        backend: Arc<postio_account::backend::MockBackend>,
    ) {
        let guard = self.wiring.lock().expect("wiring lock");
        let Some(wiring) = guard.as_ref() else { return };
        let parts = postio_runtime::EngineParts {
            account,
            database: wiring.database.clone(),
            blobs: wiring.blobs.clone(),
            backend,
            smtp: Arc::new(postio_smtp::transport::RustlsConnector::new().expect("a connector")),
            tokens: Arc::new(postio_account::auth::StoredPasswordSource::new(Arc::new(
                postio_account::secret::MemorySecretStore::default(),
            ))),
            events: wiring.events.clone(),
            mailbox_roles: wiring.mailbox_roles.clone(),
            clock: Arc::new(postio_runtime::SystemClock),
            retry: Default::default(),
            backfill: Default::default(),
            reconnect: Default::default(),
            watch: Default::default(),
            network: postio_runtime::NetworkSource::Ignored,
        };
        if let Ok(engine) = postio_runtime::Engine::spawn(parts) {
            wiring.engine.fill(account, engine.clone());
            self.engines
                .lock()
                .expect("engines lock")
                .push((account, engine));
        }
    }

    pub fn set_offline(&self, offline: bool) {
        let ordering = std::sync::atomic::Ordering::SeqCst;
        let was = self.offline.swap(offline, ordering);

        // Only the transition back: `NWPathMonitor` repeats itself, and reconnecting on each repeat
        // would hammer a flapping connection.
        if was && !offline {
            self.reconnect();
        }
    }

    fn tell_engines<F, Fut>(&self, tell: F) -> u32
    where
        F: Fn(postio_runtime::Engine) -> Fut,
        Fut: std::future::Future<Output = Result<(), postio_runtime::EngineError>> + Send + 'static,
    {
        let Some((_, runtime)) = self.reader() else {
            return 0;
        };
        let engines: Vec<postio_runtime::Engine> = self
            .engines
            .lock()
            .expect("engines lock")
            .iter()
            .map(|(_, engine)| engine.clone())
            .collect();
        for engine in &engines {
            let told = tell(engine.clone());
            runtime.spawn(async move {
                if let Err(error) = told.await {
                    tracing::debug!(%error, "an engine missed a sleep or wake");
                }
            });
        }
        engines.len() as u32
    }

    pub fn is_offline(&self) -> bool {
        self.offline.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Ask every engine to try again now. A nudge, not a mechanism: it only buys promptness over
    /// the engine's backoff.
    /// Failures are the engine's to report, so one is not said twice.
    fn reconnect(&self) {
        // Counted, and nothing more: Focus's lists span every mailbox, so
        // there is no one folder in view to refresh, and the engines' own
        // backoff loops are what reconnect (specs/009-focus-macos).
        self.reconnects
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    #[cfg(feature = "testing")]
    pub fn reconnects_for_test(&self) -> usize {
        self.reconnects.load(std::sync::atomic::Ordering::SeqCst)
    }
}
