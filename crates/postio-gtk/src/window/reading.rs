//! Links, reading pane, open message, attachment chooser, and source dialog on [`FocusWindow`].

use super::*;

impl FocusWindow {
    /// A link that arrives before the store is open waits for it.
    pub fn open_link(&self, uri: &str) {
        if let Some(mailto) = postio_model::mailto::Mailto::parse(uri) {
            return self.open_mailto(mailto);
        }
        let Some(message) = postio_ui::links::message(uri) else {
            self.imp().toast.show_notice(postio_ui::links::UNKNOWN);
            self.follow_toast();
            return;
        };
        let Some(client) = self.imp().client.borrow().clone() else {
            self.imp().pending_link.replace(Some(uri.to_owned()));
            return;
        };
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = window)]
            self,
            async move {
                use postio_model::listing::MailStore as _;
                // POSTIO-GLIB-SAFE: a oneshot receive; the host answers on its runtime (ADR 0041).
                let found = client.message_rows(vec![message]).await;
                let Some(row) = found.ok().and_then(|rows| rows.into_iter().next()) else {
                    window.imp().toast.show_notice(postio_ui::links::GONE);
                    window.follow_toast();
                    return;
                };
                if let Some(reading) = window.reading_dialog() {
                    reading.show_found(&window, message, &row.subject.unwrap_or_default(), None);
                }
            }
        ));
    }

    /// A link that arrives before the composer is mounted (a cold launch from a browser) waits for
    /// it.
    pub(super) fn open_mailto(&self, mailto: postio_model::mailto::Mailto) {
        match self.compose() {
            Some(compose) => compose.open_mailto(mailto),
            None => {
                self.imp().pending_mailto.replace(Some(mailto));
            }
        }
    }

    /// A layout of its own, so the widths come from the allocation and never from a size request
    /// the window would then refuse to shrink below;
    /// a crossing of the narrowest width a pane fits moves an open message between pane and dialog.
    pub(super) fn split(&self, list: &gtk::Box, pane: &gtk::Widget) -> gtk::Box {
        let split = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        split.add_css_class("focus-split");
        split.append(list);
        split.append(pane);
        let fits: Rc<Cell<Option<bool>>> = Rc::default();
        let window = self.downgrade();
        split.set_layout_manager(Some(crate::split::SplitLayout::new(move |width| {
            let now = postio_ui::focus_dialog::pane_width(width).is_some();
            if fits.replace(Some(now)) != Some(now) {
                let window = window.clone();
                glib::idle_add_local_once(move || {
                    if let Some(window) = window.upgrade() {
                        window.place_reading();
                    }
                });
            }
        })));
        split
    }

    pub(super) fn place_reading(&self) {
        use postio_ui::focus_dialog::{self, Placement};
        let imp = self.imp();
        let (Some(pane), Some(split)) = (
            imp.reading_pane.borrow().clone(),
            imp.split.borrow().clone(),
        ) else {
            return;
        };
        let chosen = match imp.focus_config.borrow().reading {
            postio_config::Reading::Pane => Placement::Pane,
            postio_config::Reading::Dialog => Placement::Dialog,
        };
        let width = match split.width() {
            0 => self.width(),
            width => width,
        };
        // The pane is the inbox list's: Filtered, the digest rules and a digest over the window
        // have no list beside it, and an empty inbox has nothing to open.
        let listing = imp.pages.visible_child_name().as_deref() == Some(INBOX)
            && self.digest().is_none()
            && imp
                .list_or_empty
                .borrow()
                .as_ref()
                .is_some_and(|stack| stack.visible_child_name().as_deref() == Some(LIST));
        let placement = if listing {
            focus_dialog::placement(chosen, width)
        } else {
            Placement::Dialog
        };
        imp.placement.set(placement);
        let beside = placement == Placement::Pane;
        pane.widget().set_visible(beside);
        if let Some(reading) = self.reading() {
            reading.place(beside.then(|| pane.message_slot()));
        }
        if let Some(compose) = self.compose() {
            compose.place(beside.then(|| pane.compose_slot()));
        }
        self.show_pane_page();
    }

    pub(crate) fn show_pane_page(&self) {
        use crate::reading_pane::Page;
        let Some(pane) = self.imp().reading_pane.borrow().clone() else {
            return;
        };
        let page = if self.compose().is_some_and(|compose| compose.in_pane()) {
            Page::Compose
        } else if self
            .reading()
            .is_some_and(|reading| reading.in_pane() && reading.is_open())
        {
            Page::Message
        } else {
            Page::Empty
        };
        pane.show(page);
    }

    pub(super) fn reading_beside(&self) -> bool {
        self.reading()
            .is_some_and(|reading| reading.in_pane() && reading.is_open())
    }

    pub fn reading_pane(&self) -> Option<gtk::Widget> {
        self.imp()
            .reading_pane
            .borrow()
            .as_ref()
            .map(|pane| pane.widget())
    }

    /// Over the list the dialog takes the pointer, so only the keys move the cursor, and they open
    /// what they land on themselves.
    pub(super) fn follow_cursor(&self) {
        if self.imp().placing_cursor.get() || !self.reading_beside() {
            return;
        }
        self.open_message();
    }

    /// The choice is written to `config.toml` as `[focus] reading`; the watcher's echo of the write
    /// changes nothing.
    pub(super) fn toggle_reading_pane(&self) {
        use postio_config::Reading;
        let imp = self.imp();
        let next = match imp.focus_config.borrow().reading {
            Reading::Dialog => Reading::Pane,
            Reading::Pane => Reading::Dialog,
        };
        imp.focus_config.borrow_mut().reading = next;
        self.place_reading();
        if let Some(menu) =
            self.lookup_action(crate::chrome::READING_PANE_ACTION.trim_start_matches("win."))
        {
            menu.change_state(&(next == Reading::Pane).to_variant());
        }
        let path = imp.config_path.borrow().clone();
        if let Some(path) = path {
            let original = std::fs::read_to_string(&path).unwrap_or_default();
            let written =
                postio_config::focus_edit::set_reading(&original, next).and_then(|edited| {
                    match edited {
                        Some(text) => postio_config::Config::write_text_to_path(&text, &path),
                        None => Ok(()),
                    }
                });
            if let Err(error) = written {
                tracing::warn!(%error, "Focus could not write where messages open");
            }
        }
        let beside = imp.placement.get() == postio_ui::focus_dialog::Placement::Pane;
        let said = postio_ui::focus_target::reading_placement(next == Reading::Pane, beside);
        imp.toast.show_notice(said);
        self.follow_toast();
        if !beside && let Some(reading) = self.reading().filter(|reading| reading.is_open()) {
            reading.dialog().grab_focus();
        }
    }

    pub(super) fn reading_dialog(&self) -> Option<Rc<crate::open::OpenMessage>> {
        let client = self.imp().client.borrow().clone()?;
        let reading = self
            .imp()
            .reading
            .borrow_mut()
            .get_or_insert_with(|| {
                let reading = crate::open::OpenMessage::new(
                    client,
                    &self.keymap(),
                    &crate::open::allowlist_path(),
                    self.imp().runtime.borrow().clone(),
                );
                reading.connect_command(glib::clone!(
                    #[weak(rename_to = window)]
                    self,
                    move |id| window.act(id)
                ));
                reading.connect_bar_room(glib::clone!(
                    #[weak(rename_to = window)]
                    self,
                    move |room| {
                        if let Some(pane) = window.pane() {
                            pane.feed().input(postio_focus::Input::BarRoom(room));
                        }
                    }
                ));
                reading.connect_thread_chip(glib::clone!(
                    #[weak(rename_to = window)]
                    self,
                    move |click| {
                        let Some(pane) = window.pane() else {
                            return;
                        };
                        pane.feed().input(match click {
                            crate::thread_bar::ChipClick::Message(index) => {
                                postio_focus::Input::ThreadBarChipClicked(index)
                            }
                            crate::thread_bar::ChipClick::More(from) => {
                                postio_focus::Input::ThreadBarMoreClicked { from }
                            }
                        });
                    }
                ));
                reading.connect_thread_menu(glib::clone!(
                    #[weak(rename_to = window)]
                    self,
                    move || window.act(CommandId::ThreadMenu)
                ));
                reading.connect_read(glib::clone!(
                    #[weak(rename_to = window)]
                    self,
                    move |message| window.post(Command::MarkReadOnDwell { message })
                ));
                self.imp().toast.set_over(Some(reading.toast_overlay()));
                reading.dialog().connect_closed(glib::clone!(
                    #[weak(rename_to = window)]
                    self,
                    move |_| window.focus_cursor_soon()
                ));
                reading.set_capture(self.imp().focus_config.borrow().vault.is_some());
                reading.set_model_verbs(&self.imp().focus_config.borrow());
                reading.set_window_active(self.imp().last_heard_active.get());
                reading.set_can_translate(self.imp().can_translate.get());
                reading.set_accounts(
                    self.imp()
                        .facts
                        .borrow()
                        .iter()
                        .map(|facts| (facts.id, facts.address.clone()))
                        .collect(),
                );
                if let Some(zoom) = self.imp().zoom.get() {
                    reading.reader().set_zoom(zoom);
                }
                // A zoom a person chose is the next message's too: written to `[reader]` alone,
                // which the watcher reads back as the zoom it already is.
                reading.reader().connect_zoom_changed(glib::clone!(
                    #[weak(rename_to = window)]
                    self,
                    move |percent| {
                        if let Some(path) = window.config_path() {
                            match postio_config::save_zoom(&path, percent) {
                                Ok(()) => window.imp().zoom_saves.borrow_mut().saved(percent),
                                Err(error) => tracing::warn!(%error, "could not save the zoom"),
                            }
                        }
                    }
                ));
                // The notice only asks; leaving the list is logged by the host, on this one
                // deliberate click.
                reading.reader().connect_unsubscribe_activated(glib::clone!(
                    #[weak(rename_to = window)]
                    self,
                    move |_| {
                        if let Some(message) = window.reading().and_then(|r| r.shown()) {
                            window.unsubscribe(message);
                        }
                    }
                ));
                reading.connect_chip(glib::clone!(
                    #[weak(rename_to = window)]
                    self,
                    move |part| window.offer_choices(Some(part))
                ));
                reading.connect_changed(glib::clone!(
                    #[weak(rename_to = window)]
                    self,
                    move || window.reading_changed()
                ));
                if let Some(pane) = self.imp().reading_pane.borrow().as_ref()
                    && self.imp().placement.get() == postio_ui::focus_dialog::Placement::Pane
                {
                    reading.place(Some(pane.message_slot()));
                }
                reading
            })
            .clone();
        Some(reading)
    }

    pub(super) fn reading_changed(&self) {
        // Told at once, so a message closed by its own button is off the controller's stack before
        // any key is resolved.
        self.sync_surfaces();
        let Some(reading) = self.reading() else {
            return;
        };
        if !reading.is_open() {
            // What was said while the message was up (a send queued, an archive done) goes on being
            // said, with its Undo, over the list.
            if self.imp().toast.rehome() {
                self.follow_toast();
            }
            self.place_reading();
        }
        // The offer ends with the moment it was made, rather than staying reachable by key unseen.
        if reading.is_open() && self.imp().toast.drop_offer() {
            self.imp().on_screen.take();
        }
        self.show_pane_page();
        if reading.in_pane() && !reading.is_open() {
            self.focus_list();
        }
        if let Some(results) = self.results() {
            results.set_window_open(reading.is_open());
        }
    }

    /// The controller decides what opens (a draft is written, not read). With a message already up,
    /// it follows the cursor instead.
    pub(super) fn open_message(&self) {
        self.sync_surfaces();
        let Some(pane) = self.pane() else {
            return;
        };
        if pane.feed().top_surface() == Some(SurfaceKind::Message) {
            pane.feed().input(postio_focus::Input::Follow);
        } else {
            pane.feed().command(CommandId::OpenMessage);
        }
    }

    pub(super) fn show_message(&self, message: MessageId, index: u32, total: u32) {
        if let Some(view) = self.filtered()
            && let Some(reading) = self.reading_dialog()
        {
            let subject = view.focused_subject().unwrap_or_default();
            reading.show_found(self, message, &subject, None);
            crate::a11y::teach_shortcuts(&reading.view());
            crate::motion::keep_to_budget(&reading.view());
            return;
        }
        if let Some(reading) = self.reading_dialog()
            && reading.is_open()
            && self
                .pane()
                .is_some_and(|pane| pane.feed().walking(message, reading.row()))
        {
            reading.show_in_place(message);
            return;
        }
        let row = self.pane().and_then(|pane| {
            let at = pane.feed().list().position_of(message)?;
            pane.feed()
                .list()
                .item(at)
                .and_downcast::<RowObject>()
                .and_then(|row| row.item())
        });
        if self
            .pane()
            .is_some_and(|pane| pane.feed().among_hits(message))
            && let Some(reading) = self.reading_dialog()
        {
            let subject = row
                .as_ref()
                .and_then(|row| row.as_conversation())
                .and_then(|conversation| conversation.summary.subject.clone())
                .unwrap_or_default();
            let hit = crate::open::Position { index, total };
            reading.show_found(self, message, &subject, Some(hit));
            crate::a11y::teach_shortcuts(&reading.view());
            crate::motion::keep_to_budget(&reading.view());
            return;
        }
        // A message of a thread that is not its newest has no list row: it opens by its id, titled
        // by the cursor's row, or the open thread's row on a child.
        if row.is_none()
            && let Some(pane) = self.pane()
            && let Some(reading) = self.reading_dialog()
        {
            if self.today().is_some() {
                reading.show_from_today(self, message);
                crate::a11y::teach_shortcuts(&reading.view());
                crate::motion::keep_to_budget(&reading.view());
                return;
            }
            let on_row = self.cursor_row().or_else(|| {
                let open = pane.feed().shown().open_thread()?;
                pane.feed()
                    .list()
                    .item(open.anchor)
                    .and_downcast::<RowObject>()
                    .and_then(|row| row.item())
            });
            let subject = on_row
                .and_then(|row| {
                    row.as_conversation()
                        .and_then(|conversation| conversation.summary.subject.clone())
                })
                .unwrap_or_default();
            let _ = (index, total);
            reading.show_found(self, message, &subject, None);
            crate::a11y::teach_shortcuts(&reading.view());
            crate::motion::keep_to_budget(&reading.view());
            return;
        }
        let (Some(row), Some(reading)) = (row, self.reading_dialog()) else {
            if let Some(pane) = self.pane() {
                pane.feed()
                    .input(postio_focus::Input::SurfaceClosed(SurfaceKind::Message));
            }
            return;
        };
        let position = crate::open::Position { index, total };
        // Beside the list the pane follows the cursor, and `j` both moves it and asks.
        if reading.showing_row() == Some(row.id()) && reading.in_pane() {
            return;
        }
        reading.show(self, &row, position);
        crate::a11y::teach_shortcuts(&reading.view());
        crate::motion::keep_to_budget(&reading.view());
    }

    pub fn set_launcher(&self, launch: impl Fn(&str) + 'static) {
        self.imp().launcher.replace(Some(Rc::new(launch)));
    }

    /// Linux has no system Quick Look, so Space opens the copy in the desktop's app. The copy stays
    /// until the controller takes it away, since the app may still be reading it; Save writes it
    /// elsewhere and lets the copy go either way.
    pub(super) fn file_copy(&self, copy: Option<&postio_focus::FileCopy>) {
        let Some(copy) = copy else {
            return;
        };
        match copy.purpose {
            postio_focus::FilePurpose::Preview => {
                let uri = gio::File::for_path(&copy.path).uri();
                self.launch(&uri);
            }
            postio_focus::FilePurpose::Save => {
                let from = copy.path.clone();
                let suggested = postio_ui::reader::parts::clean_file_name(&copy.name)
                    .unwrap_or_else(|| "file".to_owned());
                let weak = self.downgrade();
                self.pick_place_or_not(
                    crate::chooser::SavePick::File { suggested },
                    move |chosen| {
                        let Some(window) = weak.upgrade() else {
                            return;
                        };
                        if let Some(to) = chosen
                            && let Err(error) = std::fs::copy(&from, &to)
                        {
                            tracing::warn!(kind = ?error.kind(), "a search's file could not be saved");
                            window.show_toast(
                                "Postio could not save that file.",
                                &postio_focus::ToastKind::Notice,
                            );
                        }
                        if let Some(pane) = window.pane() {
                            pane.feed().input(postio_focus::Input::FileCopyDone);
                        }
                    },
                );
            }
        }
    }

    pub(super) fn launch(&self, uri: &str) {
        let launch = self.imp().launcher.borrow().clone();
        match launch {
            Some(launch) => launch(uri),
            None => {
                // POSTIO-CONSENT: runs only when the person chooses a link, a part in the open-with
                // chooser (`A`, then a row) or an event's call (`join_call`), one at a time;
                // nothing opens on render, on arrival or from a setting.
                gtk::UriLauncher::new(uri).launch(Some(self), None::<&gio::Cancellable>, |_| {})
            }
        }
    }

    pub(super) fn offer_choices(&self, at: Option<postio_model::ids::AttachmentId>) {
        let Some(reading) = self.reading().filter(|reading| reading.is_open()) else {
            return;
        };
        let choices = reading.choices();
        if choices.is_empty() {
            self.imp()
                .toast
                .show_notice(postio_ui::focus_target::NOTHING_TO_OPEN);
            self.follow_toast();
            return;
        }
        let at = at.and_then(|wanted| {
            choices.iter().position(
                |choice| matches!(choice, crate::chooser::Choice::Part { id, .. } if *id == wanted),
            )
        });
        self.imp().choices.replace(choices.clone());
        let window = self.downgrade();
        let describe = self.imp().focus_config.borrow().describes_images();
        let summarise = self
            .imp()
            .focus_config
            .borrow()
            .model_for(postio_config::model::ModelFeature::AttachmentSummary)
            .is_some();
        crate::chooser::dialog(&choices, at, describe, summarise, move |pick| {
            if let Some(window) = window.upgrade() {
                window.pick_choice(pick);
            }
        })
        .present(Some(self));
    }

    pub fn set_file_picker(
        &self,
        pick: impl Fn(crate::chooser::SavePick, Box<dyn FnOnce(Option<std::path::PathBuf>)>) + 'static,
    ) {
        self.imp().file_picker.replace(Some(Rc::new(pick)));
    }

    pub(super) fn pick_place(
        &self,
        pick: crate::chooser::SavePick,
        then: impl FnOnce(std::path::PathBuf) + 'static,
    ) {
        // Dismissed is a person's answer, not a fault: nothing is written and nothing is said.
        self.pick_place_or_not(pick, move |chosen| {
            if let Some(path) = chosen {
                then(path);
            }
        });
    }

    pub(super) fn pick_place_or_not(
        &self,
        pick: crate::chooser::SavePick,
        answer: impl FnOnce(Option<std::path::PathBuf>) + 'static,
    ) {
        let seam = self.imp().file_picker.borrow().clone();
        if let Some(seam) = seam {
            return seam(pick, Box::new(answer));
        }
        // POSTIO-CONSENT: runs only when the person pressed Save or Save all
        // in the chooser; the portal's dialog is theirs to dismiss.
        let dialog = gtk::FileDialog::new();
        let done = move |chosen: Result<gio::File, glib::Error>| {
            answer(chosen.ok().and_then(|file| file.path()));
        };
        match pick {
            crate::chooser::SavePick::File { suggested } => {
                dialog.set_title("Save attachment");
                dialog.set_initial_name(Some(&suggested));
                dialog.save(Some(self), None::<&gio::Cancellable>, done);
            }
            crate::chooser::SavePick::Folder => {
                dialog.set_title("Save attachments to");
                dialog.select_folder(Some(self), None::<&gio::Cancellable>, done);
            }
            crate::chooser::SavePick::Cards => {
                dialog.set_title(&postio_ui::contacts_io::panel_words().import_title);
                dialog.open(Some(self), None::<&gio::Cancellable>, done);
            }
            crate::chooser::SavePick::CardsFile { suggested } => {
                dialog.set_title(&postio_ui::contacts_io::panel_words().export_title);
                dialog.set_initial_name(Some(&suggested));
                dialog.save(Some(self), None::<&gio::Cancellable>, done);
            }
            crate::chooser::SavePick::Key => {
                dialog.set_title("Import key");
                let keys = gtk::FileFilter::new();
                keys.set_name(Some("Public keys"));
                for pattern in ["*.asc", "*.gpg", "*.pgp", "*.key"] {
                    keys.add_pattern(pattern);
                }
                let filters = gio::ListStore::new::<gtk::FileFilter>();
                filters.append(&keys);
                dialog.set_filters(Some(&filters));
                dialog.open(Some(self), None::<&gio::Cancellable>, done);
            }
            crate::chooser::SavePick::Message { suggested } => {
                dialog.set_title("Save message");
                dialog.set_initial_name(Some(&suggested));
                dialog.save(Some(self), None::<&gio::Cancellable>, done);
            }
        }
    }

    pub fn choices_shown(&self) -> Vec<(String, String)> {
        let shown = self
            .visible_dialog()
            .is_some_and(|dialog| dialog.widget_name() == crate::chooser::DIALOG_NAME);
        if !shown {
            return Vec::new();
        }
        self.imp()
            .choices
            .borrow()
            .iter()
            .map(crate::chooser::Choice::said)
            .collect()
    }

    pub fn choose(&self, index: usize) {
        self.close_chooser();
        self.open_choice(index);
    }

    pub fn choice_focused(&self) -> Option<String> {
        self.visible_dialog()
            .filter(|dialog| dialog.widget_name() == crate::chooser::DIALOG_NAME)
            .and_then(|dialog| crate::chooser::selected(&dialog))
    }

    pub(super) fn close_chooser(&self) {
        if let Some(dialog) = self
            .visible_dialog()
            .filter(|dialog| dialog.widget_name() == crate::chooser::DIALOG_NAME)
        {
            dialog.close();
        }
    }

    pub(super) fn pick_choice(&self, pick: crate::chooser::Pick) {
        use crate::chooser::Pick;
        match pick {
            Pick::Open(index) => self.open_choice(index),
            Pick::Save(index) => self.save_choice(index),
            Pick::SaveAll => self.save_all_parts(),
            Pick::Describe(index) => self.describe_choice(index),
            Pick::Summarise(index) => self.summarise_choice(index),
        }
    }

    pub fn show_image_description(&self, name: &str, text: &str) {
        crate::chooser::described(name, text).present(Some(self));
    }

    pub fn show_attachment_summary(
        &self,
        name: &str,
        summary: &postio_model::summary::AttachmentSummary,
    ) {
        crate::chooser::said(name, summary).present(Some(self));
    }

    pub(super) fn describe_choice(&self, index: usize) {
        let choice = self.imp().choices.borrow().get(index).cloned();
        self.imp().choices.borrow_mut().clear();
        let (Some(crate::chooser::Choice::Part { id, name, .. }), Some(client)) =
            (choice, self.imp().client.borrow().clone())
        else {
            return;
        };
        self.imp()
            .toast
            .show_notice(&postio_ui::reader::parts::describing(&name));
        self.follow_toast();
        let window = self.downgrade();
        glib::spawn_future_local(async move {
            // POSTIO-GLIB-SAFE: a oneshot receive; the host answers on its runtime (ADR 0041).
            let said = client.describe_image(id).await;
            let Some(window) = window.upgrade() else {
                return;
            };
            match said {
                Ok(Some(text)) if !text.is_empty() => window.show_image_description(&name, &text),
                Ok(_) => {
                    window
                        .imp()
                        .toast
                        .show_notice(&postio_ui::reader::parts::nothing_to_describe(&name));
                    window.follow_toast();
                }
                Err(error) => {
                    window.imp().toast.show_notice(&error.to_string());
                    window.follow_toast();
                }
            }
        });
    }

    pub(super) fn summarise_choice(&self, index: usize) {
        let choice = self.imp().choices.borrow().get(index).cloned();
        self.imp().choices.borrow_mut().clear();
        let (Some(crate::chooser::Choice::Part { id, name, .. }), Some(client)) =
            (choice, self.imp().client.borrow().clone())
        else {
            return;
        };
        self.imp()
            .toast
            .show_notice(&postio_ui::reader::parts::reading(&name));
        self.follow_toast();
        let window = self.downgrade();
        glib::spawn_future_local(async move {
            // POSTIO-GLIB-SAFE: a oneshot receive; the host answers on its runtime (ADR 0041).
            let said = client.attachment_summary(id).await;
            let Some(window) = window.upgrade() else {
                return;
            };
            match said {
                Ok(Some(summary)) if !summary.is_empty() => {
                    window.show_attachment_summary(&name, &summary);
                }
                Ok(_) => {
                    window
                        .imp()
                        .toast
                        .show_notice(&postio_ui::reader::parts::nothing_to_say(&name));
                    window.follow_toast();
                }
                Err(error) => {
                    window.imp().toast.show_notice(&error.to_string());
                    window.follow_toast();
                }
            }
        });
    }

    pub(super) fn save_choice(&self, index: usize) {
        let choice = self.imp().choices.borrow().get(index).cloned();
        self.imp().choices.borrow_mut().clear();
        let Some(crate::chooser::Choice::Part { id, .. }) = choice else {
            return;
        };
        let (Some(reading), Some(client)) = (self.reading(), self.imp().client.borrow().clone())
        else {
            return;
        };
        let (Some(message), Some(node)) = (reading.shown(), reading.part_node(id)) else {
            return;
        };
        let suggested = postio_ui::reader::parts::save_name(&node);
        let window = self.downgrade();
        self.pick_place(crate::chooser::SavePick::File { suggested }, move |to| {
            glib::spawn_future_local(async move {
                // POSTIO-GLIB-SAFE: a oneshot receive; the host answers on its runtime (ADR 0041).
                let saved = client.save_part(message, id, to).await;
                let Some(window) = window.upgrade() else {
                    return;
                };
                match saved {
                    Ok(path) => {
                        let name = path
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        window
                            .imp()
                            .toast
                            .show_notice(&postio_ui::reader::parts::saved(&name));
                    }
                    Err(error) => window.imp().toast.show_notice(&error.to_string()),
                }
                window.follow_toast();
            });
        });
    }

    pub(super) fn save_all_parts(&self) {
        self.imp().choices.borrow_mut().clear();
        let (Some(reading), Some(client)) = (self.reading(), self.imp().client.borrow().clone())
        else {
            return;
        };
        let Some(message) = reading.shown() else {
            return;
        };
        let nodes = reading.part_nodes();
        if nodes.is_empty() {
            return;
        }
        let window = self.downgrade();
        self.pick_place(crate::chooser::SavePick::Folder, move |folder| {
            let names = postio_ui::reader::parts::save_names(&nodes);
            let targets: Vec<_> = nodes
                .iter()
                .zip(names)
                .filter_map(|(node, name)| Some((node.attachment?, folder.join(name))))
                .collect();
            let count = targets.len();
            glib::spawn_future_local(async move {
                // POSTIO-GLIB-SAFE: as `save_choice`'s.
                let saved = client.save_parts(message, targets).await;
                let Some(window) = window.upgrade() else {
                    return;
                };
                let said = match saved {
                    Ok(failed) => postio_ui::reader::parts::saved_all(count, failed),
                    Err(error) => error.to_string(),
                };
                window.imp().toast.show_notice(&said);
                window.follow_toast();
            });
        });
    }

    pub(super) fn open_choice(&self, index: usize) {
        let Some(choice) = self.imp().choices.borrow().get(index).cloned() else {
            return;
        };
        self.imp().choices.borrow_mut().clear();
        match choice {
            crate::chooser::Choice::Link { target, .. } => self.launch(&target),
            crate::chooser::Choice::Part { id, .. } => {
                let (Some(message), Some(client)) = (
                    self.reading().and_then(|reading| reading.shown()),
                    self.imp().client.borrow().clone(),
                ) else {
                    return;
                };
                let window = self.downgrade();
                glib::spawn_future_local(async move {
                    // POSTIO-GLIB-SAFE: a oneshot receive; the host answers on its runtime (ADR 0041).
                    let written = client.open_part(message, id).await;
                    let Some(window) = window.upgrade() else {
                        return;
                    };
                    match written {
                        Ok(path) => window.launch(&gio::File::for_path(path).uri()),
                        Err(error) => {
                            window.imp().toast.show_notice(&error.to_string());
                            window.follow_toast();
                        }
                    }
                });
            }
        }
    }

    pub fn source(&self) -> Option<postio_widgets::source::SourceDialog> {
        self.imp()
            .source
            .borrow()
            .as_ref()
            .map(|(_, dialog)| dialog.clone())
    }

    pub(super) fn source_of(&self) -> Option<MessageId> {
        self.imp()
            .source
            .borrow()
            .as_ref()
            .map(|(message, _)| *message)
    }

    pub(super) fn view_source(&self, message: MessageId) {
        let Some(client) = self.imp().client.borrow().clone() else {
            return;
        };
        let window = self.downgrade();
        glib::spawn_future_local(async move {
            // POSTIO-GLIB-SAFE: a client call is a oneshot receive; the host
            // answers on its own runtime (ADR 0041).
            let read = client.source_view(message, false).await;
            let Some(window) = window.upgrade() else {
                return;
            };
            match read {
                Ok(view) => window.present_source(message, view),
                Err(error) => {
                    window.imp().toast.show_notice(&error.to_string());
                    window.follow_toast();
                }
            }
        });
    }

    pub(super) fn present_source(&self, message: MessageId, view: postio_ui::source::SourceView) {
        let weak = self.downgrade();
        let dialog =
            postio_widgets::source::SourceDialog::new(view, &self.keymap(), move |command| {
                if let Some(window) = weak.upgrade() {
                    window.run_in_controller(command);
                }
            });
        let weak = self.downgrade();
        dialog.dialog().connect_closed(move |_| {
            if let Some(window) = weak.upgrade() {
                window.imp().source.replace(None);
                window.imp().toast.set_over(
                    window
                        .reading()
                        .filter(|reading| reading.is_open())
                        .map(|reading| reading.toast_overlay()),
                );
                window.sync_surfaces();
                if !window.reading().is_some_and(|reading| reading.is_open()) {
                    window.focus_cursor_soon();
                }
            }
        });
        dialog.dialog().present(Some(self));
        self.imp().toast.set_over(Some(dialog.toast_overlay()));
        dialog.show_tab(dialog.tab());
        self.imp().source.replace(Some((message, dialog)));
        self.sync_surfaces();
    }

    pub(super) fn refresh_source(&self, message: MessageId) {
        let Some(client) = self.imp().client.borrow().clone() else {
            return;
        };
        let window = self.downgrade();
        glib::spawn_future_local(async move {
            // POSTIO-GLIB-SAFE: a client call is a oneshot receive (ADR 0041).
            let read = client.source_view(message, false).await;
            if let (Some(window), Ok(view)) = (window.upgrade(), read)
                && let Some(dialog) = window
                    .source()
                    .filter(|_| window.source_of() == Some(message))
            {
                dialog.set_view(view);
            }
        });
    }

    pub(super) fn save_source(&self) {
        let (Some(message), Some(client)) = (self.source_of(), self.imp().client.borrow().clone())
        else {
            return;
        };
        let subject = self
            .source()
            .map(|dialog| dialog.subject())
            .unwrap_or_default();
        let window = self.downgrade();
        self.pick_place(
            crate::chooser::SavePick::Message {
                suggested: postio_ui::source::eml_name(&subject),
            },
            move |to| {
                glib::spawn_future_local(async move {
                    // POSTIO-GLIB-SAFE: a client call is a oneshot receive (ADR 0041).
                    let saved = client.export_messages(vec![(message, to)]).await;
                    let Some(window) = window.upgrade() else {
                        return;
                    };
                    let said = match saved {
                        Ok(paths) => postio_ui::reader::parts::saved(
                            &paths
                                .first()
                                .and_then(|path| path.file_name())
                                .map(|name| name.to_string_lossy().into_owned())
                                .unwrap_or_default(),
                        ),
                        Err(error) => error.to_string(),
                    };
                    window.imp().toast.show_notice(&said);
                    window.follow_toast();
                });
            },
        );
    }

    pub(super) fn import_key(&self) {
        use postio_client::protocol::ImportFrom;
        let (Some(message), Some(client)) = (self.source_of(), self.imp().client.borrow().clone())
        else {
            return;
        };
        let window = self.downgrade();
        glib::spawn_future_local(async move {
            // POSTIO-GLIB-SAFE: a client call is a oneshot receive (ADR 0041).
            let attached = client.import_keys(ImportFrom::Message(message)).await;
            let Some(this) = window.upgrade() else {
                return;
            };
            match attached {
                Ok(imported) if imported.keys > 0 => this.said_imported(Ok(imported)),
                _ => this.pick_place(crate::chooser::SavePick::Key, move |path| {
                    glib::spawn_future_local(async move {
                        // POSTIO-GLIB-SAFE: a oneshot receive; the host reads the file.
                        let imported = client.import_keys(ImportFrom::File(path)).await;
                        if let Some(this) = window.upgrade() {
                            this.said_imported(imported);
                        }
                    });
                }),
            }
        });
    }

    pub(super) fn said_imported(
        &self,
        imported: Result<postio_ui::source::Imported, postio_model::listing::StoreError>,
    ) {
        let said = match imported {
            Ok(imported) => postio_ui::source::imported_line(&imported),
            Err(error) => error.to_string(),
        };
        self.imp().toast.show_notice(&said);
        self.follow_toast();
    }

    pub(super) fn source_verb(&self, verb: postio_focus::SourceVerb) {
        use postio_focus::SourceVerb;
        let Some(dialog) = self.source() else {
            return;
        };
        match verb {
            SourceVerb::Tab(tab) => dialog.show_tab(tab),
            SourceVerb::Copy => {
                if let Some(selected) = dialog.selection() {
                    self.clipboard().set_text(&selected);
                    return;
                }
                let bytes = dialog.bytes();
                if !bytes.is_empty() {
                    self.clipboard().set_text(&String::from_utf8_lossy(&bytes));
                }
            }
            SourceVerb::Save => self.save_source(),
            SourceVerb::Unfold => {
                dialog.unfold();
            }
            SourceVerb::Find => dialog.find(),
            SourceVerb::Import => self.import_key(),
            _ => {}
        }
    }
}
