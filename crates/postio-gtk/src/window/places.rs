//! Places, popped windows, row menu, pickers, clock, and toast helpers on [`FocusWindow`].

use super::*;

impl FocusWindow {
    pub fn set_remote_runtime(&self, runtime: tokio::runtime::Handle) {
        self.imp().runtime.replace(Some(runtime));
    }

    pub fn set_saved_searches(&self, saved: Vec<postio_ui::saved_search::SavedSearch>) {
        if let Some(pane) = self.pane() {
            pane.feed()
                .input(postio_focus::Input::SavedSearches(saved.clone()));
        }
        self.imp().saved.replace(saved);
    }

    pub fn places(&self) -> Option<Rc<crate::places::Places>> {
        self.imp().places.borrow().clone()
    }

    pub fn place_name(&self) -> String {
        self.chrome()
            .map(|chrome| chrome.place())
            .unwrap_or_default()
    }

    pub(super) fn open_places(&self) {
        let (Some(chrome), Some(pane)) = (self.chrome(), self.pane()) else {
            return;
        };
        let places = self
            .imp()
            .places
            .borrow_mut()
            .get_or_insert_with(|| {
                let places = crate::places::Places::new(&self.keymap(), chrome.place_button());
                places.connect_source({
                    let feed = pane.feed().clone();
                    move |filter| feed.places(filter)
                });
                places.connect_go({
                    let feed = pane.feed().clone();
                    move |token| feed.input(postio_focus::Input::OpenPlace(token))
                });
                places.connect_verb({
                    let feed = pane.feed().clone();
                    move |token, verb| feed.input(postio_focus::Input::PlaceVerb { token, verb })
                });
                places.connect_renamed({
                    let feed = pane.feed().clone();
                    move |token, name| {
                        feed.input(postio_focus::Input::RenameFolderTo { token, name });
                    }
                });
                // Chosen from or dismissed, the keyboard goes back to the list, not to the button
                // the popover hangs from.
                places.connect_closed(glib::clone!(
                    #[weak(rename_to = window)]
                    self,
                    #[strong(rename_to = feed)]
                    pane.feed(),
                    move || {
                        feed.input(postio_focus::Input::PlacesShown(false));
                        window.focus_list_soon();
                    }
                ));
                places
            })
            .clone();
        places.open();
        pane.feed().input(postio_focus::Input::PlacesShown(true));
        crate::motion::keep_to_budget(self);
    }

    pub(super) fn open_mailbox(&self, mailbox: postio_model::MailboxId, name: &str) {
        let (Some(pane), Some(chrome)) = (self.pane(), self.chrome()) else {
            return;
        };
        pane.feed().leave_list();
        pane.feed().note_place(name);
        pane.feed().open(ListScope::Mailbox(mailbox));
        chrome.set_place(name);
        self.show_counts();
        self.focus_list_soon();
    }

    pub(super) fn next_scope(&self) {
        use postio_model::listing::MailStore as _;
        use postio_ui::places::{Scope, next_scope};
        let Some(client) = self.imp().client.borrow().clone() else {
            return;
        };
        let window = self.downgrade();
        glib::spawn_future_local(async move {
            let mut inboxes = Vec::new();
            // POSTIO-GLIB-SAFE: client calls are oneshot receives.
            for account in client.accounts().await.unwrap_or_default() {
                if !account.enabled {
                    continue;
                }
                // POSTIO-GLIB-SAFE: as above.
                let mailboxes = client.mailboxes(account.id).await.unwrap_or_default();
                if let Some(inbox) = mailboxes
                    .into_iter()
                    .find(|mailbox| mailbox.role == postio_model::MailboxRole::Inbox)
                {
                    let name = format!("Inbox \u{b7} {}", account.address.address);
                    inboxes.push((inbox.id, name));
                }
            }
            let Some(window) = window.upgrade() else {
                return;
            };
            let Some(pane) = window.pane() else {
                return;
            };
            let ids: Vec<_> = inboxes.iter().map(|(id, _)| *id).collect();
            let here = match pane.feed().scope() {
                _ if window.at_inbox() => Some(Scope::Focus),
                Some(ListScope::Mailbox(mailbox)) => Some(Scope::Inbox(mailbox)),
                _ => None,
            };
            match next_scope(&ids, here) {
                Scope::Focus if here == Some(Scope::Focus) => {}
                Scope::Focus => window.go_to_inbox(),
                Scope::Inbox(mailbox) => {
                    let name = inboxes
                        .iter()
                        .find(|(id, _)| *id == mailbox)
                        .map_or("Inbox", |(_, name)| name.as_str());
                    window.open_mailbox(mailbox, name);
                }
            }
        });
    }

    pub(super) fn go_to_inbox(&self) {
        let (Some(pane), Some(chrome)) = (self.pane(), self.chrome()) else {
            return;
        };
        pane.feed().leave_list();
        pane.feed().open(ListScope::Focus(FocusScope::Inbox));
        chrome.set_place("Inbox");
        self.show_counts();
        self.focus_list_soon();
    }

    pub(super) fn at_inbox(&self) -> bool {
        self.pane().is_none_or(|pane| {
            matches!(
                pane.feed().scope(),
                None | Some(ListScope::Focus(FocusScope::Inbox | FocusScope::HasAction))
            )
        })
    }

    pub(super) fn show_place(&self, name: &str) {
        if let Some(chrome) = self.chrome() {
            chrome.set_place(name);
        }
        self.show_counts();
        self.focus_list_soon();
    }

    pub fn bar(&self) -> Option<Rc<crate::bar::Bar>> {
        self.imp().bar.borrow().clone()
    }

    /// Public because a headless compositor grants no focus, so a test says what the notification
    /// would.
    pub(super) fn calendar_window(&self, open: bool) {
        let imp = self.imp();
        if !open {
            if let Some((host, _)) = imp.calendar_window.take() {
                self.remember_calendar_window(false, host.default_width(), host.default_height());
                host.destroy();
            }
            return;
        }
        if imp.calendar_window.borrow().is_some() {
            return;
        }
        let Some(pane) = self.pane() else {
            return;
        };
        let agenda = crate::calendar::AgendaView::new(
            pane.feed().clone(),
            glib::clone!(
                #[weak(rename_to = window)]
                self,
                move |command| window.press_command(command)
            ),
        );
        let (width, height) = imp.calendar_size.get();
        let host = adw::Window::builder()
            .title("Calendar")
            .default_width(width)
            .default_height(height)
            .build();
        host.set_application(self.application().as_ref());
        let layout = adw::ToolbarView::new();
        layout.add_top_bar(&adw::HeaderBar::new());
        layout.set_content(Some(agenda.widget()));
        host.set_content(Some(&layout));
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(glib::clone!(
            #[weak(rename_to = window)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, state| window.handle_key(key, state)
        ));
        host.add_controller(keys);
        host.connect_is_active_notify(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |host| {
                if host.is_active()
                    && let Some(pane) = window.pane()
                {
                    pane.feed().input(postio_focus::Input::WindowFocused(
                        postio_focus::Window::Calendar,
                    ));
                }
            }
        ));
        host.connect_close_request(glib::clone!(
            #[weak(rename_to = window)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_| {
                window.run_in_controller(CommandId::PopIn);
                glib::Propagation::Stop
            }
        ));
        imp.calendar_window
            .replace(Some((host.clone(), Rc::clone(&agenda))));
        self.remember_calendar_window(true, width, height);
        host.present();
        agenda.focus_list();
    }

    pub(super) fn remember_calendar_window(&self, popped: bool, width: i32, height: i32) {
        self.imp().calendar_size.set((width, height));
        let Some(client) = self.imp().client.borrow().clone() else {
            return;
        };
        let state = postio_model::calendar::CalendarWindowState {
            popped,
            width: u32::try_from(width).unwrap_or(900),
            height: u32::try_from(height).unwrap_or(700),
        };
        let Some(runtime) = self.imp().runtime.borrow().clone() else {
            return;
        };
        runtime.spawn(async move {
            if client.set_calendar_window(state).await.is_err() {
                tracing::warn!("the calendar window's state was not saved");
            }
        });
    }

    pub(super) fn composer_window(&self, open: bool) {
        let Some(compose) = self.compose() else {
            return;
        };
        let imp = self.imp();
        imp.composer_popped.set(open);
        {
            let mut surfaces = imp.surfaces.borrow_mut();
            surfaces.retain(|kind| *kind != SurfaceKind::Composer);
            if !open {
                surfaces.push(SurfaceKind::Composer);
            }
        }
        if !open {
            compose.composer().attach();
            return;
        }
        compose.composer().detach();
        if let Some(host) = compose.composer().detached_window() {
            host.add_css_class("focus-window");
            host.add_css_class(crate::compose::NAME);
            host.connect_is_active_notify(glib::clone!(
                #[weak(rename_to = window)]
                self,
                move |host| {
                    if host.is_active()
                        && let Some(pane) = window.pane()
                    {
                        pane.feed().input(postio_focus::Input::WindowFocused(
                            postio_focus::Window::Composer,
                        ));
                    }
                }
            ));
        }
    }

    pub(crate) fn toggle_composer_window(&self) {
        self.run_in_controller(if self.imp().composer_popped.get() {
            CommandId::PopIn
        } else {
            CommandId::PopOut
        });
    }

    pub(crate) fn composer_closed(&self) {
        if self.imp().composer_popped.replace(false)
            && let Some(pane) = self.pane()
        {
            pane.feed()
                .input(postio_focus::Input::SurfaceClosed(SurfaceKind::Composer));
        }
    }

    pub fn calendar_window_open(&self) -> bool {
        self.imp().calendar_window.borrow().is_some()
    }

    pub fn calendar_window_host(&self) -> Option<adw::Window> {
        self.imp()
            .calendar_window
            .borrow()
            .as_ref()
            .map(|(host, _)| host.clone())
    }

    pub fn calendar_window_agenda(&self) -> Option<Rc<crate::calendar::AgendaView>> {
        self.imp()
            .calendar_window
            .borrow()
            .as_ref()
            .map(|(_, agenda)| Rc::clone(agenda))
    }

    pub fn focus_changed(&self, active: bool) {
        self.imp().last_heard_active.set(active);
        if active && let Some(pane) = self.pane() {
            pane.feed().input(postio_focus::Input::WindowFocused(
                postio_focus::Window::Main,
            ));
        }
        if let Some(reading) = self.reading() {
            reading.set_window_active(active);
        }
    }

    pub fn reading(&self) -> Option<Rc<crate::open::OpenMessage>> {
        self.imp().reading.borrow().clone()
    }

    pub(super) fn show_key_map(&self) {
        let lead = self
            .calendar()
            .is_some()
            .then_some(postio_ui::keymap_sheet::Group::Calendar);
        let dialog = crate::keymap_dialog::build_leading(&self.keymap(), lead);
        dialog.set_widget_name(KEY_MAP);
        crate::motion::keep_to_budget(&dialog);
        dialog.present(Some(self));
    }

    pub fn command_bar_rows(&self) -> Vec<CommandId> {
        self.bar().map(|bar| bar.commands()).unwrap_or_default()
    }

    pub fn controls(&self) -> Vec<CommandId> {
        let mut commands = Chrome::commands();
        commands.extend(Bulk::commands());
        commands.extend(
            [
                postio_ui::focus_state::BannerAction::Retry,
                postio_ui::focus_state::BannerAction::UpdatePassword,
            ]
            .map(inbox::banner_command),
        );
        let everything = postio_config::FocusConfig {
            filtering: true,
            ..postio_config::FocusConfig::default()
        };
        commands.extend(
            postio_ui::focus_state::empty_inbox(
                &everything,
                0,
                &self.keymap(),
                &(postio_ui::clock::now()).clone(),
            )
            .shortcuts
            .into_iter()
            .map(|(_, _, command)| command),
        );
        commands.extend(crate::open::OpenMessage::controls());
        commands.extend(
            postio_ui::focus_state::empty_pane(&self.keymap())
                .shortcuts
                .into_iter()
                .map(|(_, _, command)| command),
        );
        commands.extend(crate::places::Places::controls());
        commands.extend(crate::controller_picker::controls());
        commands.extend(crate::row_menu::RowMenu::commands());
        commands.extend(crate::thread_popovers::ThreadMenu::controls());
        commands.extend([CommandId::ExpandThread, CommandId::CollapseThread]);
        commands.extend(crate::bar::Bar::controls());
        commands.extend(crate::filtered::FilteredView::controls());
        commands.extend(crate::contacts::ContactsView::controls());
        commands.extend(crate::digest::DigestWindow::controls());
        commands.extend([CommandId::GoToFiltered, CommandId::GoToDigestRules]);
        commands.push(CommandId::Undo);
        commands.push(CommandId::AddAccount);
        commands.push(CommandId::ClearListMail);
        commands.extend(crate::settings::Settings::controls());
        commands.extend(crate::compose::Compose::controls());
        commands.extend(crate::capture::CaptureSheet::controls());
        commands.extend([CommandId::AcceptInvite, CommandId::DeclineInvite]);
        commands.sort_by_key(|command| command.as_str());
        commands.dedup();
        commands
    }

    /// A row inside the selection gets a menu for the selection; a row outside gets one for itself,
    /// and the selection is let go only when one of its verbs runs, so dismissing loses nothing.
    pub fn open_row_menu(&self, position: u32, at: gdk::Rectangle) {
        let imp = self.imp();
        let Some(pane) = self.pane() else {
            return;
        };
        if let Some(picker) = self.open_picker() {
            picker.close();
        }
        self.point_cursor(position);
        let Some(row) = self.cursor_row() else {
            return;
        };
        let Some(conversation) = row.as_conversation() else {
            return;
        };
        let selection = self.selection();
        let inside = match &selection {
            Selection::These(picked) => picked.contains(&row.id()),
            Selection::Everything { except } => !except.contains(&row.id()),
        };
        let summary = inside
            .then(|| postio_ui::selection::summary(&selection, Some(pane.feed().total()), &[]))
            .flatten();
        imp.row_menu_alone.set(!inside);
        let menu = imp.row_menu.borrow().clone();
        let menu = menu.unwrap_or_else(|| {
            let menu = crate::row_menu::RowMenu::new(&self.keymap());
            menu.connect_command(glib::clone!(
                #[weak(rename_to = window)]
                self,
                move |id| window.row_menu_chose(id)
            ));
            imp.row_menu.replace(Some(Rc::clone(&menu)));
            menu
        });
        menu.open(
            pane.view(),
            &at,
            summary.as_deref(),
            crate::row_menu::Facts {
                unread: conversation.summary.unread_count > 0,
                flagged: conversation.summary.flagged,
                snoozed: matches!(
                    pane.feed().scope(),
                    Some(ListScope::Focus(FocusScope::Snoozed))
                ),
            },
        );
    }

    pub(super) fn row_menu_chose(&self, id: CommandId) {
        if self.imp().row_menu_alone.replace(false) {
            self.clear_selection();
        }
        self.act(id);
    }

    pub fn row_menu(&self) -> Option<Rc<crate::row_menu::RowMenu>> {
        self.imp().row_menu.borrow().clone()
    }

    pub fn open_picker(&self) -> Option<Rc<Picker>> {
        let imp = self.imp();
        [&imp.snooze, &imp.remind]
            .into_iter()
            .filter_map(|picker| {
                picker
                    .borrow()
                    .as_ref()
                    .map(|picker| Rc::clone(picker.picker()))
            })
            .chain(
                imp.labels
                    .borrow()
                    .as_ref()
                    .map(|labels| Rc::clone(labels.picker())),
            )
            .chain(
                imp.driven_picker
                    .borrow()
                    .as_ref()
                    .map(|driven| Rc::clone(driven.picker())),
            )
            .chain(self.compose().and_then(|compose| compose.open_picker()))
            .find(|picker| picker.is_open())
    }

    pub(super) fn open_driven_picker(&self, view: &postio_focus::PickerView) {
        let imp = self.imp();
        let picker = imp
            .driven_picker
            .borrow()
            .clone()
            .filter(|picker| picker.kind() == view.kind);
        let picker = picker.unwrap_or_else(|| {
            let picker = crate::controller_picker::ControllerPicker::new(&self.keymap(), view.kind);
            picker.connect_input(glib::clone!(
                #[weak(rename_to = window)]
                self,
                move |input| {
                    if let Some(pane) = window.pane() {
                        pane.feed().input(input);
                    }
                }
            ));
            imp.driven_picker.replace(Some(Rc::clone(&picker)));
            picker
        });
        let Some((anchor, rect)) = self.at_the_row() else {
            return;
        };
        picker.open(view, &anchor, Some(&rect));
    }

    pub(super) fn open_labels(&self) {
        let imp = self.imp();
        let Some(client) = imp.client.borrow().clone() else {
            return;
        };
        let Some(account) = imp.accounts.borrow().first().copied() else {
            return;
        };
        let aims = self.aims();
        if aims.is_empty() {
            return;
        }
        let picker = imp.labels.borrow().clone();
        let picker = picker.unwrap_or_else(|| {
            let picker = crate::label_picker::LabelPicker::new(client.clone(), &self.keymap());
            picker.picker().connect_closed(glib::clone!(
                #[weak(rename_to = window)]
                self,
                move || window.clear_selection()
            ));
            imp.labels.replace(Some(Rc::clone(&picker)));
            picker
        });
        let threads = aims
            .iter()
            .filter_map(|aim| match aim {
                MessageTarget::Threads(threads) => Some(threads.clone()),
                _ => None,
            })
            .flatten()
            .collect();
        let Some((anchor, rect)) = self.at_the_row() else {
            return;
        };
        let target = self.picker_target();
        let aim = crate::label_picker::LabelAim {
            account,
            message: self.cursor_row().map(|row| row.id()),
            threads,
        };
        picker.open(&anchor, Some(&rect), &target, aim, move |command| {
            let (client, aims) = (client.clone(), aims.clone());
            glib::spawn_future_local(async move {
                for aim in aims {
                    // POSTIO-GLIB-SAFE: as `send`'s.
                    let sent = client.send(command.clone().with_target(aim)).await;
                    if let Err(error) = sent {
                        tracing::warn!(%error, "Focus could not send a command: {error}");
                    }
                }
            });
        });
    }

    pub(super) fn open_when(&self, when: When) {
        let imp = self.imp();
        let slot = match when {
            When::Snooze => &imp.snooze,
            When::Remind => &imp.remind,
        };
        let picker = slot.borrow().clone();
        let picker = picker.unwrap_or_else(|| {
            let picker = WhenPicker::new(&self.keymap(), when);
            picker.connect_chosen(glib::clone!(
                #[weak(rename_to = window)]
                self,
                move |at| window.send(match when {
                    When::Snooze => Command::Snooze {
                        target: MessageTarget::Selection,
                        until: Some(at.timestamp()),
                    },
                    When::Remind => Command::RemindIfNoReply {
                        target: MessageTarget::Selection,
                        at: Some(at.timestamp()),
                    },
                })
            ));
            slot.replace(Some(Rc::clone(&picker)));
            picker
        });
        let Some((anchor, rect)) = self.at_the_row() else {
            return;
        };
        picker.open(
            &anchor,
            Some(&rect),
            &self.picker_target(),
            (postio_ui::clock::now()).clone(),
        );
    }

    pub(super) fn at_the_row(&self) -> Option<(gtk::Widget, gdk::Rectangle)> {
        // With the message open over the list, the list is behind a modal dialog and cannot hold
        // the keyboard: a picker hangs from the dialog, under its action row.
        if let Some(reading) = self.reading()
            && reading.is_open()
            && let Some(hung) = reading.picker_anchor()
        {
            return Some(hung);
        }
        let pane = self.pane()?;
        let view = pane.view().clone();
        let row = match self.cursor_row() {
            Some(cursor) => pane
                .rows_on_screen()
                .into_iter()
                .find(|row| row.item().is_some_and(|item| item.id() == cursor.id())),
            None => {
                let child = self.cursor_child()?;
                pane.rows_on_screen()
                    .into_iter()
                    .find(|row| row.child().as_ref() == Some(&child))
            }
        };
        let rect = match row.and_then(|row| {
            row.compute_point(&view, &gtk::graphene::Point::new(0.0, 0.0))
                .map(|top| (top, row.height()))
        }) {
            Some((top, height)) => gdk::Rectangle::new(
                crate::list::row::subject_x(view.width()) as i32,
                top.y() as i32,
                1,
                height,
            ),
            None => gdk::Rectangle::new(crate::list::row::subject_x(view.width()) as i32, 0, 1, 1),
        };
        Some((view.upcast(), rect))
    }

    pub(super) fn picker_target(&self) -> String {
        postio_ui::focus_target::picker_target(&self.selection(), self.cursor_row().as_ref())
    }

    pub fn key_map(&self) -> Option<adw::Dialog> {
        self.visible_dialog()
            .filter(|dialog| dialog.widget_name() == KEY_MAP)
    }

    pub fn compose_dialog(&self) -> Option<adw::Dialog> {
        self.compose().and_then(|compose| compose.dialog())
    }

    pub fn composer(&self) -> Option<postio_widgets::composer::Composer> {
        self.compose().map(|compose| compose.composer().clone())
    }

    pub fn tick_clock(&self) {
        self.show_state();
        if let Some(pane) = self.pane() {
            pane.feed()
                .input(postio_focus::Input::ClockTick(postio_ui::clock::now()));
        }
    }

    pub fn desktop_clock_format(&self, format: &str) {
        let cycle = crate::desktop_clock::hour_cycle(format);
        match self.pane() {
            Some(pane) => pane.feed().input(postio_focus::Input::HourCycle(cycle)),
            None => postio_ui::times::set_hour_cycle(cycle),
        }
    }

    pub fn pane(&self) -> Option<ListPane> {
        self.imp().pane.borrow().clone()
    }

    pub fn rows_on_screen(&self) -> Vec<String> {
        self.pane()
            .map(|pane| {
                pane.rows_on_screen()
                    .iter()
                    .map(|row| row.spoken())
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn say(&self, sentence: &str) {
        self.imp().toast.show_notice(sentence);
        self.follow_toast();
    }

    pub(crate) fn teach_undo_key(&self) {
        let key = postio_ui::hints::key(&self.keymap(), CommandId::Undo);
        self.imp().toast.set_undo_key(key.clone());
        if let Some(settings) = self.settings() {
            settings.set_undo_key(key);
        }
    }

    pub(crate) fn show_removable(&self, sentence: &str, on_undo: impl Fn() + 'static) {
        self.teach_undo_key();
        self.imp().toast.show_removable(sentence, on_undo);
        self.follow_toast();
    }

    pub(super) fn follow_toast(&self) {
        let Some(toast) = self.imp().toast.showing() else {
            return;
        };
        toast.connect_dismissed(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |gone| {
                let mut on_screen = window.imp().on_screen.borrow_mut();
                if on_screen.as_ref() == Some(gone) {
                    on_screen.take();
                }
            }
        ));
        self.imp().on_screen.replace(Some(toast));
    }

    pub fn toast_showing(&self) -> Option<String> {
        self.imp()
            .on_screen
            .borrow()
            .as_ref()
            .and_then(|toast| toast.title().map(|title| title.to_string()))
    }

    pub fn toast_host(&self) -> Option<adw::ToastOverlay> {
        self.imp().toast.host()
    }

    pub fn toast(&self) -> Option<adw::Toast> {
        self.imp().on_screen.borrow().clone()
    }

    pub fn dismiss_toast(&self) {
        let toast = self.imp().on_screen.borrow().clone();
        if let Some(toast) = toast {
            toast.dismiss();
        }
    }
}
