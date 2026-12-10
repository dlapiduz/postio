//! Keyboard routing, dialog key capture, surface stack, and reader/capture key handling.

use super::*;

impl FocusWindow {
    /// GTK runs a key press from the focus up to the innermost dialog and stops there, so the
    /// window's controller never sees a key while a dialog is up.
    /// Each dialog gets a controller that asks the window, the composer's too: its host's
    /// `handle_key` takes nothing.
    pub(super) fn keys_under_dialogs(&self) {
        let dialogs = self.dialogs();
        dialogs.connect_items_changed(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |dialogs, at, _, added| {
                for index in at..at + added {
                    let Some(dialog) = dialogs.item(index).and_downcast::<adw::Dialog>() else {
                        continue;
                    };
                    window.give_keys(&dialog);
                }
            }
        ));
        self.imp().dialogs.replace(Some(dialogs));
    }

    pub(super) fn give_keys(&self, dialog: &adw::Dialog) {
        const KEYS: &str = "focus-window-keys";
        let controllers = dialog.observe_controllers();
        let has = (0..controllers.n_items()).any(|index| {
            controllers
                .item(index)
                .and_downcast::<gtk::EventController>()
                .is_some_and(|controller| controller.name().as_deref() == Some(KEYS))
        });
        if has {
            return;
        }
        let keys = gtk::EventControllerKey::new();
        keys.set_name(Some(KEYS));
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(glib::clone!(
            #[weak(rename_to = window)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |controller, key, _, state| {
                let press = (controller.current_event_time(), key.into_glib());
                // A press with no time is one a test emitted, not a repeat.
                if press.0 != 0 && window.imp().last_key.get() == Some(press) {
                    return glib::Propagation::Proceed;
                }
                window.handle_key(key, state)
            }
        ));
        dialog.add_controller(keys);
    }

    /// Leaving is all there is to do before there is an inbox; the rest are the page's own, its
    /// button's Return among them.
    pub(super) fn key_before_mail(&self, chord: &postio_ui::keymap::Chord) -> glib::Propagation {
        let (mut resolver, _) = crate::keys::resolver(&self.keymap());
        match resolver.press(chord, KeyContext::List, false, std::time::Instant::now()) {
            Outcome::Command(id)
                if matches!(
                    id.parse::<CommandId>(),
                    Ok(CommandId::Quit | CommandId::CloseWindow)
                ) =>
            {
                self.act(CommandId::Quit);
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        }
    }

    /// The whole keyboard path in one call: a test presses a key through it without synthesizing a
    /// GDK event, which GTK4 gives no supported way to do.
    pub fn handle_key(&self, key: gdk::Key, state: gdk::ModifierType) -> glib::Propagation {
        if self.key_context() == KeyContext::ComposerWindow
            && let Some(compose) = self.compose()
        {
            return compose.composer().handle_key(key, state);
        }
        if matches!(key, gdk::Key::Tab | gdk::Key::Escape)
            && state.is_empty()
            && self.key_context() == KeyContext::Composer
            && self
                .compose()
                .is_some_and(|compose| compose.thread.suggestion().is_some())
        {
            self.run_in_controller(if key == gdk::Key::Tab {
                CommandId::UseSuggestion
            } else {
                CommandId::DismissSuggestion
            });
            return glib::Propagation::Stop;
        }
        // A picker at the row has the keyboard: its keys are the picker context's. The row menu has
        // it while up: Escape closes it, a verb's key runs that verb, and the arrows and Enter walk
        // and press its items as GTK does.
        if let Some(menu) = self.row_menu().filter(|menu| menu.is_open()) {
            let command = postio_widgets::keys::chord(key, state).and_then(|chord| {
                let mut resolver = self.imp().resolver.borrow_mut();
                match resolver.as_mut()?.press(
                    &chord,
                    KeyContext::List,
                    false,
                    postio_ui::clock::instant(),
                ) {
                    Outcome::Command(id) => id.parse::<CommandId>().ok(),
                    _ => None,
                }
            });
            return if menu.press(command, key) {
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            };
        }
        if let Some(picker) = self.open_picker() {
            return if picker.press(key, state) {
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            };
        }
        // A Shortcuts row waiting for its key, or asking to move one, takes every key, Escape
        // included, until it is answered.
        if self.settings_takes_every_key() {
            return glib::Propagation::Proceed;
        }
        let Some(chord) = postio_widgets::keys::chord(key, state) else {
            return glib::Propagation::Proceed;
        };
        // The Files tab's arrows walk its grid two ways, where elsewhere in the results they are
        // the list's `Down`, `Up` and `Right` to open.
        if state.is_empty()
            && self.top_surface().is_none()
            && self
                .results()
                .is_some_and(|results| results.grid_arrow(key))
        {
            return glib::Propagation::Stop;
        }
        if self.imp().resolver.borrow().is_none() {
            return self.key_before_mail(&chord);
        }
        let typing = self.is_typing();
        let outcome = {
            let context = self.key_context();
            let mut resolver = self.imp().resolver.borrow_mut();
            let Some(resolver) = resolver.as_mut() else {
                return glib::Propagation::Proceed;
            };
            resolver.press(&chord, context, typing, postio_ui::clock::instant())
        };
        let command = match &outcome {
            Outcome::Command(id) => id.parse::<CommandId>().ok(),
            _ => None,
        };
        // The surfaces over the list are the controller's table (`postio_focus::Route`): what it
        // says is its own, it runs; what it gives the toolkit, the widget under the keyboard takes.
        let top = self.top_surface();
        if top == Some(SurfaceKind::Composer)
            && let Some(compose) = self.compose()
        {
            return match outcome {
                Outcome::Command(id) => match id.parse::<CommandId>() {
                    Ok(
                        id @ (CommandId::PopOut
                        | CommandId::ReplyToLatest
                        | CommandId::ShowNewer
                        | CommandId::ExpandQuoted
                        | CommandId::ForwardWhat1
                        | CommandId::ForwardWhat2
                        | CommandId::ForwardWhat3
                        | CommandId::SuggestReply
                        | CommandId::TranslateReply
                        | CommandId::RewriteShorter
                        | CommandId::RewriteFriendlier
                        | CommandId::RewriteFormal
                        | CommandId::FixGrammar
                        | CommandId::UseSuggestion
                        | CommandId::DismissSuggestion),
                    ) => {
                        self.run_in_controller(id);
                        glib::Propagation::Stop
                    }
                    Ok(id) => {
                        compose.dispatch(id);
                        glib::Propagation::Stop
                    }
                    Err(_) => glib::Propagation::Proceed,
                },
                Outcome::Pending(_) => glib::Propagation::Stop,
                Outcome::Unhandled => glib::Propagation::Proceed,
            };
        }
        // The arrows and paging keys read the message, though the list's `Down` and `Up` are the
        // same chords.
        if top == Some(SurfaceKind::Message) && self.scroll_reading(key, state) {
            return glib::Propagation::Stop;
        }
        // Reading and writing a file are the window's whatever surface is on top: the controller
        // has no file to give.
        if let Some(command @ (CommandId::ContactsImport | CommandId::ContactsExport)) = command {
            self.act(command);
            return glib::Propagation::Stop;
        }
        // Filtered's rows are walked, selected and opened by the controller's Filtered surface,
        // which holds its own cursor: the inbox's list behind it is not what `x` or `j` mean here.
        if let Some(command) = command
            && self.filtered().is_some()
            && actions::filtered_owns(command)
        {
            self.run_in_controller(command);
            return glib::Propagation::Stop;
        }
        if let Some(command) = command {
            match self.route(command) {
                Route::Controller => {
                    self.run_in_controller(command);
                    return glib::Propagation::Stop;
                }
                Route::Toolkit => return glib::Propagation::Proceed,
                Route::Surface(_) | Route::List => {}
                _ => {}
            }
        }
        match top {
            Some(SurfaceKind::Message) if self.visible_dialog().is_some() => {
                // What `reading_key` has no arm for goes to the window, so a command bound in the
                // open message is never dropped.
                let reached = self.reading_key(outcome.clone());
                if reached == glib::Propagation::Proceed
                    && let Some(command) = command
                    // `Return` on the message already open is the message's
                    // own (it scrolls), not the list's open.
                    && command != CommandId::OpenMessage
                {
                    self.act(command);
                    return glib::Propagation::Stop;
                }
                return reached;
            }
            // A message open beside the list has the open message's keys; the list keeps the rest,
            // `/` and `x` among them.
            Some(SurfaceKind::Message) => {
                if let Some(command) = command
                    && self.reading_key(outcome.clone()) == glib::Propagation::Proceed
                {
                    self.act(command);
                }
                return glib::Propagation::Stop;
            }
            Some(SurfaceKind::Digest) => return self.digest_key(outcome),
            Some(SurfaceKind::Capture) => return self.capture_key(outcome),
            Some(SurfaceKind::Settings) => return self.settings_key(outcome),
            // A dialog over the window has the keyboard: only the keys that close it are the
            // window's, the rest go on to the dialog rather than moving the list underneath.
            Some(SurfaceKind::KeyMap | SurfaceKind::Dialog) => {
                return glib::Propagation::Proceed;
            }
            _ => {}
        }
        match outcome {
            Outcome::Command(id) => match id.parse::<CommandId>() {
                Ok(id) => {
                    self.act(id);
                    glib::Propagation::Stop
                }
                // A binding for a command this build does not know: leave the
                // key alone rather than swallow it.
                Err(_) => glib::Propagation::Proceed,
            },
            // Half a sequence is consumed, so its first key does not also
            // reach the widget underneath.
            Outcome::Pending(_) => glib::Propagation::Stop,
            Outcome::Unhandled => {
                tracing::debug!(chord = %chord, typing, "key resolved to nothing");
                glib::Propagation::Proceed
            }
        }
    }

    /// Only the top dialog is known, so a dialog under it is told again when it is the top.
    pub(super) fn surfaces_now(&self) -> Vec<SurfaceKind> {
        let mut now = Vec::new();
        if self.filtered().is_some() {
            now.push(SurfaceKind::Filtered);
        }
        if self.bar().is_some_and(|bar| bar.is_open()) {
            now.push(SurfaceKind::Bar);
        }
        if self.reading_beside() {
            now.push(SurfaceKind::Message);
        }
        let over_message = self.reading().is_some_and(|reading| reading.is_open());
        if over_message {
            if !now.contains(&SurfaceKind::Message) {
                now.push(SurfaceKind::Message);
            }
            if self
                .imp()
                .thread_menu
                .borrow()
                .as_ref()
                .is_some_and(|menu| menu.is_open())
            {
                now.push(SurfaceKind::ThreadMenu);
            }
            if self
                .imp()
                .outline
                .borrow()
                .as_ref()
                .is_some_and(|outline| outline.is_open())
            {
                now.push(SurfaceKind::Outline);
            }
        }
        if self.compose().is_some_and(|compose| compose.is_showing()) {
            // On Linux the composer stacks over the open message, still open under it: told closed,
            // a hit's message would send the controller back to the search it came from.
            if !self.reading_beside() && self.reading().is_some_and(|reading| reading.is_open()) {
                now.push(SurfaceKind::Message);
            }
            now.push(SurfaceKind::Composer);
        } else if let Some(dialog) = self.visible_dialog() {
            let name = dialog.widget_name();
            if name == postio_widgets::source::DIALOG_NAME
                && !self.reading_beside()
                && self.reading().is_some_and(|reading| reading.is_open())
            {
                now.push(SurfaceKind::Message);
            }
            now.push(if name == crate::open::DIALOG_NAME {
                SurfaceKind::Message
            } else if name == crate::digest::DIALOG_NAME {
                SurfaceKind::Digest
            } else if name == crate::capture::DIALOG_NAME {
                SurfaceKind::Capture
            } else if name == crate::settings::DIALOG_NAME {
                SurfaceKind::Settings
            } else if name == KEY_MAP {
                SurfaceKind::KeyMap
            } else if name == postio_widgets::source::DIALOG_NAME {
                SurfaceKind::Source
            } else if name == crate::proposal::DIALOG_NAME {
                SurfaceKind::Proposal
            } else {
                SurfaceKind::Dialog
            });
        }
        now
    }

    pub(crate) fn sync_surfaces(&self) {
        let Some(pane) = self.pane() else {
            return;
        };
        let now = self.surfaces_now();
        let before = self.imp().surfaces.replace(now.clone());
        for kind in before.iter().rev().filter(|kind| !now.contains(kind)) {
            pane.feed().input(postio_focus::Input::SurfaceClosed(*kind));
        }
        for kind in now.iter().filter(|kind| !before.contains(kind)) {
            pane.feed().input(postio_focus::Input::SurfaceOpened(*kind));
        }
        let shown = self
            .reading()
            .filter(|reading| reading.is_open())
            .and_then(|reading| reading.shown());
        if self.imp().told_shown.replace(shown) != shown {
            pane.feed().input(postio_focus::Input::Shown(shown));
        }
    }

    pub(super) fn top_surface(&self) -> Option<SurfaceKind> {
        self.sync_surfaces();
        self.pane().and_then(|pane| pane.feed().top_surface())
    }

    pub(super) fn route(&self, command: CommandId) -> Route {
        self.pane()
            .map_or(Route::List, |pane| pane.feed().route(command))
    }

    /// The open message's More menu and find are said first: Back closes them before it closes the
    /// message.
    pub(crate) fn run_in_controller(&self, command: CommandId) {
        let Some(pane) = self.pane() else {
            return;
        };
        if self.top_surface() == Some(SurfaceKind::Message)
            && let Some(reading) = self.reading()
        {
            pane.feed().input(postio_focus::Input::ReaderState {
                more_open: reading.more_open(),
                finding: reading.reader().finding(),
            });
        }
        pane.feed().command(command);
    }

    pub(super) fn close_surface(&self, kind: SurfaceKind) {
        match kind {
            SurfaceKind::Message => {
                if let Some(reading) = self.reading() {
                    reading.close();
                }
            }
            SurfaceKind::KeyMap | SurfaceKind::Dialog => {
                if let Some(dialog) = self.visible_dialog() {
                    dialog.close();
                }
            }
            SurfaceKind::Proposal => self.show_proposal(None),
            SurfaceKind::Source => {
                if let Some(dialog) = self
                    .visible_dialog()
                    .filter(|dialog| dialog.widget_name() == postio_widgets::source::DIALOG_NAME)
                {
                    dialog.close();
                }
            }
            SurfaceKind::Settings => {
                if let Some(settings) = self.settings() {
                    settings.close();
                }
            }
            SurfaceKind::Capture => {
                if let Some(sheet) = self.capture() {
                    sheet.close();
                }
            }
            SurfaceKind::Bar => {
                if let Some(bar) = self.bar() {
                    bar.close();
                }
            }
            SurfaceKind::Picker => {
                if let Some(driven) = self.imp().driven_picker.borrow().as_ref() {
                    driven.close();
                }
                self.focus_list_soon();
            }
            SurfaceKind::Filtered => self.hide_filtered(),
            SurfaceKind::Contacts => self.show_mail(),
            SurfaceKind::Calendar | SurfaceKind::Today => self.show_mail(),
            SurfaceKind::ContactPopover => self.close_contact_popover(),
            SurfaceKind::Composer => {
                if let Some(compose) = self
                    .compose()
                    .filter(|compose| compose.composer().is_open())
                {
                    compose.composer().close();
                }
            }
            SurfaceKind::ThreadMenu => {
                if let Some(menu) = self.imp().thread_menu.borrow().as_ref() {
                    menu.close();
                }
            }
            SurfaceKind::Outline => {
                if let Some(outline) = self.imp().outline.borrow().as_ref() {
                    outline.close();
                }
            }
            _ => {}
        }
    }

    /// Of that message and not the one the cursor is on.
    pub(super) fn begin_answer(
        &self,
        kind: postio_focus::ComposerKind,
        message: Option<MessageId>,
    ) {
        use postio_focus::ComposerKind;
        let Some(compose) = self.compose() else {
            return;
        };
        self.imp().compose_message.set(message);
        // The controller put the composer on its stack itself: saying it opened again would begin a
        // second composition and forget the chooser and the bar it is about to draw.
        {
            let mut surfaces = self.imp().surfaces.borrow_mut();
            if !surfaces.contains(&SurfaceKind::Composer) {
                surfaces.push(SurfaceKind::Composer);
            }
        }
        compose.thread.clear();
        self.imp().replying_to.set(None);
        compose.dispatch(match kind {
            ComposerKind::ReplyAll => CommandId::ReplyAll,
            ComposerKind::Forward { .. } => CommandId::Forward,
            _ => CommandId::Reply,
        });
        self.note_replying_to(
            matches!(kind, ComposerKind::Reply | ComposerKind::ReplyAll)
                .then_some(message)
                .flatten(),
        );
    }

    pub(super) fn note_replying_to(&self, message: Option<MessageId>) {
        let Some(message) = message else {
            return;
        };
        let Some(client) = self.imp().client.borrow().clone() else {
            return;
        };
        let weak = self.downgrade();
        glib::spawn_future_local(async move {
            use postio_model::listing::MailStore as _;
            // POSTIO-GLIB-SAFE: client calls are oneshot receives.
            let Ok(rows) = client.message_rows(vec![message]).await else {
                return;
            };
            let Some(thread) = rows.into_iter().next().and_then(|row| row.thread) else {
                return;
            };
            // POSTIO-GLIB-SAFE: a client call is a oneshot receive.
            let Ok(Some(view)) = client.thread(thread).await else {
                return;
            };
            let Some(at) = view.members.iter().position(|member| member.id == message) else {
                return;
            };
            if let Some(window) = weak.upgrade() {
                window.imp().replying_to.set(Some(at as u32 + 1));
            }
        });
    }

    pub(super) fn show_newer(&self, ids: Option<&[MessageId]>) {
        let Some(compose) = self.compose() else {
            return;
        };
        let (Some(ids), Some(client)) = (ids, self.imp().client.borrow().clone()) else {
            compose.thread.show_newer(&[]);
            return;
        };
        let (ids, weak) = (ids.to_vec(), self.downgrade());
        glib::spawn_future_local(async move {
            use postio_model::listing::MailStore as _;
            // POSTIO-GLIB-SAFE: a client call is a oneshot receive.
            let Ok(rows) = client.message_rows(ids).await else {
                return;
            };
            let lines: Vec<(String, String)> = rows
                .iter()
                .map(|row| {
                    (
                        format!(
                            "{} \u{b7} {}",
                            row.from.as_ref().map_or("", |from| from.display()),
                            postio_ui::row::timestamp(
                                row.received_at,
                                (postio_ui::clock::now()).clone()
                            )
                        ),
                        row.preview.clone().unwrap_or_default(),
                    )
                })
                .collect();
            if let Some(compose) = weak.upgrade().and_then(|window| window.compose()) {
                compose.thread.show_newer(&lines);
            }
        });
    }

    pub(super) fn show_thread_menu(&self, view: &postio_ui::thread_outline::ThreadMenuView) {
        let Some(reading) = self.reading() else {
            return;
        };
        let menu = {
            let held = self.imp().thread_menu.borrow().clone();
            held.unwrap_or_else(|| {
                let menu = crate::thread_popovers::ThreadMenu::new(&reading.thread_button());
                menu.connect_pick(glib::clone!(
                    #[weak(rename_to = window)]
                    self,
                    move |id| {
                        if let Some(pane) = window.pane() {
                            pane.feed().input(postio_focus::Input::ThreadMenuPick(id));
                        }
                    }
                ));
                menu.connect_closed(glib::clone!(
                    #[weak(rename_to = window)]
                    self,
                    move || window.thread_surface_closed(SurfaceKind::ThreadMenu)
                ));
                self.imp().thread_menu.replace(Some(Rc::clone(&menu)));
                menu
            })
        };
        menu.show(view);
        self.imp()
            .surfaces
            .borrow_mut()
            .push(SurfaceKind::ThreadMenu);
    }

    pub(super) fn show_outline(&self, view: &postio_ui::thread_outline::OutlineView) {
        let (parent, rect): (gtk::Widget, Option<gdk::Rectangle>) =
            match self.reading().filter(|reading| reading.is_open()) {
                Some(reading) => (reading.thread_button().upcast(), None),
                None => match self.at_the_row() {
                    Some((anchor, rect)) => (anchor, Some(rect)),
                    None => return,
                },
            };
        let held = self.imp().outline.borrow().clone();
        let outline = match held {
            Some(held) if held.parent().as_ref() == Some(&parent) => held,
            stale => {
                if let Some(stale) = stale {
                    stale.discard();
                }
                let outline = crate::thread_popovers::OutlinePopover::new(&parent);
                outline.connect_input(glib::clone!(
                    #[weak(rename_to = window)]
                    self,
                    move |input| {
                        if let Some(pane) = window.pane() {
                            pane.feed().input(postio_focus::Input::Outline(input));
                        }
                    }
                ));
                outline.connect_closed(glib::clone!(
                    #[weak(rename_to = window)]
                    self,
                    move || window.thread_surface_closed(SurfaceKind::Outline)
                ));
                self.imp().outline.replace(Some(Rc::clone(&outline)));
                outline
            }
        };
        outline.point_at(rect.as_ref());
        let was_open = outline.is_open();
        outline.show(view);
        if !was_open {
            self.imp().surfaces.borrow_mut().push(SurfaceKind::Outline);
        }
    }

    pub(super) fn thread_surface_closed(&self, kind: SurfaceKind) {
        let known = {
            let mut surfaces = self.imp().surfaces.borrow_mut();
            let before = surfaces.len();
            surfaces.retain(|held| *held != kind);
            before != surfaces.len()
        };
        if known && let Some(pane) = self.pane() {
            pane.feed().input(postio_focus::Input::SurfaceClosed(kind));
        }
        // GTK hands the focus back to the button the popover hung from after this signal closes it:
        // the message takes it once the loop is idle, and again a beat later if the toolkit was
        // slower.
        if known && kind == SurfaceKind::Outline {
            for delay in [0u64, 60] {
                glib::timeout_add_local_once(
                    std::time::Duration::from_millis(delay),
                    glib::clone!(
                        #[weak(rename_to = window)]
                        self,
                        move || {
                            if let Some(reading) =
                                window.reading().filter(|reading| reading.is_open())
                            {
                                reading.focus_message();
                            }
                        }
                    ),
                );
            }
        }
    }

    pub(super) fn show_reader_verb(&self, verb: postio_focus::ReaderVerb) {
        use postio_focus::ReaderVerb;
        let Some(reading) = self.reading() else {
            return;
        };
        match verb {
            ReaderVerb::CloseMore => reading.close_more(),
            ReaderVerb::CloseFind => reading.reader().close_find(),
            ReaderVerb::FindInMessage => reading.reader().find_in_message(),
            ReaderVerb::FindNext => reading.reader().find_step(true),
            ReaderVerb::FindPrevious => reading.reader().find_step(false),
            ReaderVerb::NextMatch | ReaderVerb::PrevMatch => {
                let forward = matches!(verb, ReaderVerb::NextMatch);
                if !reading.reader().view().find_walk(forward) {
                    self.imp().match_from_end.set(!forward);
                    if let Some(pane) = self.pane() {
                        pane.feed()
                            .input(postio_focus::Input::MatchEdge { forward });
                    }
                }
            }
            ReaderVerb::SwitchTreatment => {
                reading.reader().switch_treatment();
            }
            ReaderVerb::ShowMore => reading.show_more(),
            _ => {}
        }
    }

    /// False too while a field is being typed in (the bar's, the dropdown's, a popover's), where
    /// one accent ring is the field's (#2081).
    pub(super) fn list_holds_keyboard(&self) -> bool {
        self.visible_dialog().is_none()
            && !self
                .compose()
                .is_some_and(|compose| compose.is_showing() || compose.composer().is_detached())
            && !self.is_typing()
    }

    pub(super) fn refresh_cursor_ring(&self) {
        if self.list_holds_keyboard() {
            self.remove_css_class(KEYBOARD_AWAY);
        } else {
            self.add_css_class(KEYBOARD_AWAY);
        }
    }

    /// The composer's showing settles a moment after the focus does, so the class is read again
    /// once the main loop is idle.
    pub(super) fn keep_cursor_ring_where_the_keyboard_is(&self) {
        let settle = |window: &Self| {
            window.refresh_cursor_ring();
            glib::idle_add_local_once(glib::clone!(
                #[weak]
                window,
                move || window.refresh_cursor_ring()
            ));
        };
        self.connect_focus_widget_notify(move |window| settle(window));
        self.connect_visible_dialog_notify(move |window| settle(window));
    }

    pub(super) fn is_typing(&self) -> bool {
        gtk::prelude::GtkWindowExt::focus(self).is_some_and(|focus| {
            focus.is::<gtk::Text>()
                || focus
                    .downcast_ref::<gtk::TextView>()
                    .is_some_and(gtk::prelude::TextViewExt::is_editable)
        }) || self.composer_body_has_keyboard()
    }

    /// Settings' account list is the one context only this window can see.
    pub fn key_context(&self) -> KeyContext {
        self.sync_surfaces();
        let context = self
            .pane()
            .map_or(KeyContext::List, |pane| pane.feed().key_context());
        if context != KeyContext::Composer && self.settings_on_an_account() {
            return KeyContext::Accounts;
        }
        if context == KeyContext::Composer
            && self
                .compose()
                .is_some_and(|compose| compose.thread.chooser_has_focus())
        {
            return KeyContext::ForwardChooser;
        }
        context
    }

    pub(super) fn capture_key(&self, outcome: Outcome) -> glib::Propagation {
        match outcome {
            Outcome::Command(id) => match (id.parse::<CommandId>(), self.capture()) {
                (Ok(id), Some(sheet)) => {
                    sheet.run(id);
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            },
            Outcome::Pending(_) => glib::Propagation::Stop,
            Outcome::Unhandled => glib::Propagation::Proceed,
        }
    }

    pub fn capture(&self) -> Option<Rc<crate::capture::CaptureSheet>> {
        self.imp().capture.borrow().clone()
    }

    pub(super) fn open_capture(&self, mode: crate::capture::Mode) {
        let imp = self.imp();
        if imp.focus_config.borrow().vault.is_none() {
            imp.toast.show_notice(crate::capture::NO_VAULT);
            self.follow_toast();
            return;
        }
        let (Some(client), Some(source)) = (imp.client.borrow().clone(), self.capture_source())
        else {
            return;
        };
        let sheet = imp.capture.borrow().clone();
        let sheet = sheet.unwrap_or_else(|| {
            let sheet = crate::capture::CaptureSheet::new(client, &self.keymap());
            sheet.connect_written(glib::clone!(
                #[weak(rename_to = window)]
                self,
                move |said| {
                    window.imp().toast.show_notice(&said);
                    window.follow_toast();
                }
            ));
            sheet.dialog().connect_closed(glib::clone!(
                #[weak(rename_to = window)]
                self,
                move |_| window.sync_surfaces()
            ));
            imp.capture.replace(Some(Rc::clone(&sheet)));
            sheet
        });
        sheet.open(self, source, mode);
        self.sync_surfaces();
        crate::a11y::teach_shortcuts(sheet.dialog());
        crate::motion::keep_to_budget(sheet.dialog());
    }

    pub(super) fn capture_source(&self) -> Option<postio_ui::capture::Source> {
        let message = self.aimed_message()?;
        let title = self
            .reading()
            .map(|reading| reading.title())
            .unwrap_or_default();
        postio_ui::capture::source(
            message,
            self.cursor_row().as_ref(),
            &title,
            (postio_ui::clock::now()).clone(),
        )
    }

    pub(super) fn scroll_reading(&self, key: gdk::Key, state: gdk::ModifierType) -> bool {
        let Some(reading) = self.reading() else {
            return false;
        };
        let reader = reading.reader();
        let plain = !state.intersects(
            gdk::ModifierType::CONTROL_MASK
                | gdk::ModifierType::ALT_MASK
                | gdk::ModifierType::SUPER_MASK,
        );
        let shift = state.contains(gdk::ModifierType::SHIFT_MASK);
        match key {
            gdk::Key::Down if plain && !shift => reader.scroll_lines(1),
            gdk::Key::Up if plain && !shift => reader.scroll_lines(-1),
            gdk::Key::Page_Down if plain => reader.page_down(),
            gdk::Key::Page_Up if plain => reader.page_up(),
            gdk::Key::space if plain && !shift => reader.page_down(),
            gdk::Key::space if plain => reader.page_up(),
            gdk::Key::Home if plain && !shift => reader.scroll_to_edge(false),
            gdk::Key::End if plain && !shift => reader.scroll_to_edge(true),
            _ => return false,
        }
        true
    }

    pub(super) fn reading_key(&self, outcome: Outcome) -> glib::Propagation {
        let Outcome::Command(id) = outcome else {
            return match outcome {
                Outcome::Pending(_) => glib::Propagation::Stop,
                _ => glib::Propagation::Proceed,
            };
        };
        let Some(reading) = self.reading() else {
            return glib::Propagation::Proceed;
        };
        match id.parse::<CommandId>() {
            Ok(id @ CommandId::OpenMessage)
                if !reading.thread_summary_said().is_empty() || reading.offer_said().is_some() =>
            {
                self.run_in_controller(id);
            }
            // Back, find, More, the treatment, the source and the thread's steps are the
            // controller's. A message the window showed itself
            // is no list row of the controller's, so the cursor's row is asked for after.
            Ok(
                id @ (CommandId::NextMessage
                | CommandId::PrevMessage
                | CommandId::FirstMessage
                | CommandId::LastMessage),
            ) => {
                self.cursor_command(id);
                if self
                    .pane()
                    .is_some_and(|pane| pane.feed().reading().is_none())
                {
                    self.open_message();
                }
            }

            Ok(
                id @ (CommandId::ZoomIn
                | CommandId::ZoomOut
                | CommandId::ZoomReset
                | CommandId::ShowImages
                | CommandId::AlwaysShowImages
                | CommandId::Unsubscribe),
            ) => self.act(id),
            Ok(CommandId::DismissMarker) => self.dismiss_marker(),
            Ok(CommandId::DismissWarning) => {
                let _ = self
                    .reading()
                    .is_some_and(|reading| reading.dismiss_warning());
            }
            Ok(CommandId::ToggleReadingPane) => self.toggle_reading_pane(),
            Ok(CommandId::OpenMessage) if self.offered_on_open_draft(CommandId::OpenMessage) => {
                self.act(CommandId::OpenMessage);
            }
            Ok(CommandId::OpenMessage) if reading.in_pane() => self.open_message(),
            Ok(CommandId::OpenAttachmentOrLink) => self.offer_choices(None),
            Ok(id @ (CommandId::CancelSend | CommandId::RetrySend | CommandId::MarkSent)) => {
                self.act(id);
            }
            // The read clock stops: a message kept unread stays unread while it is open.
            Ok(CommandId::ToggleRead) => {
                reading.cancel_dwell();
                self.act(CommandId::ToggleRead);
            }
            Ok(
                id @ (CommandId::Reply
                | CommandId::ReplyAll
                | CommandId::Forward
                | CommandId::Compose
                | CommandId::AcceptInvite
                | CommandId::DeclineInvite
                | CommandId::TentativeInvite),
            ) => self.act(id),
            // The message on screen going away is the controller's: it aims at the message alone
            // and steps on to the row that takes its place once the list lets it go.
            Ok(
                id @ (CommandId::AddLabel
                | CommandId::Move
                | CommandId::Snooze
                | CommandId::RemindIfNoReply
                | CommandId::CaptureTask
                | CommandId::CaptureNote
                | CommandId::Undo),
            ) => self.act(id),
            _ => return glib::Propagation::Proceed,
        }
        glib::Propagation::Stop
    }

    pub(crate) fn composer_body_has_keyboard(&self) -> bool {
        self.compose().is_some_and(|compose| {
            compose.composer().focused_field() == Some(postio_widgets::composer::Field::Body)
        })
    }

    pub fn command_in(
        &self,
        key: gdk::Key,
        state: gdk::ModifierType,
        context: KeyContext,
        typing: bool,
    ) -> Option<CommandId> {
        let chord = postio_widgets::keys::chord(key, state)?;
        let mut resolver = self.imp().resolver.borrow_mut();
        match resolver
            .as_mut()?
            .press(&chord, context, typing, postio_ui::clock::instant())
        {
            Outcome::Command(id) => id.parse::<CommandId>().ok(),
            _ => None,
        }
    }
}
