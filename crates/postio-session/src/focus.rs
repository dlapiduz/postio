//! What Focus's verbs read of `[focus]`, and where they write the person's corrections:
//! `config.toml`, not the store.
//! Writes go through `postio_config::focus_edit` and `write_atomically`, so the watcher reaches
//! every surface as `$EDITOR`'s save would. Empty until Focus mode installs it.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

use postio_config::{ContactRule, DigestRule, FocusConfig, NeverEntry, never_entry};
use postio_model::{ContactArrival, ContactSettings, EmailAddress, StoppedMarker};
use postio_storage::Store;
use postio_storage::repository::{ContactRepository, ContactSettingsRepository};

pub type OnFocusWritten = Arc<dyn Fn(&FocusConfig) + Send + Sync>;

#[derive(Clone, Default)]
pub struct FocusSettings {
    installed: Arc<RwLock<Option<Installed>>>,
    /// Held across a read-modify-write of the file, so two corrections at once cannot overwrite
    /// each other.
    writing: Arc<tokio::sync::Mutex<()>>,
    /// What correspondents decided (ADR 0048), added to `[focus]` wherever it is read.
    contacts: Arc<RwLock<Vec<ContactRule>>>,
    treatments: Arc<RwLock<Vec<(String, String)>>>,
    watchers: Arc<Mutex<Vec<OnFocusWritten>>>,
}

impl std::fmt::Debug for FocusSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FocusSettings")
            .field("on", &self.is_on())
            .finish_non_exhaustive()
    }
}

#[derive(Clone)]
struct Installed {
    path: Option<PathBuf>,
    config: FocusConfig,
    written: OnFocusWritten,
}

impl FocusSettings {
    /// Focus mode is on: its verbs read `config` and write to the file at `path`. `None` for the
    /// path means verbs that write say so.
    pub fn install(&self, path: Option<PathBuf>, config: FocusConfig, written: OnFocusWritten) {
        *self.installed.write().expect("never poisoned") = Some(Installed {
            path,
            config,
            written,
        });
    }

    pub fn is_on(&self) -> bool {
        self.installed.read().expect("never poisoned").is_some()
    }

    pub fn config(&self) -> Option<FocusConfig> {
        self.installed
            .read()
            .expect("never poisoned")
            .as_ref()
            .map(|installed| self.overlaid(&installed.config))
    }

    pub fn overlaid(&self, raw: &FocusConfig) -> FocusConfig {
        raw.with_contacts(&self.contacts.read().expect("never poisoned"))
    }

    pub async fn refresh(&self, database: &Store) -> Result<(), String> {
        self.load_contacts(database).await?;
        self.publish();
        Ok(())
    }

    pub async fn load_contacts(&self, database: &Store) -> Result<(), String> {
        let failed = |_| "Postio could not read what you decided about senders".to_owned();
        // A warm reader: this runs as a window opens, and a new connection there is what its budget
        // counts.
        let reader = database.read().await.map_err(failed)?;
        let treatments = ContactSettingsRepository::new(&reader)
            .treatments()
            .await
            .map_err(failed)?;
        *self.treatments.write().expect("never poisoned") = treatments;
        let rules = ContactSettingsRepository::new(&reader)
            .derived()
            .await
            .map_err(failed)?
            .into_iter()
            .map(|one| ContactRule {
                contact: one.contact.get(),
                name: one.name,
                addresses: one.addresses,
                settings: one.settings,
            })
            .collect();
        *self.contacts.write().expect("never poisoned") = rules;
        Ok(())
    }

    pub fn treatments(&self) -> Vec<(String, String)> {
        self.treatments.read().expect("never poisoned").clone()
    }

    pub fn watch(&self, told: OnFocusWritten) {
        self.watchers.lock().expect("never poisoned").push(told);
    }

    fn tell_watchers(&self, config: &FocusConfig) {
        let watchers = self.watchers.lock().expect("never poisoned").clone();
        for told in watchers {
            told(config);
        }
    }

    fn publish(&self) {
        let told = {
            let installed = self.installed.read().expect("never poisoned");
            installed.as_ref().map(|installed| {
                (
                    self.overlaid(&installed.config),
                    Arc::clone(&installed.written),
                )
            })
        };
        if let Some((config, written)) = told {
            written(&config);
            self.tell_watchers(&config);
        }
    }

    /// Rewrite `config.toml` through `edit`, which gets the file's text and answers its new text,
    /// or `None` when the file already says it; returns whether anything was written.
    ///
    /// A file that does not read is the person's own edit mid-way and is never written over.
    /// Neither the text nor the request is logged.
    pub async fn write(
        &self,
        edit: impl FnOnce(&str) -> Result<Option<String>, String> + Send + 'static,
    ) -> Result<bool, String> {
        let _writing = self.writing.lock().await;
        self.write_locked(edit).await
    }

    async fn write_locked(
        &self,
        edit: impl FnOnce(&str) -> Result<Option<String>, String> + Send + 'static,
    ) -> Result<bool, String> {
        let (path, written) = {
            let installed = self.installed.read().expect("never poisoned");
            let installed = installed
                .as_ref()
                .ok_or("Postio Focus is not running, so there is nowhere to write that")?;
            let path = installed
                .path
                .clone()
                .ok_or("Postio does not know where config.toml is, so it cannot remember that")?;
            (path, Arc::clone(&installed.written))
        };
        let focus = tokio::task::spawn_blocking(move || write_file(&path, edit))
            .await
            .map_err(|_| "Postio could not write config.toml".to_owned())??;
        let Some(focus) = focus else {
            return Ok(false);
        };
        if let Some(installed) = self.installed.write().expect("never poisoned").as_mut() {
            installed.config = focus.clone();
        }
        let overlaid = self.overlaid(&focus);
        written(&overlaid);
        self.tell_watchers(&overlaid);
        Ok(true)
    }
}

impl FocusSettings {
    /// Pin `entry` (an address or a `@example.org` domain) so it is never filtered, or take the pin
    /// back; returns whether anything changed.
    ///
    /// An address is the correspondent's, so their other addresses are covered (ADR 0048). A domain
    /// stays in the file, as does an address whose correspondent already has a digest.
    pub async fn pin(&self, database: &Store, entry: &str, pinned: bool) -> Result<bool, String> {
        let _writing = self.writing.lock().await;
        let entry = entry.trim().to_owned();
        let Some(NeverEntry::Address(address)) = never_entry(&entry) else {
            let text = entry.clone();
            return self
                .write_locked(move |file| {
                    postio_config::focus_edit::set_never(file, &text, pinned)
                        .map_err(|_| "Postio could not write that sender to config.toml".to_owned())
                })
                .await;
        };
        let address = address.to_lowercase();
        let mut changed = false;
        if pinned {
            let (person, mut settings) = self.person(database, &address).await?;
            match settings.arrival {
                Some(ContactArrival::Inbox) => {}
                Some(ContactArrival::Digest) => {
                    let text = address.clone();
                    return self
                        .write_locked(move |file| {
                            postio_config::focus_edit::set_never(file, &text, true).map_err(|_| {
                                "Postio could not write that sender to config.toml".to_owned()
                            })
                        })
                        .await;
                }
                _ => {
                    settings.arrival = Some(ContactArrival::Inbox);
                    self.put(database, person, &settings).await?;
                    changed = true;
                }
            }
        } else {
            if let Some((person, mut settings)) = self.existing(database, &address).await?
                && settings.arrival == Some(ContactArrival::Inbox)
            {
                settings.arrival = None;
                self.put(database, person, &settings).await?;
                changed = true;
            }
            let text = address.clone();
            changed |= self
                .write_locked(move |file| {
                    postio_config::focus_edit::set_never(file, &text, false)
                        .map_err(|_| "Postio could not write that sender to config.toml".to_owned())
                })
                .await
                .unwrap_or(false);
        }
        if changed {
            self.refresh(database).await?;
        }
        Ok(changed)
    }

    pub async fn stop_marker(
        &self,
        database: &Store,
        sender: &str,
        kind: &str,
        stopped: bool,
    ) -> Result<bool, String> {
        let _writing = self.writing.lock().await;
        let sender = sender.trim().to_owned();
        let kind_name = kind.trim().to_owned();
        let in_file = |sender: String, kind: String, present: bool| {
            move |file: &str| {
                postio_config::focus_edit::set_stop_marker(file, &sender, &kind, present)
                    .map_err(|_| "Postio could not write that correction to config.toml".to_owned())
            }
        };
        let (Some(NeverEntry::Address(address)), Some(marker)) =
            (never_entry(&sender), StoppedMarker::from_name(&kind_name))
        else {
            return self.write_locked(in_file(sender, kind_name, stopped)).await;
        };
        let address = address.to_lowercase();
        let mut changed = false;
        if stopped {
            let (person, mut settings) = self.person(database, &address).await?;
            if !settings.stops(marker) {
                settings.set_stop(marker, true);
                self.put(database, person, &settings).await?;
                changed = true;
            }
        } else {
            if let Some((person, mut settings)) = self.existing(database, &address).await?
                && settings.stops(marker)
            {
                settings.set_stop(marker, false);
                self.put(database, person, &settings).await?;
                changed = true;
            }
            changed |= self
                .write_locked(in_file(address, kind_name, false))
                .await
                .unwrap_or(false);
        }
        if changed {
            self.refresh(database).await?;
        }
        Ok(changed)
    }

    /// Write `rule`, replacing `replacing` when given, at `position` when it goes in the file.
    ///
    /// A rule that is one `from:` query for one address is kept on that correspondent; anything
    /// else is the file's.
    pub async fn put_digest(
        &self,
        database: &Store,
        replacing: Option<&str>,
        rule: &DigestRule,
        position: Option<usize>,
    ) -> Result<(), String> {
        let _writing = self.writing.lock().await;
        let config = self.config().ok_or("Digests need Postio Focus")?;
        let replaced = replacing.map(str::trim).filter(|name| !name.is_empty());
        let derived = replaced
            .and_then(|name| config.contact_digest(name))
            .cloned();
        let in_file = replaced.filter(|name| {
            self.installed
                .read()
                .expect("never poisoned")
                .as_ref()
                .is_some_and(|installed| {
                    installed
                        .config
                        .digests
                        .iter()
                        .any(|r| r.name.trim() == *name)
                })
        });

        if let Some(address) = postio_config::digest_address(rule) {
            let (person, mut settings) = self.person(database, &address).await?;
            let free = match (&settings.arrival, &settings.digest) {
                (Some(ContactArrival::Inbox), _) => false,
                (_, Some(other)) => Some(other.name.as_str()) == replaced,
                _ => true,
            };
            if free {
                settings.arrival = Some(ContactArrival::Digest);
                settings.digest = Some(postio_config::setting_of(rule));
                self.put(database, person, &settings).await?;
                if let Some(old) = derived.filter(|old| old.contact != person.get()) {
                    self.clear_digest(database, old.contact).await?;
                }
                if let Some(name) = in_file {
                    let name = name.to_owned();
                    self.write_locked(move |file| {
                        Ok(postio_config::focus_edit::remove_digest_rule(file, &name)
                            .map_err(|_| {
                                "Postio could not write that rule to config.toml".to_owned()
                            })?
                            .map(|(text, _, _)| text))
                    })
                    .await?;
                }
                return self.refresh(database).await;
            }
        }

        if let Some(old) = derived {
            self.clear_digest(database, old.contact).await?;
        }
        let rule = rule.clone();
        let name = in_file.map(str::to_owned);
        self.write_locked(move |file| {
            postio_config::focus_edit::put_digest_rule(file, name.as_deref(), &rule, position)
                .map(Some)
                .map_err(|_| "Postio could not write that rule to config.toml".to_owned())
        })
        .await?;
        self.refresh(database).await
    }

    /// Remove the rule called `name` from wherever it is kept, answering where it stood and what it
    /// was so undo can restore it.
    pub async fn remove_digest(
        &self,
        database: &Store,
        name: &str,
    ) -> Result<Option<(usize, DigestRule)>, String> {
        let _writing = self.writing.lock().await;
        let config = self.config().ok_or("Digests need Postio Focus")?;
        if let Some(owner) = config.contact_digest(name) {
            let at = config
                .digests
                .iter()
                .position(|r| r.name.trim() == name.trim());
            let kept = at.map(|at| (at, config.digests[at].clone()));
            self.clear_digest(database, owner.contact).await?;
            self.refresh(database).await?;
            return Ok(kept);
        }
        let removed: Arc<Mutex<Option<(usize, DigestRule)>>> = Arc::default();
        let slot = Arc::clone(&removed);
        let name = name.to_owned();
        self.write_locked(move |file| {
            let Some((text, at, rule)) = postio_config::focus_edit::remove_digest_rule(file, &name)
                .map_err(|_| "Postio could not write that rule to config.toml".to_owned())?
            else {
                return Ok(None);
            };
            *slot.lock().expect("never poisoned") = Some((at, rule));
            Ok(Some(text))
        })
        .await?;
        let removed = removed.lock().expect("never poisoned").take();
        Ok(removed)
    }

    async fn person(
        &self,
        database: &Store,
        address: &str,
    ) -> Result<(postio_model::ContactId, ContactSettings), String> {
        let failed = |_| "Postio could not remember that about the sender".to_owned();
        let connection = database.connect().await.map_err(failed)?;
        let person = ContactRepository::new(&connection)
            .person_for_email(&EmailAddress::new(None::<String>, address))
            .await
            .map_err(failed)?;
        let settings = ContactSettingsRepository::new(&connection)
            .get(person)
            .await
            .map_err(failed)?;
        Ok((person, settings))
    }

    async fn existing(
        &self,
        database: &Store,
        address: &str,
    ) -> Result<Option<(postio_model::ContactId, ContactSettings)>, String> {
        let failed = |_| "Postio could not read what you decided about the sender".to_owned();
        let connection = database.connect().await.map_err(failed)?;
        let Some(person) = ContactRepository::new(&connection)
            .by_address(address)
            .await
            .map_err(failed)?
        else {
            return Ok(None);
        };
        let settings = ContactSettingsRepository::new(&connection)
            .get(person.id)
            .await
            .map_err(failed)?;
        Ok(Some((person.id, settings)))
    }

    async fn put(
        &self,
        database: &Store,
        person: postio_model::ContactId,
        settings: &ContactSettings,
    ) -> Result<(), String> {
        let failed = |_| "Postio could not remember that about the sender".to_owned();
        let connection = database.connect().await.map_err(failed)?;
        ContactSettingsRepository::new(&connection)
            .put(person, settings)
            .await
            .map_err(failed)
    }

    async fn clear_digest(&self, database: &Store, contact: i64) -> Result<(), String> {
        let person = postio_model::ContactId::new(contact);
        let failed = |_| "Postio could not remember that about the sender".to_owned();
        let connection = database.connect().await.map_err(failed)?;
        let repository = ContactSettingsRepository::new(&connection);
        let mut settings = repository.get(person).await.map_err(failed)?;
        settings.digest = None;
        if settings.arrival == Some(ContactArrival::Digest) {
            settings.arrival = None;
        }
        repository.put(person, &settings).await.map_err(failed)
    }
}

fn write_file(
    path: &std::path::Path,
    edit: impl FnOnce(&str) -> Result<Option<String>, String>,
) -> Result<Option<FocusConfig>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(_) => return Err("Postio could not read config.toml".to_owned()),
    };
    if postio_config::Config::from_toml_str(&text).is_err() {
        return Err(
            "config.toml does not read right now, so Postio will not write to it; fix it and \
             try again"
                .to_owned(),
        );
    }
    let Some(edited) = edit(&text)? else {
        return Ok(None);
    };
    let config = postio_config::Config::from_toml_str(&edited)
        .map_err(|_| "Postio could not write that to config.toml".to_owned())?;
    postio_config::save::write_atomically(path, &edited)
        .map_err(|_| "Postio could not save config.toml".to_owned())?;
    Ok(Some(config.focus))
}

pub(crate) const SWEEP_WINDOW: u32 = 50;

pub(crate) async fn sweep_window(
    connection: &postio_storage::Connection,
    inbox: postio_model::MailboxId,
    after: &mut Option<(jiff::Timestamp, postio_model::MessageId)>,
) -> Result<Vec<postio_model::Message>, postio_storage::Error> {
    let messages = postio_storage::repository::MessageRepository::new(connection);
    let window = messages
        .focus_inbox_window(inbox, *after, SWEEP_WINDOW)
        .await?;
    if let Some(last) = window.last() {
        *after = Some((last.1, last.0));
    }
    let mut rows = Vec::with_capacity(window.len());
    for (id, _) in window {
        if let Some(row) = messages.get(id).await? {
            rows.push(row);
        }
    }
    Ok(rows)
}

pub(crate) fn in_the_inbox(rows: &[postio_model::Message]) -> Vec<postio_sync::FiledMessage<'_>> {
    rows.iter()
        .map(|row| postio_sync::FiledMessage {
            message: row,
            thread: row.thread_id,
            role: postio_model::MailboxRole::Inbox,
        })
        .collect()
}

/// Applies the automatic decisions deferred while arrival bodies were checked, wherever each row
/// is now, clearing each pending flag exactly once. Returns how many were offered and what happened
/// to them, so the host can announce arrivals that stayed in the inbox.
pub async fn resume_deferred_filings(
    database: &postio_storage::Store,
    pass: &dyn postio_sync::FilingPass,
    limit: u32,
) -> Result<(u32, postio_sync::FilingEffects), String> {
    let failed = |_| "Postio could not read what was waiting to be filed".to_owned();
    let connection = database.connect_background().await.map_err(failed)?;
    let ids = postio_storage::repository::MessageRepository::new(&connection)
        .pending_validation_filings(limit)
        .await
        .map_err(failed)?;
    if ids.is_empty() {
        return Ok((0, postio_sync::FilingEffects::default()));
    }
    let messages = postio_storage::repository::MessageRepository::new(&connection);
    let mut rows = Vec::with_capacity(ids.len());
    let mut roles = Vec::with_capacity(ids.len());
    let mailboxes = postio_storage::repository::MailboxRepository::new(&connection);
    for id in &ids {
        if let Some(row) = messages.get(*id).await.map_err(failed)? {
            let role = mailboxes
                .get(row.mailbox_id)
                .await
                .map_err(failed)?
                .map_or(postio_model::MailboxRole::Regular, |mailbox| mailbox.role);
            roles.push(role);
            rows.push(row);
        }
    }
    let taken = rows.len();
    let filed: Vec<postio_sync::FiledMessage<'_>> = rows
        .iter()
        .zip(&roles)
        .map(|(row, role)| postio_sync::FiledMessage {
            message: row,
            thread: row.thread_id,
            role: *role,
        })
        .collect();
    let effects = postio_storage::transaction(&connection, |scope| {
        let filed = &filed;
        async move { pass.resume_deferred(&scope, filed).await }
    })
    .await
    .map_err(|error: postio_sync::SyncError| error.to_string())?;
    Ok((u32::try_from(taken).unwrap_or(u32::MAX), effects))
}

/// How many messages a sweep of every inbox would file away now, by `config`'s filtering (FR-118):
/// read only, through the pass the sweep files with.
pub async fn sweep_preview(
    database: &postio_storage::Store,
    config: &FocusConfig,
) -> Result<u32, String> {
    let pass = postio_sync::FocusFiling::sweeping(config);
    let failed = |_| "Postio could not read the inbox to count what would move".to_owned();
    let reader = database.read().await.map_err(failed)?;
    let inboxes = postio_storage::repository::ThreadRepository::new(&reader)
        .unified_inboxes()
        .await
        .map_err(failed)?;
    let mut count = 0u32;
    for (_, inbox) in inboxes {
        let mut after = None;
        loop {
            let rows = sweep_window(&reader, inbox, &mut after)
                .await
                .map_err(failed)?;
            if rows.is_empty() {
                break;
            }
            let moving = pass
                .would_file_away(&reader, &in_the_inbox(&rows))
                .await
                .map_err(|_| "Postio could not count what would move".to_owned())?;
            count = count.saturating_add(u32::try_from(moving.len()).unwrap_or(u32::MAX));
        }
    }
    Ok(count)
}

/// What a pass of [`file_waiting`] filed from one inbox, and the archive it went to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitedFiling {
    pub account: postio_model::AccountId,
    pub inbox: postio_model::MailboxId,
    pub archive: Option<postio_model::MailboxId>,
    pub messages: Vec<postio_model::MessageId>,
}

const ASKED_OF_THE_MODEL_PER_PASS: u32 = 20;

/// Files queued arrivals as the person's model says, after every guard and rule again. A dry run
/// finds what they leave to it; only that is asked, off the runtime and before the write gate is
/// taken, since a model can take seconds a message.
pub async fn file_by_model(
    database: &Store,
    config: &FocusConfig,
    model: Arc<dyn postio_classify::ModelLayer + Send + Sync>,
    now: jiff::Timestamp,
) -> Result<Vec<WaitedFiling>, String> {
    use postio_storage::repository::{FilingModelQueueRepository, MailboxRepository};
    let failed = |_| "Postio could not ask the model about new mail".to_owned();
    let taken = FilingModelQueueRepository::new(&*database.read().await.map_err(failed)?)
        .take(ASKED_OF_THE_MODEL_PER_PASS)
        .await
        .map_err(failed)?;
    if taken.is_empty() {
        return Ok(Vec::new());
    }
    let connection = database.connect_background().await.map_err(failed)?;
    let rows = still_in_an_inbox(&connection, &taken)
        .await
        .map_err(failed)?;

    let outcomes = postio_sync::FocusFiling::asking(config, Arc::new(WouldFile))
        .outcomes(&connection, &in_the_inbox(&rows))
        .await
        .map_err(|_| "Postio could not ask the model about new mail".to_owned())?;
    let asked: Vec<postio_model::Message> = rows
        .iter()
        .zip(&outcomes)
        .filter(|(_, outcome)| {
            outcome
                .filter
                .as_ref()
                .is_some_and(|reason| reason.layer == postio_classify::Layer::Model)
        })
        .map(|(row, _)| row.clone())
        .collect();
    let answers = tokio::task::spawn_blocking(move || {
        asked
            .iter()
            .map(|row| {
                let filed = postio_sync::FiledMessage {
                    message: row,
                    thread: row.thread_id,
                    role: postio_model::MailboxRole::Inbox,
                };
                (row.id, model.filter(&filed))
            })
            .collect::<std::collections::HashMap<_, _>>()
    })
    .await
    .unwrap_or_default();

    let pass = postio_sync::FocusFiling::asking(config, Arc::new(Answered(answers)));
    let _permit = connection
        .write_gate()
        .acquire(postio_storage::WritePriority::Background)
        .await;
    let (pass, rows, taken) = (&pass, &rows, &taken);
    let effects = postio_storage::transaction(&connection, |scope| async move {
        let effects = pass.file_due(&scope, &in_the_inbox(rows), now).await?;
        FilingModelQueueRepository::new(&scope)
            .settle(taken)
            .await?;
        Ok::<_, postio_sync::SyncError>(effects)
    })
    .await
    .map_err(|_| "Postio could not file what the model asked about".to_owned())?;
    let mut filed: std::collections::BTreeMap<_, Vec<postio_model::MessageId>> =
        std::collections::BTreeMap::new();
    for row in rows.iter().filter(|row| effects.filtered.contains(&row.id)) {
        filed
            .entry((row.account_id, row.mailbox_id))
            .or_default()
            .push(row.id);
    }
    let mut by_model = Vec::with_capacity(filed.len());
    for ((account, inbox), messages) in filed {
        let archive = MailboxRepository::new(&connection)
            .by_role(account, postio_model::MailboxRole::Archive)
            .await
            .map_err(failed)?
            .map(|mailbox| mailbox.id);
        by_model.push(WaitedFiling {
            account,
            inbox,
            archive,
            messages,
        });
    }
    Ok(by_model)
}

const FILING_ON_SINCE: &str = "focus.filing_on_since";

/// Records when the Filing switch came on, so corrections made before it stop counting. Off clears
/// the record; on keeps one already there.
pub async fn note_filing_switch(
    database: &Store,
    on: bool,
    now: jiff::Timestamp,
) -> Result<(), String> {
    let failed = |_| "Postio could not record the Filing switch".to_owned();
    let connection = database.connect_background().await.map_err(failed)?;
    let settings = postio_storage::repository::SettingsRepository::new(&connection);
    let recorded = settings.get(FILING_ON_SINCE).await.map_err(failed)?;
    let recorded = recorded.is_some_and(|value| !value.is_empty());
    match (on, recorded) {
        (true, false) => settings
            .set(FILING_ON_SINCE, &now.as_millisecond().to_string())
            .await
            .map_err(failed),
        (false, true) => settings.set(FILING_ON_SINCE, "").await.map_err(failed),
        _ => Ok(()),
    }
}

/// Whether the person's corrections stop the model filing (spec 018 US8.4): over the last 30 days,
/// and since the Filing switch last came on, they restored a larger share of what it filed than of
/// what the rules filed, once it has filed at least five.
pub async fn model_filing_stopped(database: &Store, now: jiff::Timestamp) -> Result<bool, String> {
    let failed = |_| "Postio could not read what the person restored".to_owned();
    let connection = database.read().await.map_err(failed)?;
    let came_on = postio_storage::repository::SettingsRepository::new(&connection)
        .get(FILING_ON_SINCE)
        .await
        .map_err(failed)?
        .and_then(|value| value.parse::<i64>().ok())
        .and_then(|millis| jiff::Timestamp::from_millisecond(millis).ok());
    let window = now - jiff::SignedDuration::from_hours(30 * 24);
    let shares = postio_storage::repository::FilterDecisionRepository::new(&connection)
        .restores_since(came_on.map_or(window, |came_on| came_on.max(window)))
        .await
        .map_err(failed)?;
    Ok(shares.by_model >= 5
        && u64::from(shares.model_restored) * u64::from(shares.by_rules.max(1))
            > u64::from(shares.rules_restored) * u64::from(shares.by_model))
}

pub async fn forget_model_queue(database: &Store) -> Result<(), String> {
    let failed = |_| "Postio could not empty the model's queue".to_owned();
    let connection = database.connect_background().await.map_err(failed)?;
    postio_storage::repository::FilingModelQueueRepository::new(&connection)
        .clear()
        .await
        .map_err(failed)
}

async fn still_in_an_inbox(
    connection: &postio_storage::Connection,
    ids: &[postio_model::MessageId],
) -> Result<Vec<postio_model::Message>, postio_storage::Error> {
    use postio_storage::repository::{MessageRepository, ThreadRepository};
    let inboxes: std::collections::BTreeSet<_> = ThreadRepository::new(connection)
        .unified_inboxes()
        .await?
        .into_iter()
        .map(|(_, inbox)| inbox)
        .collect();
    let mut rows = Vec::with_capacity(ids.len());
    for id in ids {
        if let Some(row) = MessageRepository::new(connection)
            .get(*id)
            .await?
            .filter(|row| {
                inboxes.contains(&row.mailbox_id)
                    && !row.flags.contains(&postio_model::Flag::Flagged)
            })
        {
            rows.push(row);
        }
    }
    Ok(rows)
}

#[derive(Debug)]
struct WouldFile;

impl postio_classify::ModelLayer for WouldFile {
    fn filter(
        &self,
        _: &postio_classify::FiledMessage<'_>,
    ) -> Result<Option<postio_classify::ReasonKind>, postio_classify::Unavailable> {
        Ok(Some(postio_classify::ReasonKind::Promotion))
    }

    fn needs_action(
        &self,
        _: &postio_classify::BodyMessage<'_>,
        _: &postio_classify::OwnText<'_>,
    ) -> Result<Option<postio_classify::NeedsAction>, postio_classify::Unavailable> {
        Err(postio_classify::Unavailable)
    }
}

type Answer = Result<Option<postio_classify::ReasonKind>, postio_classify::Unavailable>;

#[derive(Debug)]
struct Answered(std::collections::HashMap<postio_model::MessageId, Answer>);

impl postio_classify::ModelLayer for Answered {
    fn filter(&self, message: &postio_classify::FiledMessage<'_>) -> Answer {
        self.0
            .get(&message.message.id)
            .cloned()
            .unwrap_or(Err(postio_classify::Unavailable))
    }

    fn needs_action(
        &self,
        _: &postio_classify::BodyMessage<'_>,
        _: &postio_classify::OwnText<'_>,
    ) -> Result<Option<postio_classify::NeedsAction>, postio_classify::Unavailable> {
        Err(postio_classify::Unavailable)
    }
}

const WAITS_PER_PAGE: u32 = 200;
const WAIT_PAGES_PER_PASS: u32 = 10;

/// Files the time-sensitive arrivals whose wait is over, by `config`'s filtering with every guard,
/// a page at a time under the background write gate. A due wait goes, filed or not: mail the
/// person moved, flagged or replied to since stays where it is.
pub async fn file_waiting(
    database: &Store,
    config: &FocusConfig,
    now: jiff::Timestamp,
) -> Result<Vec<WaitedFiling>, String> {
    use postio_storage::repository::{FilingWaitRepository, MailboxRepository, MessageRepository};
    let failed = |_| "Postio could not file the mail whose wait was over".to_owned();
    let nothing_due = FilingWaitRepository::new(&*database.read().await.map_err(failed)?)
        .due(now, 1)
        .await
        .map_err(failed)?
        .is_empty();
    if nothing_due {
        return Ok(Vec::new());
    }
    let pass = postio_sync::FocusFiling::sweeping(config);
    let connection = database.connect_background().await.map_err(failed)?;
    let inboxes: std::collections::BTreeMap<_, _> =
        postio_storage::repository::ThreadRepository::new(&connection)
            .unified_inboxes()
            .await
            .map_err(failed)?
            .into_iter()
            .map(|(account, inbox)| (inbox, account))
            .collect();
    let mut filed: std::collections::BTreeMap<_, Vec<postio_model::MessageId>> =
        std::collections::BTreeMap::new();
    for _ in 0..WAIT_PAGES_PER_PASS {
        let _permit = connection
            .write_gate()
            .acquire(postio_storage::WritePriority::Background)
            .await;
        let due = FilingWaitRepository::new(&connection)
            .due(now, WAITS_PER_PAGE)
            .await
            .map_err(failed)?;
        if due.is_empty() {
            break;
        }
        let mut rows = Vec::with_capacity(due.len());
        for id in &due {
            if let Some(row) = MessageRepository::new(&connection)
                .get(*id)
                .await
                .map_err(failed)?
                .filter(|row| {
                    inboxes.contains_key(&row.mailbox_id)
                        && !row.flags.contains(&postio_model::Flag::Flagged)
                })
            {
                rows.push(row);
            }
        }
        let (pass, rows, due) = (&pass, &rows, &due);
        let effects = postio_storage::transaction(&connection, |scope| async move {
            let effects = pass.file_due(&scope, &in_the_inbox(rows), now).await?;
            FilingWaitRepository::new(&scope).settle(due).await?;
            Ok::<_, postio_sync::SyncError>(effects)
        })
        .await
        .map_err(|_| "Postio could not file the mail whose wait was over".to_owned())?;
        for row in rows.iter().filter(|row| effects.filtered.contains(&row.id)) {
            filed
                .entry((row.account_id, row.mailbox_id))
                .or_default()
                .push(row.id);
        }
        if due.len() < WAITS_PER_PAGE as usize {
            break;
        }
    }
    let mut waited = Vec::with_capacity(filed.len());
    for ((account, inbox), messages) in filed {
        let archive = MailboxRepository::new(&connection)
            .by_role(account, postio_model::MailboxRole::Archive)
            .await
            .map_err(failed)?
            .map(|mailbox| mailbox.id);
        waited.push(WaitedFiling {
            account,
            inbox,
            archive,
            messages,
        });
    }
    Ok(waited)
}
