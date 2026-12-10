//! Digests, rules, filtered, calendar, Today, contacts, results, and popovers on [`FocusWindow`].

use super::*;

impl FocusWindow {
    pub(super) fn dismiss_marker(&self) {
        if let Some(reading) = self.reading().filter(|reading| reading.is_open()) {
            let Some(message) = reading.shown() else {
                return;
            };
            reading.clear_marker();
            // The controller aims it at the message it shows; one the window showed itself (a hit,
            // a digest's email) it does not know.
            if self.pane().and_then(|pane| pane.feed().reading()) == Some(message) {
                self.cursor_command(CommandId::DismissMarker);
            } else {
                self.post(Command::DismissMarker {
                    target: MessageTarget::Messages(vec![message]),
                    dismissed: true,
                });
            }
            return;
        }
        self.cursor_command(CommandId::DismissMarker);
    }

    pub(super) fn digest_at_cursor(&self) -> Option<crate::list::Digest> {
        match self.cursor_row()? {
            FocusRow::Digest(digest) => Some(digest),
            _ => None,
        }
    }

    pub(super) fn archive_digest(&self, delivery: postio_model::DeliveryId) {
        if let Some(pane) = self.pane() {
            pane.feed()
                .input(postio_focus::Input::ArchiveDigest(delivery));
        }
    }

    pub(super) fn open_digest(&self, digest: crate::list::Digest) {
        let imp = self.imp();
        let Some(client) = imp.client.borrow().clone() else {
            return;
        };
        let window = imp.digest_window.borrow().clone();
        let window = window.unwrap_or_else(|| {
            let window = crate::digest::DigestWindow::new(
                client,
                &self.keymap(),
                &crate::open::allowlist_path(),
            );
            window.connect_action(glib::clone!(
                #[weak(rename_to = focus)]
                self,
                move |action| focus.digest_action(action)
            ));
            imp.digest_window.replace(Some(Rc::clone(&window)));
            window
        });
        let rule_when = imp
            .focus_config
            .borrow()
            .digests
            .iter()
            .find(|rule| rule.name.trim() == digest.rule.trim())
            .and_then(postio_ui::digest::rule_when);
        window.show(self, digest, rule_when);
        crate::a11y::teach_shortcuts(window.dialog());
        crate::motion::keep_to_budget(window.dialog());
    }

    pub fn digest(&self) -> Option<Rc<crate::digest::DigestWindow>> {
        self.visible_dialog()
            .filter(|dialog| dialog.widget_name() == crate::digest::DIALOG_NAME)?;
        self.imp().digest_window.borrow().clone()
    }

    pub(super) fn digest_action(&self, action: crate::digest::DigestAction) {
        use crate::digest::DigestAction;
        let Some(window) = self.imp().digest_window.borrow().clone() else {
            return;
        };
        match action {
            DigestAction::ArchiveAll => {
                if let Some(digest) = window.digest() {
                    window.close();
                    self.archive_digest(digest.delivery);
                }
            }
            DigestAction::EditRule => {
                if let Some(digest) = window.digest() {
                    self.edit_digest_rule(&digest.rule);
                }
            }
            DigestAction::Open { message, subject } => {
                if let Some(reading) = self.reading_dialog() {
                    self.place_reading();
                    reading.show_found(self, message, &subject, None);
                }
            }
        }
    }

    pub(super) fn digest_key(&self, outcome: Outcome) -> glib::Propagation {
        let Outcome::Command(id) = outcome else {
            return match outcome {
                Outcome::Pending(_) => glib::Propagation::Stop,
                _ => glib::Propagation::Proceed,
            };
        };
        let Some(window) = self.imp().digest_window.borrow().clone() else {
            return glib::Propagation::Proceed;
        };
        match id.parse::<CommandId>() {
            Ok(CommandId::Back) => {
                if !window.back() {
                    window.close();
                }
            }
            Ok(CommandId::Archive) => self.digest_action(crate::digest::DigestAction::ArchiveAll),
            Ok(CommandId::DigestRule) => self.digest_action(crate::digest::DigestAction::EditRule),
            Ok(CommandId::NextReference) => window.step_reference(1),
            Ok(CommandId::PrevReference) => window.step_reference(-1),
            Ok(CommandId::ToggleDigestSummary) => window.toggle_summary(),
            Ok(CommandId::StopDigestingSender) => {
                if let Some(message) = window.focused() {
                    self.ask_stop_digesting(&message);
                }
            }
            Ok(CommandId::Unsubscribe) => {
                if let Some(message) = window.focused() {
                    self.unsubscribe(message.id);
                }
            }
            Ok(CommandId::Undo) => self.act(CommandId::Undo),
            Ok(CommandId::NextMessage) => window.step(1),
            Ok(CommandId::PrevMessage) => window.step(-1),
            Ok(CommandId::OpenMessage) => window.open_focused(),
            Ok(CommandId::GoToInbox) => window.close(),
            _ => return glib::Propagation::Proceed,
        }
        glib::Propagation::Stop
    }

    pub(super) fn ask_stop_digesting(&self, message: &postio_model::listing::MessageSummary) {
        let sender = message
            .from
            .as_ref()
            .map(|from| from.address.clone())
            .unwrap_or_default();
        let dialog = adw::AlertDialog::new(
            Some(&postio_ui::focus_target::stop_digesting_title(&sender)),
            Some(postio_ui::focus_target::STOP_DIGESTING_BODY),
        );
        dialog.set_widget_name(STOP_DIALOG);
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("stop", "Stop digesting");
        dialog.set_response_appearance("stop", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("stop"));
        dialog.set_close_response("cancel");
        let id = message.id;
        dialog.connect_response(
            None,
            glib::clone!(
                #[weak(rename_to = window)]
                self,
                move |_, response| {
                    if response == "stop" {
                        window.post(Command::StopDigestingSender {
                            target: MessageTarget::Messages(vec![id]),
                            stopped: true,
                            kept: None,
                        });
                    }
                }
            ),
        );
        dialog.present(Some(self));
    }

    pub fn print_to_file(&self, path: std::path::PathBuf) {
        self.imp().print_export.replace(Some(path));
    }

    pub fn printed_pages(&self) -> usize {
        self.imp().printed_pages.get()
    }

    pub(super) fn print(&self, message: MessageId) {
        let Some(client) = self.imp().client.borrow().clone() else {
            return;
        };
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = window)]
            self,
            async move {
                // POSTIO-GLIB-SAFE: a oneshot receive; the host answers on its runtime (ADR 0041).
                let printed = match client.print_messages(message).await {
                    Ok(printed) => printed,
                    Err(error) => {
                        window.imp().toast.show_notice(&error.to_string());
                        window.follow_toast();
                        return;
                    }
                };
                let allowed = postio_ui::allowlist::RemoteImageAllowList::load();
                let document = postio_ui::reader::print::print_document(
                    &printed.subject,
                    &printed.messages,
                    |address| allowed.is_allowed(address),
                    &mut postio_ui::reader::document::RenderCache::default(),
                );
                let export = window.imp().print_export.borrow().clone();
                let shown = window.clone();
                postio_widgets::print::print(window.upcast_ref(), document, export, move |pages| {
                    shown.imp().printed_pages.set(pages);
                });
            }
        ));
    }

    pub(super) fn ask_controller(&self, question: &postio_focus::Confirm) {
        let dialog = adw::AlertDialog::new(Some(&question.heading), Some(&question.body));
        dialog.set_widget_name(CONFIRM_DIALOG);
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("yes", &question.confirm);
        if question.destructive {
            dialog.set_response_appearance("yes", adw::ResponseAppearance::Destructive);
        }
        dialog.set_default_response(Some("yes"));
        dialog.set_close_response("cancel");
        let token = question.token;
        dialog.connect_response(
            None,
            glib::clone!(
                #[weak(rename_to = window)]
                self,
                move |_, response| {
                    if response == "yes"
                        && let Some(pane) = window.pane()
                    {
                        pane.feed().input(postio_focus::Input::Confirmed(token));
                    }
                }
            ),
        );
        dialog.present(Some(self));
    }

    pub fn controller_confirmation(&self) -> Option<adw::AlertDialog> {
        self.visible_dialog()
            .filter(|dialog| dialog.widget_name() == CONFIRM_DIALOG)
            .and_then(|dialog| dialog.downcast().ok())
    }

    pub fn stop_digesting_confirmation(&self) -> Option<adw::AlertDialog> {
        self.visible_dialog()
            .filter(|dialog| dialog.widget_name() == STOP_DIALOG)
            .and_then(|dialog| dialog.downcast().ok())
    }

    /// One toast: when the list left mail behind it says so and offers the one action `[focus]
    /// after_unsubscribe` names; otherwise it only confirms (#1952). It never blocks.
    pub(super) fn unsubscribe(&self, message: MessageId) {
        let Some(client) = self.imp().client.borrow().clone() else {
            return;
        };
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = window)]
            self,
            async move {
                // POSTIO-GLIB-SAFE: a client call is a oneshot receive.
                let name = match client.unsubscribe(message).await {
                    Ok(name) => name,
                    Err(error) => {
                        window.imp().toast.show_notice(&error.to_string());
                        window.follow_toast();
                        return;
                    }
                };
                // POSTIO-GLIB-SAFE: a client call is a oneshot receive.
                let found = client.list_mail(message).await.ok();
                window.confirm_unsubscribed(&name, found);
            }
        ));
    }

    pub(super) fn confirm_unsubscribed(
        &self,
        name: &str,
        found: Option<postio_client::protocol::ListMailFound>,
    ) {
        use postio_ui::unsubscribe::{SweepScope, sweep_notice};
        let action = self.imp().focus_config.borrow().after_unsubscribe;
        let notice = found.as_ref().and_then(|found| {
            sweep_notice(
                &SweepScope::ListId(name.to_owned()),
                found.ids.len(),
                found.more,
                action,
            )
        });
        let (Some(notice), Some(found)) = (notice, found) else {
            self.imp()
                .toast
                .show_notice(&postio_ui::focus_target::unsubscribed(name));
            self.follow_toast();
            return;
        };
        let ids = found.ids;
        let taken = notice.clone();
        self.imp().toast.show_offer(
            &notice.text,
            &notice.button,
            postio_ui::hints::key(&self.keymap(), CommandId::ClearListMail),
            glib::clone!(
                #[weak(rename_to = window)]
                self,
                move || window.post(taken.command(ids.clone()))
            ),
        );
        self.follow_toast();
    }

    pub(super) fn edit_digest_rule(&self, name: &str) {
        let rule = self
            .imp()
            .focus_config
            .borrow()
            .digests
            .iter()
            .find(|rule| rule.name.trim() == name.trim())
            .cloned();
        let Some(rule) = rule else {
            self.imp()
                .toast
                .show_notice(postio_ui::focus_target::RULE_MISSING);
            self.follow_toast();
            return;
        };
        if let Some(dialog) = self.rule_dialog_built() {
            dialog.open_edit(self, &rule);
            crate::a11y::teach_shortcuts(dialog.dialog());
            crate::motion::keep_to_budget(dialog.dialog());
        }
    }

    pub(super) fn new_digest_rule(&self) {
        let senders = self.aimed_senders();
        if senders.is_empty() {
            return;
        }
        let like_this = self.aimed_message_for_like_this();
        if let Some(dialog) = self.rule_dialog_built() {
            dialog.open_new(self, &senders, like_this);
            crate::a11y::teach_shortcuts(dialog.dialog());
            crate::motion::keep_to_budget(dialog.dialog());
        }
    }

    /// Only when the user has brought a model with `like_this` on; whether it connects is a further
    /// question left to `Client::digest_like_this`.
    pub(super) fn aimed_message_for_like_this(&self) -> Option<MessageId> {
        let enabled = self
            .imp()
            .focus_config
            .borrow()
            .model_for(postio_config::model::ModelFeature::LikeThis)
            .is_some();
        postio_ui::focus_target::like_this_message(
            &self.selection(),
            enabled,
            self.cursor_row().as_ref(),
        )
    }

    pub(super) fn aimed_senders(&self) -> Vec<postio_model::EmailAddress> {
        let resident = self
            .pane()
            .map(|pane| {
                let list = pane.feed().list();
                (0..list.n_items())
                    .filter_map(|position| {
                        list.item(position)
                            .and_downcast::<RowObject>()
                            .and_then(|row| row.item())
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let rows =
            postio_ui::focus_target::aimed_rows(&self.selection(), self.cursor_row(), resident);
        postio_ui::focus_target::senders(&rows)
    }

    pub fn set_timeline(&self, timeline: postio_widgets::startup::Timeline) {
        self.imp().timeline.replace(Some(timeline));
    }

    pub fn timeline(&self) -> Option<postio_widgets::startup::Timeline> {
        self.imp().timeline.borrow().clone()
    }

    pub fn set_config_path(&self, path: Option<std::path::PathBuf>) {
        self.imp().config_path.replace(path);
    }

    pub(super) fn save_search(&self, save: &postio_focus::SaveSearch) {
        let path = self.imp().config_path.borrow().clone();
        let saved = postio_focus::save_search(path.as_deref(), save);
        if let Ok(saved) = &saved {
            self.imp().saved.replace(saved.searches.clone());
        }
        if let Some(pane) = self.pane() {
            pane.feed().input(postio_focus::Input::SearchSaved(saved));
        }
    }

    pub(super) fn show_proposal(&self, view: Option<&postio_ui::proposal::ReviewView>) {
        let imp = self.imp();
        let Some(view) = view else {
            if let Some(open) = imp.proposal.take() {
                open.dialog().force_close();
            }
            return;
        };
        let fresh = imp.proposal.borrow().is_none();
        if fresh {
            let open = crate::proposal::ProposalDialog::new(glib::clone!(
                #[weak(rename_to = window)]
                self,
                move |command| window.run_in_controller(command)
            ));
            open.dialog().connect_closed(glib::clone!(
                #[weak(rename_to = window)]
                self,
                move |_| {
                    window.imp().proposal.take();
                    window.sync_surfaces();
                }
            ));
            imp.proposal.replace(Some(open));
        }
        let open = imp.proposal.borrow();
        let Some(open) = open.as_ref() else {
            return;
        };
        open.show(view);
        if fresh {
            open.dialog().present(Some(self));
        }
        open.focus_away_from_delete();
    }

    pub fn proposal_said(&self) -> Option<Vec<String>> {
        self.imp()
            .proposal
            .borrow()
            .as_ref()
            .map(crate::proposal::ProposalDialog::texts)
    }

    pub fn rules(&self) -> Option<Rc<crate::rules::RulesView>> {
        let imp = self.imp();
        if imp.pages.visible_child_name().as_deref() != Some(RULES) {
            return None;
        }
        imp.rules_view.borrow().clone()
    }

    pub(super) fn show_rules(&self) {
        let imp = self.imp();
        let Some(client) = imp.client.borrow().clone() else {
            return;
        };
        let view = imp.rules_view.borrow().clone();
        let view = view.unwrap_or_else(|| {
            let view = crate::rules::RulesView::new(client, &self.keymap());
            view.connect_action(glib::clone!(
                #[weak(rename_to = window)]
                self,
                move |action| window.rules_action(action)
            ));
            imp.pages.add_named(view.widget(), Some(RULES));
            imp.rules_view.replace(Some(Rc::clone(&view)));
            view
        });
        imp.pages.set_visible_child_name(RULES);
        // `RulesView::show` teaches its own caps: it redraws rows once `read_holds`'s fetch lands,
        // and a call only here would miss those.
        view.open(imp.focus_config.borrow().digests.clone());
    }

    /// What only the inbox answers is refused there, so a key does not act on mail nobody can see.
    pub(super) fn rules_act(&self, id: CommandId) -> bool {
        let Some(view) = self.rules() else {
            return false;
        };
        match id {
            CommandId::Back | CommandId::GoToInbox => self.leave_filtered(),
            CommandId::NextMessage => view.step(1),
            CommandId::PrevMessage => view.step(-1),
            CommandId::OpenMessage => {
                if let Some((name, _)) = view.focused() {
                    self.edit_digest_rule(&name);
                }
            }
            CommandId::Delete => {
                if let Some((name, holds)) = view.focused() {
                    self.ask_remove_rule(&name, holds);
                }
            }
            CommandId::GoToDigestRules
            | CommandId::GoToFiltered
            | CommandId::Undo
            | CommandId::CheatSheet
            | CommandId::Quit
            | CommandId::CloseWindow
            | CommandId::Search
            | CommandId::CommandPalette => return false,
            _ => {}
        }
        true
    }

    pub(super) fn rules_action(&self, action: crate::rules::RulesAction) {
        use crate::rules::RulesAction;
        match action {
            RulesAction::Back => self.leave_filtered(),
            RulesAction::Edit(name) => self.edit_digest_rule(&name),
            RulesAction::Remove { name, holds } => self.ask_remove_rule(&name, holds),
        }
    }

    /// No undo takes that mail back into the rule, so this is the one place the list asks first.
    pub(super) fn ask_remove_rule(&self, name: &str, holds: u32) {
        let dialog = adw::AlertDialog::new(
            Some(&postio_ui::focus_target::remove_rule_title(name)),
            Some(&postio_ui::digest::remove_body(holds)),
        );
        dialog.set_widget_name(REMOVE_RULE_DIALOG);
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("remove", "Remove rule");
        dialog.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
        dialog.set_close_response("cancel");
        let name = name.to_owned();
        dialog.connect_response(
            None,
            glib::clone!(
                #[weak(rename_to = window)]
                self,
                move |_, response| {
                    if response == "remove" {
                        window.remove_rule(name.clone());
                    }
                }
            ),
        );
        dialog.present(Some(self));
    }

    pub fn remove_rule_confirmation(&self) -> Option<adw::AlertDialog> {
        self.visible_dialog()
            .filter(|dialog| dialog.widget_name() == REMOVE_RULE_DIALOG)
            .and_then(|dialog| dialog.downcast().ok())
    }

    pub(super) fn remove_rule(&self, name: String) {
        let Some(client) = self.imp().client.borrow().clone() else {
            return;
        };
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = window)]
            self,
            async move {
                // POSTIO-GLIB-SAFE: a client call is a oneshot receive.
                let removed = client.delete_digest_rule(name.clone()).await;
                let said = match removed {
                    Ok(released) => {
                        window
                            .imp()
                            .focus_config
                            .borrow_mut()
                            .digests
                            .retain(|rule| rule.name != name);
                        if let Some(view) = window.imp().rules_view.borrow().as_ref() {
                            view.forget(&name);
                        }
                        postio_ui::focus_target::rule_removed(&name, released)
                    }
                    Err(error) => error.to_string(),
                };
                window.imp().toast.show_notice(&said);
                window.follow_toast();
            }
        ));
    }

    pub(super) fn rule_dialog_built(&self) -> Option<Rc<crate::rule_dialog::RuleDialog>> {
        let imp = self.imp();
        let client = imp.client.borrow().clone()?;
        let dialog = imp.rule_dialog.borrow().clone();
        Some(dialog.unwrap_or_else(|| {
            let dialog = crate::rule_dialog::RuleDialog::new(client, &self.keymap());
            dialog.connect_saved(glib::clone!(
                #[weak(rename_to = window)]
                self,
                move |name| {
                    window
                        .imp()
                        .toast
                        .show_notice(&postio_ui::focus_target::rule_saved(&name));
                    window.follow_toast();
                }
            ));
            imp.rule_dialog.replace(Some(Rc::clone(&dialog)));
            dialog
        }))
    }

    pub fn rule_dialog(&self) -> Option<Rc<crate::rule_dialog::RuleDialog>> {
        self.visible_dialog()
            .filter(|dialog| dialog.widget_name() == crate::rule_dialog::DIALOG_NAME)?;
        self.imp().rule_dialog.borrow().clone()
    }

    pub fn sweep_confirmation(&self) -> Option<adw::AlertDialog> {
        self.visible_dialog()
            .filter(|dialog| dialog.widget_name() == SWEEP_DIALOG)
            .and_then(|dialog| dialog.downcast().ok())
    }

    pub(super) fn ask_sweep(&self) {
        let Some(client) = self.imp().client.borrow().clone() else {
            return;
        };
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = window)]
            self,
            async move {
                // POSTIO-GLIB-SAFE: a oneshot receive; the host answers on its runtime (ADR 0041).
                let counted = client.sweep_preview().await;
                let count = match counted {
                    Ok(count) => count,
                    Err(error) => {
                        window.imp().toast.show_notice(&error.to_string());
                        window.follow_toast();
                        return;
                    }
                };
                if count == 0 {
                    window
                        .imp()
                        .toast
                        .show_notice(postio_ui::filtered::SWEEP_NOTHING);
                    window.follow_toast();
                    return;
                }
                let undo = postio_ui::hints::key(&window.keymap(), CommandId::Undo);
                let dialog = adw::AlertDialog::new(
                    Some(postio_ui::filtered::SWEEP_HEADING),
                    Some(&postio_ui::filtered::sweep_body(count, undo.as_deref())),
                );
                dialog.set_widget_name(SWEEP_DIALOG);
                dialog.add_response("cancel", "Cancel");
                dialog.add_response("sweep", &postio_ui::filtered::sweep_action(count));
                dialog.set_response_appearance("sweep", adw::ResponseAppearance::Suggested);
                dialog.set_default_response(Some("sweep"));
                dialog.set_close_response("cancel");
                dialog.connect_response(
                    None,
                    glib::clone!(
                        #[weak]
                        window,
                        move |_, response| {
                            if response == "sweep" {
                                window.post(Command::SweepInbox);
                            }
                        }
                    ),
                );
                dialog.present(Some(&window));
            }
        ));
    }

    pub fn filtered(&self) -> Option<Rc<crate::filtered::FilteredView>> {
        let imp = self.imp();
        if imp.pages.visible_child_name().as_deref() != Some(FILTERED) {
            return None;
        }
        imp.filtered.borrow().clone()
    }

    pub(super) fn show_filtered(&self) {
        let imp = self.imp();
        let Some(pane) = self.pane() else {
            return;
        };
        let view = imp.filtered.borrow().clone();
        // A view still here from the last visit is shown empty: its rows were the controller's
        // then, not now.
        if let Some(view) = &view {
            view.clear();
        }
        let view = view.unwrap_or_else(|| {
            let feed = pane.feed().clone();
            let view = crate::filtered::FilteredView::new(
                &self.keymap(),
                move |input| feed.input(input),
                glib::clone!(
                    #[weak(rename_to = window)]
                    self,
                    move |command| window.run_in_controller(command)
                ),
            );
            view.connect_action(glib::clone!(
                #[weak(rename_to = window)]
                self,
                move |action| window.filtered_action(action)
            ));
            imp.pages.add_named(view.widget(), Some(FILTERED));
            imp.filtered.replace(Some(Rc::clone(&view)));
            view
        });
        imp.pages.set_visible_child_name(FILTERED);
        view.focus_list();
    }

    pub fn chrome_section(&self) -> String {
        self.imp()
            .chrome
            .borrow()
            .as_ref()
            .map(|chrome| chrome.section_said())
            .unwrap_or_default()
    }

    pub fn calendar(&self) -> Option<Rc<crate::calendar::AgendaView>> {
        let imp = self.imp();
        if imp.body.visible_child_name().as_deref() != Some(CALENDAR) {
            return None;
        }
        imp.calendar.borrow().clone()
    }

    pub(super) fn show_calendar_screen(
        &self,
        screen: &postio_ui::calendar::screen::CalendarScreen,
    ) {
        if let Some((_, popped)) = self.imp().calendar_window.borrow().as_ref() {
            popped.show_screen(screen);
            return;
        }
        let Some(view) = self.calendar_host() else {
            return;
        };
        let imp = self.imp();
        view.show_screen(screen);
        if imp.body.visible_child_name().as_deref() != Some(CALENDAR) {
            imp.body.set_visible_child_name(CALENDAR);
            view.focus_list();
        }
    }

    pub fn today(&self) -> Option<Rc<crate::today::TodayView>> {
        let imp = self.imp();
        if imp.body.visible_child_name().as_deref() != Some(TODAY) {
            return None;
        }
        imp.today.borrow().clone()
    }

    pub(super) fn show_today(&self, screen: &postio_ui::today::TodayScreen) {
        let imp = self.imp();
        let view = imp.today.borrow().clone();
        let view = view.unwrap_or_else(|| {
            let view = crate::today::TodayView::new(Rc::new(glib::clone!(
                #[weak(rename_to = window)]
                self,
                move |place| {
                    if let Some(pane) = window.pane() {
                        pane.feed().input(postio_focus::Input::TodayPoint(place));
                    }
                    window.press_command(CommandId::OpenMessage);
                }
            )));
            imp.body.add_named(view.widget(), Some(TODAY));
            imp.today.replace(Some(Rc::clone(&view)));
            view
        });
        view.show(screen);
        if imp.body.visible_child_name().as_deref() != Some(TODAY) {
            imp.body.set_visible_child_name(TODAY);
            view.focus();
        }
    }

    pub(super) fn show_calendar(&self, frame: &postio_focus::CalendarView) {
        let Some(view) = self.calendar_host() else {
            return;
        };
        let imp = self.imp();
        view.show_frame(frame);
        if imp.body.visible_child_name().as_deref() != Some(CALENDAR) {
            imp.body.set_visible_child_name(CALENDAR);
            view.focus_list();
        }
    }

    pub(super) fn calendar_host(&self) -> Option<Rc<crate::calendar::AgendaView>> {
        let imp = self.imp();
        let pane = self.pane()?;
        let view = imp.calendar.borrow().clone();
        let view = view.unwrap_or_else(|| {
            let view = crate::calendar::AgendaView::new(
                pane.feed().clone(),
                glib::clone!(
                    #[weak(rename_to = window)]
                    self,
                    move |command| window.press_command(command)
                ),
            );
            imp.body.add_named(view.widget(), Some(CALENDAR));
            imp.calendar.replace(Some(Rc::clone(&view)));
            view
        });
        Some(view)
    }

    pub fn contacts(&self) -> Option<Rc<crate::contacts::ContactsView>> {
        let imp = self.imp();
        if imp.body.visible_child_name().as_deref() != Some(CONTACTS) {
            return None;
        }
        imp.contacts.borrow().clone()
    }

    pub fn results(&self) -> Option<Rc<crate::results::ResultsPane>> {
        let imp = self.imp();
        if imp.body.visible_child_name().as_deref() != Some(RESULTS) {
            return None;
        }
        imp.results.borrow().clone()
    }

    pub(super) fn show_results(&self, frame: &postio_focus::ResultsView) {
        let imp = self.imp();
        let Some(pane) = self.pane() else {
            return;
        };
        let view = imp.results.borrow().clone();
        let view = view.unwrap_or_else(|| {
            let view = crate::results::ResultsPane::new(
                pane.feed().clone(),
                glib::clone!(
                    #[weak(rename_to = window)]
                    self,
                    move |command| window.press_command(command)
                ),
            );
            imp.body.add_named(view.widget(), Some(RESULTS));
            imp.results.replace(Some(Rc::clone(&view)));
            view
        });
        view.show(frame);
        if imp.body.visible_child_name().as_deref() != Some(RESULTS) {
            imp.body.set_visible_child_name(RESULTS);
            if let Some(chrome) = imp.chrome.borrow().as_ref() {
                chrome.show_query(Some(view.query_field().upcast_ref()));
            }
            view.focus();
        }
    }

    pub(super) fn leave_results(&self) {
        let imp = self.imp();
        if imp.body.visible_child_name().as_deref() == Some(RESULTS) {
            imp.body.set_visible_child_name(MAIL);
            self.focus_list();
        }
        if let Some(chrome) = imp.chrome.borrow().as_ref() {
            chrome.show_query(None);
        }
        // The page is kept for the next search, and the controller says "found nothing" of the
        // results it holds: once they are left it holds none.
        if let Some(results) = imp.results.borrow().as_ref() {
            results.show_relaxations(None);
        }
    }

    pub(super) fn show_contacts(&self, frame: &postio_focus::ContactsView) {
        let imp = self.imp();
        let Some(pane) = self.pane() else {
            return;
        };
        let view = imp.contacts.borrow().clone();
        let view = view.unwrap_or_else(|| {
            let view = crate::contacts::ContactsView::new(
                pane.feed().clone(),
                glib::clone!(
                    #[weak(rename_to = window)]
                    self,
                    move |command| window.press_command(command)
                ),
            );
            imp.body.add_named(view.widget(), Some(CONTACTS));
            imp.contacts.replace(Some(Rc::clone(&view)));
            view
        });
        view.show_frame(frame);
        if imp.body.visible_child_name().as_deref() != Some(CONTACTS) {
            imp.body.set_visible_child_name(CONTACTS);
            view.focus_list();
        }
    }

    /// Nothing is merged: the look-alikes wait in the review.
    pub(super) fn contacts_import(&self) {
        let weak = self.downgrade();
        // POSTIO-CONSENT: a file is read only because somebody chose it in
        // the file chooser; it is parsed on this computer and nothing is
        // uploaded.
        self.pick_place(crate::chooser::SavePick::Cards, move |path| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let Some(client) = window.imp().client.borrow().clone() else {
                return;
            };
            let Ok(bytes) = std::fs::read(&path) else {
                window.show_toast(
                    "Postio could not read that file.",
                    &postio_focus::ToastKind::Notice,
                );
                return;
            };
            glib::spawn_future_local(async move {
                // POSTIO-GLIB-SAFE: one client call, a oneshot receive.
                match client.import_contacts(bytes).await {
                    Ok(summary) => {
                        if let Some(pane) = window.pane() {
                            pane.feed().input(postio_focus::Input::ContactsImported {
                                made: summary.made.clone(),
                                touched: summary.touched.clone(),
                            });
                        }
                        let sheet =
                            postio_ui::contacts_io::import_sheet(&summary, &window.keymap());
                        window.show_contacts_io(sheet);
                    }
                    Err(error) => {
                        window.show_toast(&error.to_string(), &postio_focus::ToastKind::Notice)
                    }
                }
            });
        });
    }

    pub(super) fn contacts_export(&self) {
        let words = postio_ui::contacts_io::panel_words();
        let Some(client) = self.imp().client.borrow().clone() else {
            return;
        };
        let weak = self.downgrade();
        glib::spawn_future_local(async move {
            let Some(window) = weak.upgrade() else {
                return;
            };
            // POSTIO-GLIB-SAFE: one client call, a oneshot receive.
            let (text, count) = match client.export_contacts().await {
                Ok(done) => done,
                Err(error) => {
                    window.show_toast(&error.to_string(), &postio_focus::ToastKind::Notice);
                    return;
                }
            };
            let keymap = window.keymap();
            let again = weak.clone();
            // POSTIO-CONSENT: a file is written only to the name and place
            // somebody chose in the file chooser.
            window.pick_place(
                crate::chooser::SavePick::CardsFile {
                    suggested: words.export_name.clone(),
                },
                move |path| {
                    let Some(window) = again.upgrade() else {
                        return;
                    };
                    match std::fs::write(&path, text.as_bytes()) {
                        Ok(()) => window
                            .show_contacts_io(postio_ui::contacts_io::export_sheet(count, &keymap)),
                        Err(_) => window.show_toast(
                            "Postio could not write that file.",
                            &postio_focus::ToastKind::Notice,
                        ),
                    }
                },
            );
        });
    }

    pub(super) fn show_contacts_io(&self, sheet: postio_ui::contacts_io::IoSheetView) {
        let dialog = adw::AlertDialog::new(Some(&sheet.title), Some(&sheet.lines.join("\n\n")));
        dialog.set_widget_name(CONTACTS_IO_DIALOG);
        dialog.add_response("done", &sheet.done.label);
        dialog.set_close_response("done");
        dialog.set_default_response(Some("done"));
        if let Some(review) = &sheet.review {
            dialog.add_response("review", &review.label);
            dialog.set_response_appearance("review", adw::ResponseAppearance::Suggested);
            dialog.set_default_response(Some("review"));
        }
        self.imp().contacts_io.replace(Some(sheet));
        dialog.connect_response(
            None,
            glib::clone!(
                #[weak(rename_to = window)]
                self,
                move |_, response| {
                    window.imp().contacts_io.take();
                    if response == "review" {
                        window.press_command(CommandId::ContactsSuggestions);
                    }
                }
            ),
        );
        dialog.present(Some(self));
    }

    pub fn close_dialogs_for_test(&self) {
        if let Some(dialog) = self.visible_dialog() {
            dialog.close();
        }
        self.imp().contacts_io.take();
    }

    pub fn contacts_io_sheet(&self) -> Option<postio_ui::contacts_io::IoSheetView> {
        self.imp().contacts_io.borrow().clone()
    }

    pub fn contact_popover(&self) -> Option<postio_ui::contact_popover::PopoverView> {
        self.imp()
            .contact_popover
            .borrow()
            .as_ref()
            .map(|(_, view)| view.clone())
    }

    pub fn contact_popover_texts(&self) -> Vec<String> {
        self.imp()
            .contact_popover
            .borrow()
            .as_ref()
            .map(|(widget, _)| crate::contacts::texts_of(widget))
            .unwrap_or_default()
    }

    pub(super) fn show_contact_popover(&self, view: &postio_ui::contact_popover::PopoverView) {
        use crate::contacts::popover;
        let imp = self.imp();
        let Some(pane) = self.pane() else {
            return;
        };
        let (start, top) = match imp.contact_popover.take() {
            Some((old, _)) => {
                let at = (old.margin_start(), old.margin_top());
                imp.stage.remove_overlay(&old);
                at
            }
            None => self.popover_anchor(&pane),
        };
        let weak = self.downgrade();
        let hooks = popover::PopoverHooks {
            command: Rc::new({
                let weak = weak.clone();
                move |command| {
                    if let Some(window) = weak.upgrade() {
                        window.press_command(command);
                    }
                }
            }),
            arrival: Rc::new(move |arrival| {
                if let Some(window) = weak.upgrade()
                    && let Some(pane) = window.pane()
                {
                    pane.feed()
                        .input(postio_focus::Input::ContactArrival(arrival));
                }
            }),
        };
        let card = popover::build(view, &hooks);
        card.set_margin_start(start);
        card.set_margin_top(top);
        imp.stage.add_overlay(&card);
        imp.contact_popover
            .replace(Some((card.upcast(), view.clone())));
    }

    pub(super) fn popover_anchor(&self, pane: &ListPane) -> (i32, i32) {
        let stage = &self.imp().stage;
        let (width, height) = (stage.width(), stage.height());
        let centre = ((width - 400) / 2, 90);
        let Some(cursor) = self.cursor_row() else {
            return centre;
        };
        let Some(row) = pane
            .rows_on_screen()
            .into_iter()
            .find(|row| row.item().is_some_and(|item| item.id() == cursor.id()))
        else {
            return centre;
        };
        let Some(at) = row.compute_point(stage, &gtk::graphene::Point::new(0.0, 0.0)) else {
            return centre;
        };
        let below = at.y() as i32 + row.height();
        let tall = 300;
        let top = if below + tall > height {
            (at.y() as i32 - tall).max(8)
        } else {
            below
        };
        (((at.x() as i32) + 56).clamp(8, (width - 408).max(8)), top)
    }

    pub(super) fn close_contact_popover(&self) {
        let imp = self.imp();
        if let Some((card, _)) = imp.contact_popover.take() {
            imp.stage.remove_overlay(&card);
        }
    }

    pub fn press_command(&self, command: CommandId) {
        match self.route(command) {
            Route::Controller => self.run_in_controller(command),
            _ => self.act(command),
        }
    }

    pub(super) fn show_mail(&self) {
        let imp = self.imp();
        let results = imp.results.borrow().clone();
        if let Some(results) =
            results.filter(|_| self.pane().is_some_and(|pane| pane.feed().in_results()))
        {
            imp.body.set_visible_child_name(RESULTS);
            results.focus();
            return;
        }
        imp.body.set_visible_child_name(MAIL);
        self.focus_list();
    }

    pub(super) fn leave_filtered(&self) {
        self.imp().pages.set_visible_child_name(INBOX);
        self.placing(|| self.cursor_command(CommandId::FirstMessage));
        self.focus_list();
    }

    pub(super) fn hide_filtered(&self) {
        self.imp().pages.set_visible_child_name(INBOX);
        self.focus_list();
    }

    pub(super) fn filtered_action(&self, action: crate::filtered::FilteredAction) {
        match action {
            crate::filtered::FilteredAction::Sweep => self.ask_sweep(),
        }
    }
}
