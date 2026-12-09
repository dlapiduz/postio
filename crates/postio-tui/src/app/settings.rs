//! Settings, signatures, and first-run key and command handling.

use super::*;

impl App {
    pub(super) fn settings_key(&mut self, key: &KeyEvent) -> Vec<Effect> {
        use crossterm::event::KeyCode;
        use postio_ui::settings::Section;
        let Some(settings) = self.settings.as_mut() else {
            return Vec::new();
        };
        if let Some(account) = settings.signatures_of() {
            return self.signatures_key(account, key);
        }
        let count = match settings.current() {
            Section::Privacy => self.allowlist.senders().count(),
            _ => self.accounts.len(),
        };
        if !settings.in_list() {
            let was = settings.current();
            match key.code {
                KeyCode::Up | KeyCode::Char('k') => settings.step(-1),
                KeyCode::Down | KeyCode::Char('j') => settings.step(1),
                KeyCode::Tab => settings.set_in_list(true),
                KeyCode::Enter if matches!(was, Section::Accounts | Section::Privacy) => {
                    settings.set_in_list(true);
                }
                KeyCode::Enter if was == Section::Calendars => {
                    return self.tell(postio_focus::Input::CalendarsSyncNow);
                }
                KeyCode::Char(' ') if was == Section::Model => return self.toggle_filing(),
                KeyCode::Enter => return vec![Effect::EditConfig(Some(was))],
                _ => {
                    if let Outcome::Command(id) = self.keys.press(key, KeyContext::Global, false) {
                        return self.settings_command(&id);
                    }
                }
            }
            let now = settings.current();
            if now == Section::Privacy && was != Section::Privacy {
                return vec![Effect::ReadPrivacy, Effect::Redraw];
            }
            if now == Section::Model && was != Section::Model {
                return vec![Effect::ReadEmbedding, Effect::Redraw];
            }
            let mut effects = self.calendars_pane(was, now);
            effects.push(Effect::Redraw);
            return effects;
        }
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => settings.step_row(-1, count),
            KeyCode::Down | KeyCode::Char('j') => settings.step_row(1, count),
            KeyCode::Tab | KeyCode::BackTab => settings.set_in_list(false),
            KeyCode::Char('s') if settings.current() == Section::Accounts => {
                let account = self
                    .accounts
                    .get(settings.row(count))
                    .map(|account| account.id);
                settings.show_signatures(account);
            }
            _ => {
                return match self.keys.press(key, KeyContext::Accounts, false) {
                    Outcome::Command(id) => self.settings_command(&id),
                    Outcome::Pending(_) | Outcome::Unhandled => Vec::new(),
                };
            }
        }
        vec![Effect::Redraw]
    }

    pub(super) fn calendars_pane(
        &mut self,
        was: postio_ui::settings::Section,
        now: postio_ui::settings::Section,
    ) -> Vec<Effect> {
        use postio_ui::settings::Section;
        match (was == Section::Calendars, now == Section::Calendars) {
            (false, true) => self.tell(postio_focus::Input::CalendarsSettingsOpened),
            (true, false) => {
                self.calendars_settings = None;
                self.tell(postio_focus::Input::CalendarsSettingsClosed)
            }
            _ => Vec::new(),
        }
    }

    pub(super) fn settings_command(&mut self, id: &str) -> Vec<Effect> {
        use postio_client::protocol::AccountOp;
        let Some(settings) = self.settings.as_mut() else {
            return Vec::new();
        };
        if settings.current() == postio_ui::settings::Section::Privacy && settings.in_list() {
            if id == "remove_account" {
                let row = settings.row(self.allowlist.senders().count());
                let sender = self.allowlist.senders().nth(row).map(str::to_owned);
                if let Some(sender) = sender {
                    self.allowlist.revoke(&sender);
                    let mut effects = self.say(&format!(
                        "Remote images from {sender} will be asked for again"
                    ));
                    effects.insert(0, Effect::SaveAllowlist(self.allowlist.clone()));
                    return effects;
                }
                return Vec::new();
            }
            if id != "back" {
                return self.command(id);
            }
        }
        let account = self
            .accounts
            .get(settings.row(self.accounts.len()))
            .cloned();
        let op = match (id, &account) {
            ("back", _) => {
                let was = settings.current();
                self.settings = None;
                self.focus = Focus::List;
                let mut effects = self.calendars_pane(was, postio_ui::settings::Section::Accounts);
                effects.push(Effect::Redraw);
                return effects;
            }
            ("undo", _) => settings.take_removed().map(AccountOp::Restore),
            ("toggle_account_enabled", Some(account)) => Some(AccountOp::SetEnabled {
                account: account.id,
                enabled: !account.enabled,
            }),
            ("remove_account", Some(account)) => {
                settings.removed(account.id);
                let sentence = match self.keys.key_for(KeyContext::Accounts, "undo") {
                    Some(key) => format!("{} removed — {key} to undo", account.display_name),
                    None => format!("{} removed", account.display_name),
                };
                let mut effects = self.say(&sentence);
                effects.push(Effect::Account(AccountOp::Remove(account.id)));
                return effects;
            }
            ("set_default_account", Some(account)) => Some(AccountOp::SetDefault(account.id)),
            ("rebuild_account_index", Some(account)) => Some(AccountOp::RebuildIndex(account.id)),
            ("map_mailbox_role", Some(account)) => {
                let account = account.id;
                return self.open_palette(Finding::Roles(account));
            }
            ("update_credential", Some(account)) => {
                self.first_run = Some(crate::first_run::FirstRun::repair(account));
                self.focus = Focus::FirstRun;
                return vec![Effect::Redraw];
            }
            _ => return self.command(id),
        };
        match op {
            Some(op) => vec![Effect::Account(op), Effect::Redraw],
            None => Vec::new(),
        }
    }

    pub(super) fn first_run_key(&mut self, key: &KeyEvent) -> Vec<Effect> {
        let Some(first_run) = self.first_run.as_mut() else {
            return Vec::new();
        };
        // Escape gives a browser sign-in up, one step back, rather than leaving the first run.
        if key.code == crossterm::event::KeyCode::Esc
            && first_run.leavable()
            && *first_run.status() != postio_ui::onboarding::Status::WaitingForBrowser
        {
            self.first_run = None;
            self.focus = if self.settings.is_some() {
                Focus::Settings
            } else {
                Focus::List
            };
            return vec![Effect::Redraw];
        }
        match first_run.key(*key) {
            crate::first_run::Asked::Nothing => vec![Effect::Redraw],
            crate::first_run::Asked::Discover(address) => {
                vec![Effect::Discover(address), Effect::Redraw]
            }
            crate::first_run::Asked::Add(submission) => {
                vec![Effect::AddAccount(submission), Effect::Redraw]
            }
            crate::first_run::Asked::BeginOAuth(submission) => {
                vec![Effect::BeginOAuth(submission), Effect::Redraw]
            }
            crate::first_run::Asked::Open(url) => {
                let mut effects = self.say("Opening the sign-in in your browser");
                effects.push(Effect::OpenLink(url));
                effects
            }
            crate::first_run::Asked::Copy(url) => {
                let mut effects = self.say("The sign-in address is on the clipboard");
                effects.push(Effect::CopyText(url));
                effects
            }
            crate::first_run::Asked::CancelOAuth(address) => {
                vec![Effect::CancelOAuth(address), Effect::Redraw]
            }
            crate::first_run::Asked::Start(window) => {
                self.first_run = None;
                self.focus = Focus::List;
                vec![
                    Effect::SaveSyncWindow(window),
                    Effect::RefreshPlaces,
                    Effect::Redraw,
                ]
            }
        }
    }

    pub(super) fn signatures_key(
        &mut self,
        account: postio_model::AccountId,
        key: &KeyEvent,
    ) -> Vec<Effect> {
        use crossterm::event::KeyCode;
        // Asked of the keymap only for a key the list does not use itself.
        let listed = matches!(
            key.code,
            KeyCode::Up
                | KeyCode::Down
                | KeyCode::Char('k' | 'j' | 'n' | 'r')
                | KeyCode::Esc
                | KeyCode::Tab
                | KeyCode::BackTab
                | KeyCode::Enter
        );
        let deleting = !listed
            && matches!(
                self.keys.press(key, KeyContext::Accounts, false),
                Outcome::Command(id) if id == "remove_account"
            );
        let remove_key = self.keys.key_for(KeyContext::Accounts, "remove_account");
        let signatures = self
            .accounts
            .iter()
            .find(|candidate| candidate.id == account)
            .map(|candidate| candidate.signatures.clone())
            .unwrap_or_default();
        let Some(settings) = self.settings.as_mut() else {
            return Vec::new();
        };
        let here = signatures
            .get(settings.signature(signatures.len()))
            .cloned();
        if !deleting {
            settings.keep();
        }
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => settings.step_signature(-1, signatures.len()),
            KeyCode::Down | KeyCode::Char('j') => {
                settings.step_signature(1, signatures.len());
            }
            KeyCode::Esc | KeyCode::Tab | KeyCode::BackTab => settings.show_signatures(None),
            KeyCode::Enter => {
                if let Some(signature) = here {
                    return vec![Effect::EditSignature {
                        account,
                        signature: Some(signature.id),
                        name: signature.name,
                        text: signature.text,
                    }];
                }
            }
            KeyCode::Char('n') => {
                self.renaming = Some(Renaming::Signature {
                    account,
                    signature: None,
                    text: String::new(),
                });
                return self.open_palette(Finding::Rename);
            }
            KeyCode::Char('r') => {
                if let Some(signature) = here {
                    self.renaming = Some(Renaming::Signature {
                        account,
                        signature: Some(signature.id),
                        text: signature.text,
                    });
                    let effects = self.open_palette(Finding::Rename);
                    if let Some(palette) = self.palette.as_mut() {
                        palette.input = tui_input::Input::default().with_value(signature.name);
                    }
                    return effects;
                }
            }
            _ if deleting => {
                if let Some(signature) = here {
                    if settings.confirm_delete(signature.id) {
                        return vec![Effect::DeleteSignature(signature.id), Effect::Redraw];
                    }
                    let name = postio_ui::terminal::SafeText::new(&signature.name);
                    let again = remove_key.unwrap_or_else(|| "it".to_owned());
                    return self.say(&format!(
                        "Delete the signature “{name}”? Press {again} again to delete it; \
                         anything else keeps it"
                    ));
                }
            }
            _ => {}
        }
        vec![Effect::Redraw]
    }
}
