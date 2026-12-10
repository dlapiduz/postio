//! Inbox mounting, counts, event listening, sync state, and banners on [`FocusWindow`].

use super::*;

impl FocusWindow {
    pub fn show_inbox(&self, client: Client, state: SharedState, keymap: Keymap) {
        self.imp().state.replace(Some(state));
        let imp = self.imp();
        // Out of the tree, not hidden, so the window has one close button.
        if let Some(holder) = imp.bar_before_mail.parent().and_downcast::<gtk::Box>() {
            holder.remove(&imp.bar_before_mail);
        }
        imp.waiting.set(None);
        imp.waiting_since.set(None);
        let chrome = Chrome::new(&keymap);
        chrome.connect_command(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |id| window.act(id)
        ));
        chrome.connect_calendar_trouble(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move || window.open_settings_at(postio_ui::settings::Section::Calendars)
        ));
        let titlebar = gtk::WindowHandle::new();
        titlebar.set_child(Some(chrome.top_bar()));
        self.follow_maximized(chrome.maximize());
        imp.inbox.append(&titlebar);
        imp.mail.set_vexpand(true);
        imp.body.set_vexpand(true);
        imp.body.set_transition_type(gtk::StackTransitionType::None);
        imp.body.add_named(&imp.mail, Some(MAIL));
        imp.inbox.append(&imp.body);
        imp.mail.append(chrome.strip());
        imp.chrome.replace(Some(Rc::clone(&chrome)));
        let state_banner = crate::banner::StateBanner::new();
        state_banner.connect_action(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |action| window.act(banner_command(action))
        ));
        imp.mail.append(state_banner.widget());
        imp.mail.append(imp.brief.widget());
        imp.state_banner.replace(Some(state_banner));
        self.show_state();
        self.set_keymap(keymap);
        let feed = Feed::new(client.clone());
        feed.connect_filled(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move || window.list_landed()
        ));
        feed.connect_intent(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |intent| window.show_intent(intent)
        ));
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = window)]
            self,
            #[strong]
            feed,
            #[strong]
            client,
            async move {
                // POSTIO-GLIB-SAFE: a client call is a oneshot receive (ADR 0041).
                if client.can_translate().await == Ok(true) {
                    feed.offer_translation();
                    window.imp().can_translate.set(true);
                    if let Some(reading) = window.reading() {
                        reading.set_can_translate(true);
                    }
                }
            }
        ));
        feed.input(postio_focus::Input::Keymap(self.keymap()));
        feed.input(postio_focus::Input::Config(
            imp.focus_config.borrow().clone(),
        ));
        feed.input(postio_focus::Input::SavedSearches(
            imp.saved.borrow().clone(),
        ));
        let pane = ListPane::new(feed.clone(), self.keymap(), imp.picked.clone());
        pane.connect_row_action(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |row, command| match command {
                CommandId::AcceptInvite | CommandId::DeclineInvite => {
                    window.answer(row.id(), command)
                }
                _ => {
                    if let Some(position) = window
                        .pane()
                        .and_then(|pane| pane.feed().shown().position_of(row.id()))
                    {
                        window.point_cursor(position);
                    }
                    window.act(command);
                }
            }
        ));
        pane.connect_row_pick(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |row, pick| window.pick(row, pick)
        ));
        pane.connect_row_chevron(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |row, expanded| {
                let Some(position) = window
                    .pane()
                    .and_then(|pane| pane.feed().shown().position_of(row.id()))
                else {
                    return;
                };
                window.point_cursor(position);
                window.cursor_command(if expanded {
                    CommandId::CollapseThread
                } else {
                    CommandId::ExpandThread
                });
            }
        ));
        pane.view().connect_activate(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |_, position| {
                window.point_cursor(position);
                window.act(CommandId::OpenMessage);
            }
        ));
        // While a message is open beside the list, the pane shows the cursor's row wherever the
        // cursor goes: a click is the pointer's `j`/`k`.
        pane.cursor().connect_selected_notify(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |cursor| {
                // The list view moves the cursor on its own (a click, a row archived from under it)
                // and the controller walks on from wherever it is.
                if let Some(pane) = window.pane() {
                    let at = cursor.selected();
                    pane.feed()
                        .cursor_is((at != gtk::INVALID_LIST_POSITION).then_some(at));
                }
                window.follow_cursor();
            }
        ));
        self.connect_drag_out(&pane);
        pane.connect_row_menu(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |position, at| window.open_row_menu(position, at)
        ));
        let empty = crate::empty::EmptyInbox::new();
        empty.hold_the_keyboard();
        empty.connect_command(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |id| window.act(id)
        ));
        let list_or_empty = gtk::Stack::new();
        list_or_empty.set_vexpand(true);
        list_or_empty.add_named(pane.widget(), Some(LIST));
        list_or_empty.add_named(empty.widget(), Some(EMPTY));
        list_or_empty.add_named(&crate::list::skeleton::skeleton(), Some(SKELETON));
        list_or_empty.set_visible_child_name(LIST);
        let bar = crate::bar::Bar::new(&self.keymap());
        bar.connect_input({
            let feed = feed.clone();
            let window = self.downgrade();
            move |input| match input {
                crate::bar::BarInput::Typed(text) => {
                    feed.input(postio_focus::Input::Typed { text })
                }
                crate::bar::BarInput::Run(token) => feed.input(postio_focus::Input::BarRun(token)),
                crate::bar::BarInput::Highlighted(token) => {
                    feed.input(postio_focus::Input::SearchHighlighted(token))
                }
                crate::bar::BarInput::Command(id) => {
                    if let Some(window) = window.upgrade() {
                        window.run_in_controller(id);
                    }
                }
            }
        });
        bar.connect_tab({
            let feed = feed.clone();
            move || feed.bar_tab()
        });
        bar.set_home(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move || window.focus_list()
        ));
        if let Some(chrome) = imp.chrome.borrow().as_ref() {
            bar.set_field(chrome.center().clone().upcast());
        }
        imp.stage.add_overlay(bar.widget());
        list_or_empty.set_vexpand(true);
        let list_column = gtk::Box::new(gtk::Orientation::Vertical, 0);
        list_column.set_hexpand(true);
        list_column.append(&list_or_empty);
        let reading_pane = crate::reading_pane::ReadingPane::new(&self.keymap());
        reading_pane.connect_command(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |id| window.act(id)
        ));
        reading_pane.widget().set_visible(false);
        let split = self.split(&list_column, &reading_pane.widget());
        split.set_vexpand(true);
        imp.mail.append(&split);
        imp.split.replace(Some(split));
        imp.reading_pane.replace(Some(reading_pane));
        imp.bar.replace(Some(bar));
        imp.list_or_empty.replace(Some(list_or_empty));
        imp.empty.replace(Some(empty));
        let bulk = Rc::new(Bulk::new(&self.keymap()));
        bulk.connect_command(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |id| window.act(id)
        ));
        // At the window's foot, under the list and the pane alike: its verbs want the window's
        // width, not the list's.
        imp.mail.append(bulk.widget());
        imp.bulk.replace(Some(Rc::clone(&bulk)));
        let scope_footer = Rc::new(crate::scope_footer::ScopeFooter::new());
        imp.mail.append(scope_footer.widget());
        imp.scope_footer.replace(Some(scope_footer));
        glib::timeout_add_seconds_local(
            60,
            glib::clone!(
                #[weak(rename_to = window)]
                self,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move || {
                    window.tick_clock();
                    glib::ControlFlow::Continue
                }
            ),
        );
        self.refresh_accounts(client.clone());
        pane.set_capture(imp.focus_config.borrow().vault.is_some());
        imp.pane.replace(Some(pane));
        imp.client.replace(Some(client.clone()));
        if let Some(uri) = imp.pending_link.take() {
            self.open_link(&uri);
        }
        imp.pages.set_visible_child_name(INBOX);
        crate::a11y::teach_shortcuts(self);
        crate::motion::keep_to_budget(self);
        self.place_reading();
        feed.resume();
        self.focus_list();
        let window = self.downgrade();
        let reopen = client.clone();
        let (sender, receiver) = async_channel::bounded(1);
        if let Some(runtime) = imp.runtime.borrow().clone() {
            runtime.spawn(async move {
                let _ = sender.send(reopen.calendar_window().await).await;
            });
        }
        glib::spawn_future_local(async move {
            let Ok(Ok(state)) = receiver.recv().await else {
                return;
            };
            let Some(window) = window.upgrade() else {
                return;
            };
            if state.width > 0 && state.height > 0 {
                let size = (
                    i32::try_from(state.width).unwrap_or(900),
                    i32::try_from(state.height).unwrap_or(700),
                );
                window.imp().calendar_size.set(size);
            }
            if state.popped {
                window.press_command(CommandId::GoToCalendar);
                window.press_command(CommandId::PopOut);
            }
        });

        // Exactly one reader of the client's events, on the main loop: clones of the receiver would
        // compete for them.
        let events = client.events();
        let window = self.downgrade();
        glib::spawn_future_local(async move {
            while let Ok(envelope) = events.recv().await {
                let Some(window) = window.upgrade() else {
                    return;
                };
                window.hear(&envelope.event);
            }
        });
    }

    pub(super) fn show_selection(&self, selection: &Selection, summary: Option<&str>) {
        let imp = self.imp();
        imp.picked.set(selection.clone());
        if let Some(bulk) = imp.bulk.borrow().as_ref() {
            bulk.set_summary(summary);
        }
        if let Some(pane) = imp.pane.borrow().as_ref() {
            pane.redraw_rows();
        }
    }

    pub(super) fn list_landed(&self) {
        let Some(pane) = self.pane() else {
            return;
        };
        // Placing the cursor is not reading: it opens nothing, even with the reading pane beside,
        // unless an undo puts it on the row it brought back.
        if pane.feed().restoring() {
            pane.feed().landed();
        } else {
            self.placing(|| pane.feed().landed());
        }
        if pane.feed().take_restored() {
            self.reopen_restored();
        }
        self.show_counts();
    }

    pub(super) fn placing(&self, place: impl FnOnce()) {
        let imp = self.imp();
        let before = imp.placing_cursor.replace(true);
        place();
        imp.placing_cursor.set(before);
    }

    pub(super) fn answer(&self, message: MessageId, id: CommandId) {
        let message = Some(message);
        if let Some(answer) = postio_core::command::answer_invite(id, message) {
            self.post(answer);
        }
    }

    /// With a message open over the list, an undo takes it back to the conversation it brought
    /// back, so the dialog and the list never point at two.
    pub(super) fn reopen_restored(&self) {
        if self.reading().is_some_and(|reading| reading.is_open()) {
            self.open_message();
        }
    }

    pub(super) fn aimed_message(&self) -> Option<MessageId> {
        let open = self
            .reading()
            .filter(|reading| reading.is_open())
            .map(|reading| reading.shown());
        if open.is_none()
            && self.cursor_row().is_none()
            && self.cursor_child().is_some()
            && let Some(pane) = self.pane()
            && let Some(MessageTarget::Messages(messages)) = pane
                .feed()
                .aim_for(CommandId::Reply)
                .aims
                .into_iter()
                .next()
            && let [message] = messages.as_slice()
        {
            return Some(*message);
        }
        postio_ui::focus_target::aimed_message(open, self.cursor_row().as_ref())
    }

    pub(super) fn aimed_send_state(&self) -> Option<postio_model::DraftState> {
        if let Some(reading) = self.reading().filter(|reading| reading.is_open()) {
            return reading.send_state();
        }
        self.cursor_row()?
            .as_conversation()
            .and_then(|row| row.summary.representative.send_state)
    }

    pub(super) fn offered_on_open_draft(&self, id: CommandId) -> bool {
        self.reading()
            .filter(|reading| reading.is_open())
            .and_then(|reading| postio_ui::focus_dialog::send_verbs(reading.send_state()))
            .is_some_and(|verbs| verbs.contains(&id))
    }

    pub(super) fn settle_send(&self, id: CommandId) {
        let (Some(message), Some(client)) =
            (self.aimed_message(), self.imp().client.borrow().clone())
        else {
            return;
        };
        let window = self.downgrade();
        glib::spawn_future_local(async move {
            // POSTIO-GLIB-SAFE: a client call is a oneshot receive.
            let behind = client.draft_behind(message).await.ok().flatten();
            let Some(draft) = behind.map(|draft| Some(draft.id)) else {
                if let Some(window) = window.upgrade() {
                    window
                        .imp()
                        .toast
                        .show_notice(postio_ui::focus_target::NOT_BEING_SENT);
                    window.follow_toast();
                }
                return;
            };
            let command = postio_ui::focus_target::settle_command(id, draft);
            // POSTIO-GLIB-SAFE: as above.
            if let Err(error) = client.send(command).await {
                tracing::warn!(%error, "Focus could not send a command: {error}");
            }
        });
    }

    pub(super) fn show_counts(&self) {
        let imp = self.imp();
        let Some(chrome) = imp.chrome.borrow().clone() else {
            return;
        };
        let feed = self.pane().map(|pane| pane.feed().clone());
        chrome.set_digest_rules(imp.focus_config.borrow().digests.len());
        // The host's counts are the inbox's: beside "Flagged" they described a place the person had
        // left.
        if !self.at_inbox() {
            let listed = feed
                .as_ref()
                .filter(|feed| feed.has_landed())
                .map(|feed| feed.total());
            chrome.set_place_counts(listed);
            chrome.set_filtered_today(None);
            return;
        }
        let counts = feed.as_ref().and_then(Feed::counts);
        if let Some(counts) = counts {
            chrome.set_counts(counts.conversations, counts.unread);
            let filtered = imp
                .focus_config
                .borrow()
                .filtering
                .then_some(counts.filtered_today);
            chrome.set_filtered_today(filtered.filter(|count| *count > 0));
            if let Some(places) = imp.places.borrow().as_ref() {
                places.redraw();
            }
            if let Some(settings) = imp.settings.borrow().as_ref() {
                settings.panel().set_filtered_today(filtered);
                settings
                    .panel()
                    .set_model_filing_stopped(counts.model_filing_stopped);
            }
        }
        let has_action = counts.map(|counts| counts.has_action);
        let label = postio_ui::focus_row::has_action_label(has_action);
        let on = feed.as_ref().is_some_and(Feed::has_action);
        let showing = match (on, counts) {
            (true, Some(counts)) => Some(postio_ui::focus_row::showing(
                counts.has_action,
                counts.conversations,
                postio_ui::hints::key(&self.keymap(), CommandId::ToggleHasAction).as_deref(),
            )),
            _ => None,
        };
        chrome.set_has_action(on, &label, showing.as_deref());
        if on
            && let Some(feed) = feed
            && feed.list().single_heading().as_deref() != Some(label.as_str())
        {
            feed.list().set_single_heading(Some(label));
        }
    }

    pub(super) fn show_empty(&self, page: Option<&postio_ui::focus_state::EmptyInbox>) {
        let imp = self.imp();
        let name = match (page, imp.empty.borrow().as_ref()) {
            (Some(page), Some(widget)) => {
                widget.show(page);
                EMPTY
            }
            _ => LIST,
        };
        self.show_list_page(name);
    }

    pub(super) fn show_skeleton(&self, shown: bool) {
        let showing = self
            .imp()
            .list_or_empty
            .borrow()
            .as_ref()
            .and_then(gtk::Stack::visible_child_name);
        match (shown, showing.as_deref()) {
            (true, _) => self.show_list_page(SKELETON),
            (false, Some(SKELETON)) => self.show_list_page(LIST),
            (false, _) => {}
        }
    }

    pub fn skeleton_showing(&self) -> bool {
        self.imp()
            .list_or_empty
            .borrow()
            .as_ref()
            .is_some_and(|stack| stack.visible_child_name().as_deref() == Some(SKELETON))
    }

    pub(super) fn show_list_page(&self, name: &str) {
        let imp = self.imp();
        let Some(stack) = imp.list_or_empty.borrow().clone() else {
            return;
        };
        // Whether the keyboard was at home: then it goes with the switch to the page that comes in,
        // never where GTK's own hand-over would put it (#2195).
        let was_home =
            gtk::prelude::GtkWindowExt::focus(self).is_none_or(|focus| focus.is_ancestor(&stack));
        let before = stack.visible_child_name();
        stack.set_visible_child_name(name);
        if was_home && before != stack.visible_child_name() && self.keyboard_is_free() {
            self.focus_list();
        }
        let beside = self.imp().placement.get() == postio_ui::focus_dialog::Placement::Pane;
        if beside != (stack.visible_child_name().as_deref() == Some(LIST)) {
            self.place_reading();
        }
    }

    pub(crate) fn filtered_today(&self) -> Option<u32> {
        let imp = self.imp();
        let filtering = imp.focus_config.borrow().filtering;
        self.pane()
            .and_then(|pane| pane.feed().counts())
            .filter(|_| filtering)
            .map(|counts| counts.filtered_today)
    }

    pub fn set_focus_config(&self, focus: postio_config::FocusConfig) {
        let capture = focus.vault.is_some();
        let beside = focus.reading == postio_config::Reading::Pane;
        let for_controller = focus.clone();
        if let Some(settings) = self.imp().settings.borrow().as_ref() {
            settings
                .panel()
                .set_contact_rules(focus.contacts().to_vec());
        }
        self.imp().focus_config.replace(focus);
        if let Some(menu) =
            self.lookup_action(crate::chrome::READING_PANE_ACTION.trim_start_matches("win."))
        {
            menu.change_state(&beside.to_variant());
        }
        self.show_capture(capture);
        if let Some(pane) = self.pane() {
            pane.feed()
                .input(postio_focus::Input::Config(for_controller));
        }
        self.show_counts();
        self.place_reading();
    }

    pub(super) fn show_capture(&self, capture: bool) {
        if let Some(pane) = self.pane() {
            pane.set_capture(capture);
        }
        if let Some(reading) = self.reading() {
            reading.set_capture(capture);
            reading.set_model_verbs(&self.imp().focus_config.borrow());
        }
    }

    pub fn chrome(&self) -> Option<Rc<Chrome>> {
        self.imp().chrome.borrow().clone()
    }

    pub(super) fn hear(&self, event: &postio_core::Event) {
        use postio_core::Event;
        match event {
            Event::NewMail {
                mailbox, messages, ..
            } => self.announce(*mailbox, messages.clone()),
            Event::BodyLoaded {
                message, sections, ..
            }
            | Event::BodyFailed {
                message, sections, ..
            } => {
                if let Some(reading) = self.reading() {
                    reading.body_landed(*message);
                }
                if let Some(compose) = self.compose() {
                    compose.composer().fetch_settled(*message, sections);
                }
                if *sections == postio_model::fetch::Sections::Whole
                    && self.source_of() == Some(*message)
                {
                    self.refresh_source(*message);
                }
            }
            Event::BodyReachable { message, .. } => {
                if let Some(reading) = self.reading() {
                    reading.body_landed(*message);
                }
            }
            Event::MessagesChanged { messages, .. } => {
                if let Some(shown) = self.source_of().filter(|shown| messages.contains(shown)) {
                    self.refresh_source(shown);
                }
            }
            Event::AuthenticityChanged { messages, .. } => {
                if let Some(reading) = self.reading() {
                    for message in messages {
                        reading.header_changed(*message);
                    }
                }
            }

            Event::ReminderDue {
                event,
                title,
                starts,
                due,
                missed,
            } => self.remind(
                &postio_ui::notify::reminder(
                    event.get(),
                    title,
                    *starts,
                    (postio_ui::clock::now()).clone().timestamp(),
                    *missed,
                    &jiff::tz::TimeZone::system(),
                ),
                (event.get(), starts.as_millisecond(), due.as_millisecond()),
            ),
            _ => {}
        }
        self.hear_sync(event);
        if let Some(settings) = self.imp().settings.borrow().as_ref() {
            settings.hear(event);
        }
        if let Some(pane) = self.imp().pane.borrow().as_ref() {
            if matches!(event, Event::UndoPerformed { .. }) {
                pane.feed().input(postio_focus::Input::AtTop(
                    pane.widget().vadjustment().value() <= 0.0,
                ));
            }
            pane.feed().handle(event);
        }
    }

    pub(super) fn hear_sync(&self, event: &postio_core::Event) {
        use postio_core::Event;
        let imp = self.imp();
        // The first word about an account is news even when it changes nothing in its tracker: a
        // tracker starts at `Offline`, so a first report of `Offline` would never be drawn.
        let first = match event {
            Event::ConnectionChanged { account, .. }
            | Event::SyncProgress { account, .. }
            | Event::BackfillProgress { account, .. } => self.note_account(*account),
            _ => false,
        };
        let changed = imp.trackers.borrow_mut().apply(event, None);
        if !(first || changed) {
            return;
        }
        if let Event::SyncProgress { done, total, .. } = event
            && done >= total
        {
            imp.last_synced
                .set(Some((postio_ui::clock::now()).clone().timestamp()));
        }
        self.show_state();
    }

    pub(super) fn note_account(&self, account: AccountId) -> bool {
        let mut tracked = self.imp().tracked.borrow_mut();
        let new = !tracked.contains(&account);
        if new {
            tracked.push(account);
        }
        new
    }

    pub(super) fn show_state(&self) {
        let imp = self.imp();
        let statuses = imp.trackers.borrow().statuses(&imp.tracked.borrow());
        let banner = postio_ui::focus_state::banner(
            &statuses,
            &imp.facts.borrow(),
            postio_ui::clock::now().timestamp(),
        );
        if let Some(slot) = imp.state_banner.borrow().as_ref() {
            let key = banner
                .as_ref()
                .and_then(postio_ui::focus_state::Banner::action)
                .and_then(|(_, action)| {
                    postio_ui::hints::key(&self.keymap(), banner_command(action))
                });
            slot.show(banner.as_ref(), key);
        }
        let folders = self
            .pane()
            .map(|pane| pane.feed().folder_names())
            .unwrap_or_default();
        let label =
            postio_ui::focus_state::sync_label_here(&statuses, imp.last_synced.get(), &folders);
        if let Some(chrome) = imp.chrome.borrow().as_ref() {
            chrome.set_sync(&label.text, label.icon, label.detail.as_deref());
        }
    }

    pub fn banner_showing(&self) -> Option<(String, Option<String>, Option<f64>)> {
        self.imp()
            .state_banner
            .borrow()
            .as_ref()
            .and_then(|slot| slot.showing())
    }

    pub fn sync_said(&self) -> String {
        self.chrome()
            .map(|chrome| chrome.sync_said())
            .unwrap_or_default()
    }

    pub fn sync_detail(&self) -> Option<String> {
        self.chrome().and_then(|chrome| chrome.sync_detail())
    }

    pub(super) fn update_credential(&self) {
        let imp = self.imp();
        let Some(client) = imp.client.borrow().clone() else {
            return;
        };
        let statuses = imp.trackers.borrow().statuses(&imp.tracked.borrow());
        let Some(postio_ui::focus_state::Banner::SignIn { address, .. }) =
            postio_ui::focus_state::banner(
                &statuses,
                &imp.facts.borrow(),
                postio_ui::clock::now().timestamp(),
            )
        else {
            return;
        };
        let window = self.clone();
        glib::spawn_future_local(async move {
            let open_link = postio_widgets::present::onboarding::open_in_browser(&window);
            let retry = {
                let window = window.downgrade();
                move || {
                    if let Some(window) = window.upgrade() {
                        window.post(Command::Refresh);
                    }
                }
            };
            let opening = postio_widgets::present::onboarding::update_credential(
                &window,
                &client,
                move |account| account.address.address.eq_ignore_ascii_case(&address),
                open_link,
                retry,
            );
            // POSTIO-GLIB-SAFE: reading the account is a client call, a
            // oneshot receive; the host answers on its own runtime.
            opening.await;
        });
    }
}

pub(super) fn banner_command(action: postio_ui::focus_state::BannerAction) -> CommandId {
    match action {
        postio_ui::focus_state::BannerAction::Retry => CommandId::Refresh,
        postio_ui::focus_state::BannerAction::UpdatePassword => CommandId::UpdateCredential,
    }
}
