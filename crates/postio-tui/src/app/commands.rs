//! Top-level command dispatch, place navigation, and runtime event handling.

use super::*;

impl App {
    pub(super) fn command(&mut self, id: &str) -> Vec<Effect> {
        if let Ok(command) = id.parse::<postio_core::CommandId>()
            && self.in_results_command(command)
        {
            return self.tell(postio_focus::Input::Command(command));
        }
        if matches!(self.focus, Focus::Filtered | Focus::Digest | Focus::Capture) {
            return self.surface_command(id);
        }
        if self.focus == Focus::Rules
            && let Some(effects) = self.rules_command(id)
        {
            return effects;
        }
        if self.focus == Focus::List
            && let Ok(command) = id.parse::<postio_core::CommandId>()
            && Self::the_controllers(command)
        {
            return self.tell(postio_focus::Input::Command(command));
        }
        if self.focus == Focus::Reader
            && self.own_aim().is_none()
            && let Ok(command) = id.parse::<postio_core::CommandId>()
            && Self::the_readers(command)
        {
            return self.tell_reader(command);
        }
        match id {
            "find_in_message" => return self.open_find(),
            "find_next" => return self.find_step(true),
            "find_previous" => return self.find_step(false),
            "quit" => return self.quit(),
            // A message opened from Filtered steps through that list, which the controller does
            // not hold.
            "next_message" | "prev_message" if self.focus == Focus::Reader => {
                let by = if id == "next_message" { 1 } else { -1 };
                return self.step_filtered_open(by);
            }
            "reply" | "reply_all" | "forward"
                if matches!(self.focus, Focus::List) && self.own_aim().is_none() =>
            {
                if let Ok(command) = id.parse::<postio_core::CommandId>() {
                    return self.tell(postio_focus::Input::Command(command));
                }
            }
            "reply" | "reply_all" | "forward" => {
                let kind = match id {
                    "reply" => ReplyKind::Reply,
                    "reply_all" => ReplyKind::ReplyAll,
                    _ => ReplyKind::Forward,
                };
                let message = self
                    .reading
                    .as_ref()
                    .map(|reading| reading.shown.id)
                    .or_else(|| self.cursor_message());
                if let Some(message) = message {
                    return vec![Effect::ReplySource { kind, message }];
                }
            }
            "open_message" if self.focus == Focus::List && self.cursor_is_digest() => {
                return self.tell(postio_focus::Input::Command(
                    postio_core::CommandId::OpenMessage,
                ));
            }
            "open_message" if self.focus == Focus::List => {
                if let Some(effects) = self.result_open() {
                    return effects;
                }
                return self.tell(postio_focus::Input::Command(
                    postio_core::CommandId::OpenMessage,
                ));
            }
            "open_message" if self.focus == Focus::Reader && self.open_draft_offers_edit() => {
                if let Some(message) = self.reading.as_ref().map(|reading| reading.row) {
                    let mut effects = self.close_message();
                    effects.push(Effect::Resume(message));
                    return effects;
                }
            }
            "compose" if self.composer.is_some() => {
                self.focus = Focus::Composer;
                return vec![Effect::Redraw];
            }
            "compose" => {
                return self.tell(postio_focus::Input::Command(
                    postio_core::CommandId::Compose,
                ));
            }
            "go_to_folders" => return self.open_folders(),
            "search" => {
                return self.tell(postio_focus::Input::Command(postio_core::CommandId::Search));
            }
            "command_palette" => {
                return self.tell(postio_focus::Input::Command(
                    postio_core::CommandId::CommandPalette,
                ));
            }
            "cheat_sheet" if self.sheet.is_some() => return self.close_keys(),
            "cheat_sheet" => {
                return self.tell(postio_focus::Input::Command(
                    postio_core::CommandId::CheatSheet,
                ));
            }
            "settings" => {
                self.settings = Some(crate::settings::Settings::default());
                self.focus = Focus::Settings;
            }
            "edit_config" => return vec![Effect::EditConfig(None)],
            "add_account" => {
                self.first_run = Some(crate::first_run::FirstRun::another());
                self.focus = Focus::FirstRun;
            }
            "back" if self.focus == Focus::Reader => return self.back_from_own(),
            "picker_choose_1" | "picker_choose_2" | "picker_choose_3" | "picker_choose_4"
            | "picker_type_date" | "picker_toggle" | "picker_confirm" => {}
            "back" if self.focus != Focus::List => self.focus = Focus::List,
            "expand_all" => self.toggle_folds(),
            "show_images" => return self.allow_images(false),
            "always_show_images" => return self.allow_images(true),
            "clear_list_mail" => {
                if self.notice_offer.is_some() {
                    return self.take_up_offer();
                }
                return self.say(postio_ui::unsubscribe::NO_OFFER);
            }
            "unsubscribe" => {
                return self
                    .reading
                    .as_ref()
                    .map(|reading| vec![Effect::Unsubscribe(reading.shown.id)])
                    .unwrap_or_default();
            }
            "toggle_reading_pane" => return self.toggle_reading_pane(),
            "view_source" => return self.view_source(),
            "source_tab_verification" => {
                return self.source_tab(postio_ui::source::Tab::Verification);
            }
            "source_tab_headers" => return self.source_tab(postio_ui::source::Tab::Headers),
            "source_tab_raw" => return self.source_tab(postio_ui::source::Tab::Raw),
            "import_key" => {
                return self
                    .open
                    .raw
                    .as_ref()
                    .map(|raw| vec![Effect::ImportKeys(raw.message)])
                    .unwrap_or_default();
            }
            "open_attachment_or_link" => return self.offer_choices(),
            "more_actions" => return self.more_actions(),
            "toggle_read" => {
                self.cancel_dwell();
                return self.send("toggle_read");
            }
            "scroll_reader_down" => self.scroll_reader(1),
            "scroll_reader_up" => self.scroll_reader(-1),
            // One toggle in a terminal: reader view is the readable form of bulk mail here.
            "view_original" | "toggle_reader_view" => return self.view_original(),
            "toggle_fold" => {
                let key = |command| {
                    self.keys
                        .key_for(KeyContext::Reader, command)
                        .unwrap_or_else(|| command.to_owned())
                };
                let sentence = format!(
                    "The open message shows one message; {} and {} step through the thread",
                    key("next_in_thread"),
                    key("prev_in_thread")
                );
                return self.say(&sentence);
            }
            "accept_invite" | "decline_invite" | "tentative_invite" => {
                let message = self
                    .reading
                    .as_ref()
                    .map(|reading| reading.shown.id)
                    .or_else(|| self.cursor_message());
                if let Some(message) = message {
                    let command = id
                        .parse::<postio_core::CommandId>()
                        .unwrap_or(postio_core::CommandId::DeclineInvite);
                    return self.answer(message, command);
                }
            }
            "update_credential" => {
                if let Some(postio_ui::focus_state::Banner::SignIn { address, .. }) = self.banner()
                    && let Some(account) = self
                        .accounts
                        .iter()
                        .find(|account| account.address.address.eq_ignore_ascii_case(&address))
                {
                    self.first_run = Some(crate::first_run::FirstRun::repair(account));
                    self.focus = Focus::FirstRun;
                }
            }
            "go_to_today" => {
                return self.tell(postio_focus::Input::Command(
                    postio_core::CommandId::GoToToday,
                ));
            }
            "go_to_calendar" => {
                return self.tell(postio_focus::Input::Command(
                    postio_core::CommandId::GoToCalendar,
                ));
            }
            "go_to_filtered" => {
                return self.tell(postio_focus::Input::Command(
                    postio_core::CommandId::GoToFiltered,
                ));
            }
            "go_to_digest_rules" => return self.go_to_digest_rules(),
            "digest_rule" => {
                return self.tell(postio_focus::Input::Command(
                    postio_core::CommandId::DigestRule,
                ));
            }
            "digest_like_this" => return self.digest_like_this(),
            "capture_task" => {
                return self.tell(postio_focus::Input::Command(
                    postio_core::CommandId::CaptureTask,
                ));
            }
            "capture_note" => {
                return self.tell(postio_focus::Input::Command(
                    postio_core::CommandId::CaptureNote,
                ));
            }
            "capture_change_project" | "capture_use_subject" | "capture_write" => {
                return Vec::new();
            }
            "sweep_inbox" => {
                return self.tell(postio_focus::Input::Command(
                    postio_core::CommandId::SweepInbox,
                ));
            }
            "go_to_inbox" => return self.go_to(postio_model::mailbox::MailboxRole::Inbox),
            "go_to_sent" => return self.go_to(postio_model::mailbox::MailboxRole::Sent),
            "go_to_drafts" => return self.go_to(postio_model::mailbox::MailboxRole::Drafts),
            "go_to_flagged" => return self.go_to(postio_model::mailbox::MailboxRole::Flagged),
            "go_to_archive" => return self.go_to(postio_model::mailbox::MailboxRole::Archive),
            "go_to_snoozed" => return self.go_to(postio_model::mailbox::MailboxRole::Snoozed),
            "go_to_outbox" => return self.go_to(postio_model::mailbox::MailboxRole::Outbox),
            "go_to_junk" => return self.go_to(postio_model::mailbox::MailboxRole::Junk),
            "go_to_trash" => return self.go_to(postio_model::mailbox::MailboxRole::Trash),
            "prev_view" if self.focus == Focus::Reader => return self.back_from_own(),
            "prev_view" => {
                return self.tell(postio_focus::Input::Command(
                    postio_core::CommandId::HistoryBack,
                ));
            }
            "next_scope" => return self.next_scope(),
            other => return self.send(other),
        }
        vec![Effect::Redraw]
    }

    pub(super) fn view_original(&mut self) -> Vec<Effect> {
        let Some(member) = self.reading.as_mut().map(|reading| &mut reading.shown) else {
            return Vec::new();
        };
        let Some(body) = member.source.clone() else {
            return self.say("This message has no markup of its own to show");
        };
        if !member.reader_view && !member.original {
            return self.say("This message is already shown as its sender wrote it");
        }
        member.original = member.reader_view;
        let message = member.id;
        self.show(
            message,
            Ok(postio_client::protocol::Body::Ready {
                body,
                encoding_problems: false,
            }),
        )
    }

    pub(super) fn account_here(&self) -> Option<postio_model::AccountId> {
        self.account.or_else(|| {
            self.accounts
                .iter()
                .find(|account| account.enabled)
                .map(|account| account.id)
        })
    }

    pub(super) fn go_to(&mut self, role: postio_model::mailbox::MailboxRole) -> Vec<Effect> {
        use postio_model::mailbox::MailboxRole;
        let Some(account) = self.account_here() else {
            return Vec::new();
        };
        let scope = match role {
            MailboxRole::Flagged => Some(ListScope::Flagged(account)),
            MailboxRole::Snoozed => Some(ListScope::Snoozed(account)),
            MailboxRole::Outbox => Some(ListScope::Outbox(account)),
            MailboxRole::Inbox => Some(ListScope::Focus(postio_model::FocusScope::Inbox)),
            role => self
                .folders
                .iter()
                .find(|folder| folder.account_id == account && folder.role == role)
                .map(|folder| ListScope::Mailbox(folder.id)),
        };
        match scope {
            Some(scope) => self.open_scope(scope),
            None => self.say(&format!("This account has no {} folder", role_name(role))),
        }
    }

    pub(super) fn next_scope(&mut self) -> Vec<Effect> {
        use postio_model::mailbox::MailboxRole;
        let mut scopes: Vec<ListScope> = self
            .accounts
            .iter()
            .filter(|account| account.enabled)
            .filter_map(|account| {
                self.folders
                    .iter()
                    .find(|folder| {
                        folder.account_id == account.id && folder.role == MailboxRole::Inbox
                    })
                    .map(|folder| ListScope::Mailbox(folder.id))
            })
            .collect();
        if scopes.len() > 1 {
            scopes.push(ListScope::Unified);
        }
        if scopes.is_empty() {
            return Vec::new();
        }
        let here = match self.scope {
            Some(ListScope::Unified) => {
                scopes.iter().position(|scope| *scope == ListScope::Unified)
            }
            Some(scope) => {
                let account = self.account_of(scope);
                scopes.iter().position(|candidate| {
                    *candidate != ListScope::Unified && self.account_of(*candidate) == account
                })
            }
            None => None,
        };
        let next = here.map_or(0, |at| (at + 1) % scopes.len());
        self.open_scope(scopes[next])
    }

    pub(super) fn answer(
        &mut self,
        message: postio_model::MessageId,
        id: postio_core::CommandId,
    ) -> Vec<Effect> {
        let message = Some(message);
        self.answering = true;
        postio_core::command::answer_invite(id, message)
            .map(Effect::Send)
            .into_iter()
            .collect()
    }

    /// A move with no folder and a label with no label are half a request: `None` means "ask".
    pub(super) fn send(&mut self, id: &str) -> Vec<Effect> {
        let Ok(id) = id.parse::<postio_core::CommandId>() else {
            return Vec::new();
        };
        match id {
            postio_core::CommandId::Move
            | postio_core::CommandId::CreateFolder
            | postio_core::CommandId::AddLabel
            | postio_core::CommandId::Snooze
            | postio_core::CommandId::RemindIfNoReply => self.open_picker(id),
            id => self.send_aimed(id),
        }
    }

    pub(super) fn send_aimed(&mut self, id: postio_core::CommandId) -> Vec<Effect> {
        let reachable: Vec<postio_model::AccountId> = self
            .accounts
            .iter()
            .filter(|account| account.enabled)
            .map(|account| account.id)
            .collect();
        let (quiet, _) = postio_core::bridge::event_channel();
        if let Some(own) = self.own_aim() {
            let nothing = postio_core::Selection::These(Vec::new());
            let aim = postio_core::aim::Aim {
                scope: None,
                selection: &nothing,
                cursor: Some(own),
                rows: &self.list,
            };
            let command = postio_core::aim::command_for(id, &aim);
            postio_core::aim::mirror(&self.state, &quiet, &aim);
            return vec![Effect::Send(command)];
        }
        let selection = self.selection.selection();
        let aim = postio_core::aim::Aim {
            scope: self
                .scope
                .and_then(|scope| postio_core::aim::view_scope(scope, &reachable)),
            selection: &selection,
            cursor: self.cursor_message(),
            rows: &self.list,
        };
        let command = postio_core::aim::command_for(id, &aim);
        postio_core::aim::mirror(&self.state, &quiet, &aim);
        self.selection.clear();
        vec![Effect::Send(command)]
    }

    pub(super) fn toggle_folds(&mut self) {
        if let Some(reading) = self.reading.as_mut() {
            reading.shown.toggle_folds();
        }
    }

    pub(super) fn allow_images(&mut self, always: bool) -> Vec<Effect> {
        let Some(member) = self.reading.as_mut().map(|reading| &mut reading.shown) else {
            return Vec::new();
        };
        let nothing_held = member.held_back.remote_images + member.held_back.trackers == 0;
        if nothing_held && !always {
            return Vec::new();
        }
        member.images_allowed = true;
        if !always {
            return vec![Effect::Redraw];
        }
        let Some(address) = member.address.clone() else {
            return vec![Effect::Redraw];
        };
        self.allowlist.allow(&address);
        vec![
            Effect::Redraw,
            Effect::SaveAllowlist(self.allowlist.clone()),
        ]
    }

    pub(super) fn show(
        &mut self,
        message: postio_model::MessageId,
        answer: Result<postio_client::protocol::Body, String>,
    ) -> Vec<Effect> {
        use postio_client::protocol::Body;
        use postio_ui::reader::document::{
            Absent, Rendering, absent_html, body_html, suits_reader_view,
        };
        let absent = |state| crate::reader::from_html(&absent_html(state));
        let mut held_back = postio_ui::reader::document::HeldBack::default();
        let asked_original = self
            .reading
            .as_ref()
            .is_some_and(|reading| reading.shown.id == message && reading.shown.original);
        let mut source = None;
        let mut reader_view = false;
        let rendered = match answer {
            Ok(Body::Ready { body, .. }) if body.html.is_some() => {
                let rendering = if !asked_original && suits_reader_view(&body) {
                    Rendering::Reader
                } else {
                    Rendering::Original
                };
                reader_view = rendering == Rendering::Reader;
                source = Some(body.clone());
                // Blocked always: a terminal draws no image, so allowing changes what the notice
                // says, never what is fetched.
                let drawn = body_html(&body, postio_body::RemoteImages::Blocked, rendering);
                held_back = drawn.held_back;
                crate::reader::from_html(&drawn.html)
            }
            Ok(Body::Ready { body, .. }) => {
                crate::reader::from_text(body.text.as_deref().unwrap_or(""))
            }
            Ok(Body::Partial) => absent(Absent::Partial),
            Ok(Body::Offline) => absent(Absent::Offline),
            Ok(Body::Missing) => absent(Absent::Missing),
            Ok(Body::Empty) => absent(Absent::Empty),
            Ok(Body::ForeignDraft) => absent(Absent::ForeignDraft),
            Ok(Body::Failed) => absent(Absent::Failed),
            Err(reason) => crate::reader::from_text(&reason),
        };
        let Some(member) = self
            .reading
            .as_mut()
            .map(|reading| &mut reading.shown)
            .filter(|member| member.id == message)
        else {
            return Vec::new();
        };
        member.body = Some(rendered);
        member.source = source;
        member.reader_view = reader_view;
        member.held_back = held_back;
        member.images_allowed = member
            .address
            .as_deref()
            .is_some_and(|address| self.allowlist.is_allowed(address));
        vec![Effect::Redraw]
    }

    pub(super) fn fill_places(&mut self, contents: &crate::places::Places) -> Vec<Effect> {
        self.places = contents.clone();
        self.features = contents.features.clone();
        self.folders = contents.folders.clone();
        self.accounts = contents.accounts.clone();
        let reach = self
            .accounts
            .iter()
            .filter(|account| account.enabled)
            .map(|account| account.id)
            .collect();
        self.tell(postio_focus::Input::Accounts(reach));
        let mut told = self.tell(postio_focus::Input::Config(self.features.focus()));
        let saved = contents
            .saved
            .iter()
            .map(|saved| postio_ui::saved_search::SavedSearch {
                key: saved.key.clone(),
                name: saved.name.clone(),
                query: saved.query.clone(),
                notify: false,
            })
            .collect();
        told.extend(self.tell(postio_focus::Input::SavedSearches(saved)));
        if self.last_synced.is_none() {
            self.last_synced = contents
                .folders
                .iter()
                .filter(|folder| {
                    contents
                        .accounts
                        .iter()
                        .any(|account| account.enabled && account.id == folder.account_id)
                })
                .filter_map(|folder| folder.last_synced_at)
                .max();
        }
        for account in &contents.accounts {
            self.trackers.note_last_sync(account.id, &contents.folders);
        }
        if let Some(scope) = self.scope {
            self.account = self.account_of(scope);
        }
        if contents.accounts.is_empty() {
            if self.first_run.is_none() {
                self.first_run = Some(crate::first_run::FirstRun::default());
                self.focus = Focus::FirstRun;
            }
            return vec![Effect::Redraw];
        }
        // An account arriving from elsewhere ends the first run, unless it is this run's own
        // account with the last question still open.
        if self.first_run.as_ref().is_some_and(|run| {
            !run.leavable() && *run.status() != postio_ui::onboarding::Status::SyncWindow
        }) {
            self.first_run = None;
            self.focus = Focus::List;
        }
        let mut effects = vec![Effect::Redraw];
        effects.extend(told);
        if self.scope.is_none()
            && self.first_run.is_none()
            && contents
                .folders
                .iter()
                .any(|folder| folder.role == postio_model::mailbox::MailboxRole::Inbox)
        {
            effects.extend(self.open_scope(ListScope::Focus(postio_model::FocusScope::Inbox)));
        }
        effects
    }

    pub(super) fn named(&mut self, name: String) -> Vec<Effect> {
        let effect = match self.renaming.take() {
            Some(Renaming::Signature { .. }) if name.is_empty() => {
                return self.say("A signature needs a name");
            }
            Some(Renaming::Signature {
                account,
                signature: None,
                text,
            }) => Effect::EditSignature {
                account,
                signature: None,
                name,
                text,
            },
            Some(Renaming::Signature {
                account,
                signature,
                text,
            }) => Effect::SaveSignature {
                account,
                signature,
                name,
                text,
            },
            None => return vec![Effect::Redraw],
        };
        vec![effect, Effect::Redraw]
    }

    pub(super) fn hear(&mut self, event: &postio_core::Event) -> Vec<Effect> {
        use postio_core::Event;
        let moved = self.trackers.apply(event, self.account);
        if let Event::ConnectionChanged { account, .. }
        | Event::SyncProgress { account, .. }
        | Event::BackfillProgress { account, .. } = event
            && !self.tracked.contains(account)
        {
            self.tracked.push(*account);
        }
        if let Event::SyncProgress { done, total, .. } = event
            && done >= total
        {
            self.last_synced = Some(jiff::Timestamp::now());
        }
        match event {
            Event::Error { message, .. } => return self.say_as(Tone::Failed, message, None),
            Event::ReminderDue {
                event,
                title,
                starts,
                missed,
                ..
            } => {
                let notice = postio_ui::notify::reminder(
                    event.get(),
                    title,
                    *starts,
                    jiff::Timestamp::now(),
                    *missed,
                    &jiff::tz::TimeZone::system(),
                );
                let safe = |text: &str| postio_ui::terminal::SafeText::new(text).to_string();
                let (title, body) = (safe(&notice.title), safe(&notice.body));
                let mut effects = self.say(&format!("{title} — {body}"));
                effects.push(Effect::DesktopNotify { title, body });
                return effects;
            }
            // Only a message already drawn is read again: a read still on its way will see the
            // words, and the list is never re-read (#1788).
            Event::BodyLoaded { message, .. }
            | Event::BodyFailed { message, .. }
            | Event::BodyReachable { message, .. } => {
                let drawn = self.reading.as_ref().is_some_and(|reading| {
                    reading.shown.id == *message && reading.shown.body.is_some()
                });
                return if drawn {
                    vec![Effect::ReadBody(*message)]
                } else {
                    Vec::new()
                };
            }
            _ => {}
        }
        let mut effects = Vec::new();
        if matches!(event, Event::MailboxesChanged { .. }) {
            effects.push(Effect::RefreshPlaces);
        }
        effects.extend(self.tell(postio_focus::Input::Event(event.clone())));
        if moved {
            effects.push(Effect::Redraw);
        }
        effects
    }
}
