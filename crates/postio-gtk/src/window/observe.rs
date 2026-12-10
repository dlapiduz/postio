//! Read-only UI observation snapshot for storyboards and verification.

use super::*;

impl FocusWindow {
    /// Reads only: no store, no command, no focus change, and builds no surface not already there.
    /// Every field comes off what is on screen, not what a surface was told.
    /// `rows.first_visible`, `reading.focused` and `back_depth` are unobserved and left empty, so a
    /// check reads "not applicable".
    pub fn observe(&self) -> postio_ui::observe::Observation {
        use postio_ui::observe::{
            Banner, Composer as ComposerState, Cursor, Keyboard, Notice, Observation, Overlay,
            OverlayState, Reading, Region, Rows, Scroll, Selection as SelectionCount, View,
            Window as WindowState,
        };
        use postio_widgets::storyboard::{deliver, reach};

        let toplevel: &gtk::Window = self.upcast_ref();
        // A composition in a window of its own holds the keyboard there: the widget a key reaches
        // is that window's focus.
        let detached = self
            .compose()
            .and_then(|compose| compose.composer().detached_window())
            .filter(|host| host.is_visible());
        let target = match detached.as_ref() {
            Some(host) => deliver::keyboard_target(host.upcast_ref()),
            None => deliver::keyboard_target(toplevel),
        };
        let focus = gtk::prelude::GtkWindowExt::focus(self);
        let within = |pane: &gtk::Widget| {
            focus
                .as_ref()
                .is_some_and(|widget| widget == pane || widget.is_ancestor(pane))
        };
        let dialog = deliver::presented_dialog(toplevel);
        let dialog_named = |name: &str| dialog.as_ref().is_some_and(|d| d.widget_name() == name);

        let bar = self.bar().filter(|bar| bar.is_open());
        let places = self.places().filter(|places| places.is_open());
        let picker = self.open_picker();
        let menu = self.row_menu().filter(|menu| menu.is_open());
        let key_map = self.key_map();
        let rule = self.rule_dialog().filter(|rule| rule.dialog().is_mapped());
        let reading = self.reading().filter(|reading| reading.is_open());
        let digest = self.digest();
        let compose_open = self.compose().is_some_and(|compose| compose.is_showing());
        let composition_detached = self
            .compose()
            .is_some_and(|compose| compose.composer().is_detached());
        let sign_in = self.add_account_dialog().is_some();
        let settings = self.settings_dialog().is_some();
        let small_dialog = [
            postio_widgets::source::DIALOG_NAME,
            crate::chooser::DIALOG_NAME,
            CONFIRM_DIALOG,
        ]
        .into_iter()
        .find(|name| dialog_named(name));
        let reading_here = self.visible_dialog().is_none() && self.reading_beside();
        let merging = self
            .contacts()
            .is_some_and(|view| view.merge_has_keyboard(focus.as_ref()));

        let region = if menu.is_some() {
            Region::Menu
        } else if picker.is_some() || places.is_some() {
            Region::Picker
        } else if settings {
            Region::Settings
        } else if key_map.is_some()
            || rule.is_some()
            || small_dialog.is_some()
            || dialog_named(crate::capture::DIALOG_NAME)
            || sign_in
            || merging
        {
            Region::Dialog
        } else if compose_open || composition_detached {
            Region::Composer
        } else if dialog_named(crate::open::DIALOG_NAME) || reading_here {
            Region::Reader
        } else if digest.is_some() {
            Region::Dialog
        } else if bar
            .as_ref()
            .is_some_and(|bar| within(&bar.widget().clone().upcast()))
        {
            Region::Search
        } else if let Some(calendar) = self.calendar().or_else(|| {
            self.calendar_window_agenda().filter(|_| {
                self.pane().is_some_and(|pane| {
                    pane.feed().focused_window() == postio_focus::Window::Calendar
                })
            })
        }) {
            if calendar.open_event().is_some() {
                Region::Dialog
            } else {
                Region::Calendar
            }
        } else if self.results().is_some() && self.key_context() == KeyContext::Results {
            Region::Results
        } else if focus.is_none() {
            // Focus leaves the keyboard on the window itself when nothing is focused (a closed bar
            // hands focus back to nothing: `Bar::close`).
            Region::List
        } else if focus.as_ref().is_some_and(|widget| {
            std::iter::successors(Some(widget.clone()), |widget| widget.parent())
                .any(|widget| widget.type_().name() == "AdwToastWidget")
        }) {
            Region::Other
        } else if self
            .pane()
            .is_some_and(|pane| within(pane.widget().upcast_ref()))
        {
            Region::List
        } else if dialog.is_none()
            && !self.is_typing()
            && self.key_context() == KeyContext::List
            && self.unavailable_reason().is_none()
        {
            // A control in the top bar or foot strip holds focus, but the window's controller takes
            // every key first (capture phase).
            Region::List
        } else {
            Region::Other
        };

        let field = match region {
            Region::Search | Region::Picker => Some("query".to_owned()),
            Region::Composer => self
                .compose()
                .and_then(|compose| compose.composer().focused_field())
                .map(|field| {
                    use postio_widgets::composer::Field;
                    match field {
                        Field::To => "to",
                        Field::Cc => "cc",
                        Field::Bcc => "bcc",
                        Field::Subject => "subject",
                        Field::Body => "body",
                    }
                    .to_owned()
                }),
            _ => None,
        };

        let mut path = Vec::new();
        let mut node = Some(target.clone());
        while let Some(widget) = node {
            path.push(widget.type_().name().to_string());
            node = widget.parent();
        }
        path.reverse();

        let pane = self.pane();
        let at = pane
            .as_ref()
            .map(|pane| pane.cursor().selected())
            .filter(|at| *at != gtk::INVALID_LIST_POSITION);
        let row = self.cursor_row();
        let count = pane.as_ref().map(|pane| pane.feed().shown().n_items());
        let row_count = pane.as_ref().map(|pane| pane.feed().list().n_items());
        let selected = match self.selection() {
            _ if let Some(view) = self.filtered() => view.selected().len() as u32,
            Selection::These(ids) => ids.len() as u32,
            Selection::Everything { except } => {
                row_count.unwrap_or(0).saturating_sub(except.len() as u32)
            }
        };

        let overlay = if key_map.is_some() {
            OverlayState {
                kind: Overlay::Keymap,
                mode: None,
            }
        } else if rule.is_some() {
            OverlayState {
                kind: Overlay::Dialog,
                mode: Some("rule".to_owned()),
            }
        } else if settings {
            OverlayState {
                kind: Overlay::Dialog,
                mode: Some("settings".to_owned()),
            }
        } else if merging {
            OverlayState {
                kind: Overlay::Dialog,
                mode: Some("merge".to_owned()),
            }
        } else if let Some(name) = small_dialog {
            OverlayState {
                kind: Overlay::Dialog,
                mode: Some(name.trim_start_matches("focus-").to_owned()),
            }
        } else if menu.is_some() {
            OverlayState {
                kind: Overlay::Menu,
                mode: None,
            }
        } else if picker.is_some() {
            OverlayState {
                kind: Overlay::Picker,
                mode: None,
            }
        } else if places.is_some() {
            OverlayState {
                kind: Overlay::Picker,
                mode: Some("places".to_owned()),
            }
        } else if bar.is_some() {
            OverlayState {
                kind: Overlay::Finder,
                mode: None,
            }
        } else {
            OverlayState {
                kind: Overlay::None,
                mode: None,
            }
        };

        let imp = self.imp();
        // A toast whose overlay is not on screen is not a notice anyone can read.
        let notice = if imp.toast.host().is_some_and(|host| host.is_mapped()) {
            Notice {
                text: self.toast_showing(),
                tone: imp.toast.tone(),
                undo: imp.toast.offers_undo(),
            }
        } else {
            Notice {
                text: None,
                tone: None,
                undo: false,
            }
        };

        let locked = self.unavailable_reason().is_some();
        let view = if locked {
            View::Locked
        } else if settings {
            View::Settings
        } else if compose_open {
            View::Composer
        } else if sign_in {
            View::FirstRun
        } else if reading.is_some() {
            View::Reader
        } else if digest.is_some() {
            View::Digest
        } else if self.filtered().is_some() {
            View::Filtered
        } else if bar.is_some() {
            View::Search
        } else if self.today().is_some() {
            View::Today
        } else if self.calendar().is_some() {
            View::Calendar
        } else {
            View::List
        };

        let scroll = reading
            .as_ref()
            .filter(|_| view == View::Reader)
            .and_then(|reading| reading.reader().view().scroll_extent())
            .map(|(offset, max)| Scroll {
                offset: offset.max(0.0) as u32,
                max: max as u32,
            });

        let mut app = std::collections::BTreeMap::new();
        if let Some(dialog) = self.source() {
            app.insert(
                "focus.source.tab".to_owned(),
                serde_json::Value::String(dialog.tab().id().to_owned()),
            );
        }
        app.insert(
            "focus.sync".to_owned(),
            serde_json::Value::String(self.sync_said()),
        );
        app.insert(
            "focus.skeleton".to_owned(),
            serde_json::Value::Bool(self.skeleton_showing()),
        );
        app.insert(
            "focus.close_button".to_owned(),
            serde_json::Value::Bool(self.close_button_showing()),
        );
        let bulk = imp.bulk.borrow().as_ref().and_then(|bulk| bulk.summary());
        // The cursor's ring is drawn from the cursor, so only these say whether the keyboard and
        // what a person sees are the same row.
        if let Some(widget) = focus.as_ref()
            && let Some(pane) = self.pane()
            && widget.is_ancestor(pane.view())
        {
            let row = widget
                .first_child()
                .and_downcast::<crate::list::row::RowWidget>()
                .or_else(|| {
                    widget
                        .ancestor(crate::list::row::RowWidget::static_type())
                        .and_downcast::<crate::list::row::RowWidget>()
                })
                .and_then(|row| row.item());
            if let Some(row) = row {
                app.insert(
                    "focus.keyboard.row".to_owned(),
                    serde_json::json!(row.id().get().to_string()),
                );
            }
        }
        if let Some(position) = self.contacts().and_then(|view| view.merge_position()) {
            app.insert(
                "focus.contacts.merge".to_owned(),
                serde_json::json!(position),
            );
        }
        if let Some(view) = self.contacts().filter(|view| view.merge_open()) {
            app.insert(
                "focus.contacts.merge_ring".to_owned(),
                serde_json::json!(if view.merge_has_keyboard(focus.as_ref()) {
                    "accent"
                } else {
                    "quiet"
                }),
            );
            app.insert(
                "focus.contacts.merge_group".to_owned(),
                serde_json::json!(view.merge_names().join(" | ")),
            );
            app.insert(
                "focus.contacts.merge_keys".to_owned(),
                serde_json::json!(view.merge_foot_keys().join(" | ")),
            );
        }
        if let Some(pane) = self.pane() {
            app.insert(
                "focus.list.scroll".to_owned(),
                serde_json::json!(pane.widget().vadjustment().value().round() as i64),
            );
        }
        app.insert(
            "focus.keyboard.on_control".to_owned(),
            serde_json::json!(focus.as_ref().is_some_and(|widget| {
                widget.is::<gtk::Button>()
                    || widget.ancestor(gtk::Button::static_type()).is_some()
                    || widget.is::<gtk::CheckButton>()
                    || widget.is::<gtk::Switch>()
            })),
        );
        app.insert(
            "focus.cursor.ring".to_owned(),
            serde_json::json!(if self.has_css_class(KEYBOARD_AWAY) {
                "quiet"
            } else {
                "accent"
            }),
        );
        if let Some(reading) = reading.as_ref()
            && view == View::Reader
        {
            app.insert(
                "focus.keyboard.in_message".to_owned(),
                serde_json::json!(reading.message_has(&target)),
            );
        }
        if let Some(reading) = reading.as_ref()
            && view == View::Reader
        {
            app.insert(
                "focus.reading.position".to_owned(),
                serde_json::json!(reading.subtitle()),
            );
        }
        if let Some(reading) = reading.as_ref()
            && view == View::Reader
        {
            let body = if reading.reader().absent().is_some() {
                "absent".to_owned()
            } else {
                reading.body_text().trim().to_owned()
            };
            app.insert("focus.reading.body".to_owned(), serde_json::json!(body));
            let earlier = reading.reader().below_said();
            if !earlier.is_empty() {
                app.insert(
                    "focus.reading.earlier".to_owned(),
                    serde_json::json!("shown"),
                );
                app.insert(
                    "focus.reading.earlier_lines".to_owned(),
                    serde_json::json!(earlier),
                );
            }
            if !self.choices_shown().is_empty()
                && self
                    .imp()
                    .focus_config
                    .borrow()
                    .model_for(postio_config::model::ModelFeature::AttachmentSummary)
                    .is_some()
            {
                app.insert(
                    "focus.chooser.summaries".to_owned(),
                    serde_json::json!("offered"),
                );
            }
            if self.imp().focus_config.borrow().describes_images()
                && !self.choices_shown().is_empty()
                && self.imp().choices.borrow().iter().any(|choice| {
                    matches!(choice, crate::chooser::Choice::Part { picture: true, .. })
                })
            {
                app.insert(
                    "focus.chooser.describe".to_owned(),
                    serde_json::json!("offered"),
                );
            }
            if let Some(mark) = reading.mark_shown() {
                app.insert("focus.reading.mark".to_owned(), serde_json::json!(mark));
            }
        }
        if let Some(reading) = reading.as_ref()
            && let Some(item) = reading.more_item_with_focus()
        {
            app.insert("focus.keyboard.item".to_owned(), serde_json::json!(item));
        }
        if let Some(digest) = digest.as_ref() {
            app.insert(
                "focus.digest.reference".to_owned(),
                serde_json::json!(digest.focused_reference()),
            );
        }
        let empty = self
            .imp()
            .list_or_empty
            .borrow()
            .as_ref()
            .filter(|stack| stack.visible_child_name().as_deref() == Some(EMPTY))
            .and(imp.empty.borrow().as_ref())
            .map(|page| page.heading());
        app.insert("focus.empty.heading".to_owned(), serde_json::json!(empty));
        let popped = self.calendar_window_agenda();
        let focused = match self.pane().map(|pane| pane.feed().focused_window()) {
            Some(postio_focus::Window::Calendar) if popped.is_some() => "calendar",
            Some(postio_focus::Window::Composer) if imp.composer_popped.get() => "composer",
            _ => "main",
        };
        app.insert(
            "focus.window.focused".to_owned(),
            serde_json::json!(focused),
        );
        if let Some(calendar) = self.calendar().or_else(|| popped.clone()) {
            let grid = calendar.grid();
            app.insert(
                "focus.calendar.view".to_owned(),
                serde_json::json!(
                    grid.view_said()
                        .map_or("agenda", |view| view.label())
                        .to_lowercase()
                ),
            );
            app.insert(
                "focus.calendar.anchor".to_owned(),
                serde_json::json!(grid.anchor_said()),
            );
            app.insert(
                "focus.calendar.popover".to_owned(),
                serde_json::json!(
                    grid.popover_said()
                        .map(|_| "day")
                        .or(grid.invitation_said().map(|_| "invitation"))
                        .or(grid.calendars_popover_said().map(|_| "calendars"))
                ),
            );
            app.insert(
                "focus.calendar.invitation".to_owned(),
                serde_json::json!(grid.invitation_said()),
            );
            app.insert(
                "focus.calendar.panel".to_owned(),
                serde_json::json!(grid.panel_said()),
            );
            app.insert(
                "focus.calendar.conflict".to_owned(),
                serde_json::json!(
                    grid.conflict_said()
                        .and_then(|said| said.into_iter().next())
                ),
            );
            app.insert(
                "focus.calendar.calendars".to_owned(),
                serde_json::json!(grid.calendars_said()),
            );
            app.insert(
                "focus.calendar.window".to_owned(),
                serde_json::json!(if popped.is_some() { "own" } else { "main" }),
            );
            app.insert(
                "focus.calendar.open".to_owned(),
                serde_json::json!(calendar.open_event().is_some()),
            );
            let quick = calendar.quick();
            if quick.is_open() {
                app.insert(
                    "focus.calendar.quick".to_owned(),
                    serde_json::json!(quick.entry().text().to_string()),
                );
                for (label, value) in quick.rows_said() {
                    app.insert(
                        format!("focus.calendar.quick.{}", label.to_lowercase()),
                        serde_json::json!(value),
                    );
                }
            }
            let editor = calendar.editor().shown();
            app.insert(
                "focus.calendar.editor".to_owned(),
                serde_json::json!(editor.as_ref().map(|editor| editor.heading.clone())),
            );
            app.insert(
                "focus.calendar.banner".to_owned(),
                serde_json::json!(calendar.open_event().and_then(|open| open.banner)),
            );
            if let Some(editor) = editor {
                app.insert(
                    "focus.calendar.editor.guests".to_owned(),
                    serde_json::json!(editor.guests.as_ref().map(|guests| guests.on)),
                );
                app.insert(
                    "focus.calendar.editor.when".to_owned(),
                    serde_json::json!(editor.when.unwrap_or_else(|why| why)),
                );
            }
            let accounts = calendar.accounts().shown();
            app.insert(
                "focus.calendar.accounts".to_owned(),
                serde_json::json!(
                    accounts
                        .as_ref()
                        .and_then(|view| view.rows.get(view.selected).map(|row| row.title.clone()))
                ),
            );
            if let Some(ringed) = grid.ringed_said() {
                app.insert(
                    "focus.calendar.cursor".to_owned(),
                    serde_json::json!(ringed),
                );
            }
        }
        if let Some(chrome) = self.chrome() {
            app.insert(
                "focus.section".to_owned(),
                serde_json::json!(chrome.section_said().to_lowercase()),
            );
        }
        if let Some(chrome) = self.chrome() {
            app.insert(
                "focus.strip.counts".to_owned(),
                serde_json::json!(chrome.counts_said()),
            );
            app.insert(
                "focus.strip.has_action_shown".to_owned(),
                serde_json::json!(chrome.has_action_shown()),
            );
        }
        if let Some(compose) = self.compose()
            && let composer = compose.composer()
            && composer.is_open()
        {
            app.insert(
                "focus.composer.holds_keyboard".to_owned(),
                serde_json::json!(detached.as_ref().is_none_or(|host| {
                    gtk::prelude::GtkWindowExt::focus(host)
                        .is_some_and(|focus| focus.is_ancestor(composer))
                })),
            );
            app.insert(
                "focus.composer.quoted".to_owned(),
                serde_json::json!(composer.draft().body.text.is_some()),
            );
            app.insert(
                "focus.composer.own_text".to_owned(),
                serde_json::json!(postio_body::own_text(&composer.draft().body)),
            );
            app.insert(
                "focus.composer.quote_notice".to_owned(),
                serde_json::json!(composer.quote_fold_notice()),
            );
            app.insert(
                "focus.composer.subtitle".to_owned(),
                serde_json::json!(compose.subtitle_text()),
            );
            app.insert(
                "focus.composer.reads_as".to_owned(),
                serde_json::json!(composer.body_reads_as()),
            );
            app.insert(
                "focus.composer.toolbar_caps".to_owned(),
                serde_json::json!(composer.toolbar_caps().join(" ")),
            );
            app.insert(
                "focus.composer.marks".to_owned(),
                serde_json::json!(composer.marks_lit().join(" ")),
            );
            // Which view the body is in (spec 014 US7), what the Markdown
            // view holds without its quote lines, and the status line the
            // composer speaks on.
            let source = composer.source_text();
            app.insert(
                "focus.composer.view".to_owned(),
                serde_json::json!(if source.is_some() { "markdown" } else { "rich" }),
            );
            app.insert(
                "focus.composer.source".to_owned(),
                serde_json::json!(source.map(|text| postio_ui::editor::source::markdown_of(&text))),
            );
            app.insert(
                "focus.composer.status".to_owned(),
                serde_json::json!(composer.status()),
            );
            app.insert(
                "focus.composer.not_attached".to_owned(),
                serde_json::json!(composer.not_attached()),
            );
            if let Some(compose) = self.compose() {
                app.insert(
                    "focus.composer.kind".to_owned(),
                    serde_json::json!(
                        compose
                            .subtitle_text()
                            .split(" \u{b7} ")
                            .next()
                            .unwrap_or_default()
                    ),
                );
            }
            app.insert(
                "focus.composer.image_rows".to_owned(),
                serde_json::json!(
                    composer
                        .remote_row_notes()
                        .into_iter()
                        .chain(composer.attachment_notes())
                        .collect::<Vec<_>>()
                        .join(" | ")
                ),
            );
            app.insert(
                "focus.composer.pictures".to_owned(),
                serde_json::json!(composer.pictures_drawn().join(" ")),
            );
            app.insert(
                "focus.composer.attachments".to_owned(),
                serde_json::json!(
                    composer
                        .draft()
                        .attachments
                        .iter()
                        .filter_map(|attachment| attachment.filename.clone())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            );
            if let Some(drawn) = self
                .compose_dialog()
                .and_then(|dialog| dialog.child())
                .and_then(|content| content.compute_bounds(self))
            {
                app.insert(
                    "focus.composer.frame".to_owned(),
                    serde_json::json!(postio_ui::focus_dialog::frame_said(
                        (self.width(), self.height()),
                        (drawn.x(), drawn.y(), drawn.width(), drawn.height()),
                    )),
                );
            }
        }
        if let Some(open) = self.imp().proposal.borrow().as_ref() {
            app.insert(
                "focus.proposal.count".to_owned(),
                serde_json::json!(open.headline()),
            );
        }
        if let Some(waiting) = self.chrome().and_then(|chrome| chrome.proposals_said()) {
            app.insert("focus.proposals".to_owned(), serde_json::json!(waiting));
        }
        app.insert(
            "focus.bulk".to_owned(),
            serde_json::json!({ "shown": bulk.is_some(), "summary": bulk }),
        );
        if let Some(conversation) = row.as_ref().and_then(|row| row.as_conversation()) {
            app.insert(
                "focus.cursor.unread".to_owned(),
                serde_json::json!(conversation.summary.unread_count),
            );
        }
        if let Some(bar) = self.bar().filter(|bar| bar.is_open()) {
            app.insert(
                "focus.dropdown.pills".to_owned(),
                serde_json::json!(bar.dropdown_pills().join(" | ")),
            );
            app.insert(
                "focus.dropdown.rows".to_owned(),
                serde_json::json!(bar.dropdown_rows().join(" | ")),
            );
        }
        app.insert(
            "focus.brief.keys".to_owned(),
            serde_json::json!(self.imp().brief.keys_said()),
        );
        app.insert(
            "focus.brief.said".to_owned(),
            serde_json::json!(self.imp().brief.said().join(" | ")),
        );
        if let Some(today) = self.today() {
            app.insert(
                "focus.today.top".to_owned(),
                serde_json::json!(today.said().first().cloned().unwrap_or_default()),
            );
        }
        if let Some(reading) = reading.as_ref()
            && view == View::Reader
        {
            app.insert(
                "focus.reader.offer".to_owned(),
                serde_json::json!(reading.offer_said().unwrap_or_default()),
            );
            let (chip, chips) = reading.thread_bar_state();
            app.insert("focus.reading.chip".to_owned(), serde_json::json!(chip));
            app.insert("focus.reading.chips".to_owned(), serde_json::json!(chips));
            let said = reading.thread_summary_said();
            app.insert(
                "focus.summary.keys".to_owned(),
                serde_json::json!(reading.thread_summary_keys()),
            );
            app.insert(
                "focus.summary.first".to_owned(),
                serde_json::json!(said.first().cloned().unwrap_or_default()),
            );
            app.insert(
                "focus.summary.said".to_owned(),
                serde_json::json!(said.join(" | ")),
            );
            app.insert(
                "focus.reading.kicker".to_owned(),
                serde_json::json!(reading.thread_chip_said()),
            );
            app.insert(
                "focus.reading.match_banner".to_owned(),
                serde_json::json!(reading.match_banner_said()),
            );
            app.insert(
                "focus.reading.matched".to_owned(),
                serde_json::json!(
                    reading
                        .matched_chips()
                        .iter()
                        .map(|chip| (chip + 1).to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            );
            app.insert(
                "focus.reading.warned".to_owned(),
                serde_json::json!(reading.warned_said()),
            );
            app.insert(
                "focus.reading.new_reply".to_owned(),
                serde_json::json!(reading.new_reply_up()),
            );
            app.insert(
                "focus.reading.banner".to_owned(),
                serde_json::json!(reading.banner_said().is_some()),
            );
            app.insert(
                "focus.reading.reply_to".to_owned(),
                serde_json::json!(reading.reply_to_said()),
            );
            app.insert(
                "focus.reading.find_matches".to_owned(),
                serde_json::json!(reading.reader().view().find_state().1),
            );
        }
        if let Some(results) = self.results() {
            app.insert(
                "focus.results.children".to_owned(),
                serde_json::json!(results.child_count()),
            );
            app.insert(
                "focus.results.child".to_owned(),
                serde_json::json!(results.child_focus()),
            );
            app.insert(
                "focus.results.tab".to_owned(),
                serde_json::json!(results.tab_said()),
            );
            app.insert(
                "focus.results.count_line".to_owned(),
                serde_json::json!(results.count_line()),
            );
            app.insert(
                "focus.results.reason".to_owned(),
                serde_json::json!(results.top_reason()),
            );
        }
        if let Some(compose) = self.compose()
            && compose.is_showing()
        {
            let parts = &compose.thread;
            let draft = compose.composer().draft();
            app.insert(
                "focus.compose.older.open".to_owned(),
                serde_json::json!(parts.older_title().is_some()),
            );
            if let Some(title) = parts.older_title() {
                app.insert(
                    "focus.compose.older.title".to_owned(),
                    serde_json::json!(title),
                );
            }
            app.insert(
                "focus.compose.older.actions".to_owned(),
                serde_json::json!(parts.older_actions()),
            );
            app.insert(
                "focus.compose.suggestion".to_owned(),
                serde_json::json!(parts.suggestion()),
            );
            app.insert(
                "focus.compose.suggestion_title".to_owned(),
                serde_json::json!(parts.suggestion_title()),
            );
            app.insert(
                "focus.compose.newer.count".to_owned(),
                serde_json::json!(parts.newer_count()),
            );
            app.insert(
                "focus.compose.chooser.open".to_owned(),
                serde_json::json!(parts.chooser_open()),
            );
            app.insert(
                "focus.compose.chooser.focused".to_owned(),
                serde_json::json!(parts.chooser_has_focus()),
            );
            if parts.chooser_open() {
                app.insert(
                    "focus.compose.chooser.selected".to_owned(),
                    serde_json::json!(parts.chooser_selected()),
                );
                app.insert(
                    "focus.compose.chooser.cards".to_owned(),
                    serde_json::json!(parts.chooser_cards()),
                );
            }
            app.insert(
                "focus.compose.quoted_expanded".to_owned(),
                serde_json::json!(parts.quoted_expanded()),
            );
            let within_window = self
                .compose_dialog()
                .filter(|dialog| dialog.is_mapped())
                .and_then(|dialog| dialog.child())
                .and_then(|content| content.compute_bounds(self))
                .map(|drawn| {
                    drawn.y() >= 0.0 && drawn.y() + drawn.height() <= self.height() as f32
                });
            app.insert(
                "focus.compose.within_window".to_owned(),
                serde_json::json!(within_window),
            );
            app.insert(
                "focus.compose.replying_to".to_owned(),
                serde_json::json!(self.imp().replying_to.get()),
            );
            app.insert(
                "focus.compose.subject".to_owned(),
                serde_json::json!(draft.subject),
            );
            app.insert(
                "focus.compose.typed".to_owned(),
                serde_json::json!(draft.body.text.as_deref().map(typed_part)),
            );
            let eml = draft
                .attachments
                .iter()
                .filter(|file| {
                    file.filename
                        .as_deref()
                        .is_some_and(|name| name.ends_with(".eml"))
                })
                .count();
            app.insert(
                "focus.compose.forwarded.rows".to_owned(),
                serde_json::json!(parts.forwarded_rows()),
            );
            app.insert(
                "focus.compose.forwarded.eml".to_owned(),
                serde_json::json!(eml),
            );
            app.insert(
                "focus.compose.forwarded.messages".to_owned(),
                serde_json::json!(forwarded_count(&draft.subject)),
            );
        }
        let (menu, outline) = (
            self.imp().thread_menu.borrow().clone(),
            self.imp().outline.borrow().clone(),
        );
        if let Some(menu) = menu {
            app.insert(
                "focus.menu.open".to_owned(),
                serde_json::json!(menu.is_open()),
            );
            if menu.is_open() {
                app.insert(
                    "focus.menu.groups".to_owned(),
                    serde_json::json!(menu.groups_said()),
                );
                app.insert(
                    "focus.menu.keycaps".to_owned(),
                    serde_json::json!(menu.keycaps_said()),
                );
            }
        }
        if let Some(outline) = outline {
            app.insert(
                "focus.outline.open".to_owned(),
                serde_json::json!(outline.is_open()),
            );
            if outline.is_open() {
                app.insert(
                    "focus.outline.rows".to_owned(),
                    serde_json::json!(outline.row_count()),
                );
                app.insert(
                    "focus.outline.cursor".to_owned(),
                    serde_json::json!(outline.cursor()),
                );
                if let Some(ring) = outline.ringed() {
                    app.insert("focus.outline.ring".to_owned(), serde_json::json!(ring));
                }
                app.insert(
                    "focus.outline.filtering".to_owned(),
                    serde_json::json!(outline.filtering()),
                );
                app.insert(
                    "focus.outline.hint".to_owned(),
                    serde_json::json!(outline.hint()),
                );
            }
        }
        let footer = match (self.filtered(), self.results()) {
            (Some(view), _) => Some(view.scope_footer().clone()),
            (None, Some(results)) => results.window_footer(),
            (None, None) => self.imp().scope_footer.borrow().clone(),
        };
        if let Some(today) = self.today() {
            app.insert(
                "focus.footer.title".to_owned(),
                serde_json::json!(today.footer_title()),
            );
            app.insert(
                "focus.footer.labels".to_owned(),
                serde_json::json!(today.footer_labels()),
            );
        } else if let Some(footer) = footer.filter(|footer| footer.widget().is_visible()) {
            app.insert(
                "focus.footer.title".to_owned(),
                serde_json::json!(footer.title()),
            );
            app.insert(
                "focus.footer.labels".to_owned(),
                serde_json::json!(footer.labels()),
            );
            app.insert(
                "focus.footer.note".to_owned(),
                serde_json::json!(footer.note()),
            );
        }
        if let Some(reading) = self.reading().filter(|reading| reading.is_open()) {
            app.insert(
                "focus.reader.title".to_owned(),
                serde_json::json!(reading.title()),
            );
            app.insert(
                "focus.reader.place".to_owned(),
                serde_json::json!(reading.subtitle()),
            );
        }
        let child = self.cursor_child();
        if child.is_some() || row.is_some() {
            app.insert(
                "focus.cursor.kind".to_owned(),
                serde_json::json!(if child.is_some() { "child" } else { "row" }),
            );
        }
        if let Some(conversation) = row.as_ref().and_then(|row| row.as_conversation()) {
            let badge = conversation
                .summary
                .muted
                .map(postio_ui::thread_outline::muted_badge);
            app.insert("focus.row.muted".to_owned(), serde_json::json!(badge));
            app.insert(
                "focus.row.blocked".to_owned(),
                serde_json::json!(postio_ui::focus_row::blocked_badge(&conversation.summary)),
            );
            if conversation.summary.message_count > 1 {
                let me = pane
                    .as_ref()
                    .map(|pane| pane.identities())
                    .unwrap_or_default();
                let said = postio_ui::focus_row::ThreadRowView::new(
                    &conversation.summary,
                    &conversation.labels,
                    &me,
                    false,
                    (postio_ui::clock::now()).clone(),
                );
                app.insert(
                    "focus.row.participants".to_owned(),
                    serde_json::json!(said.participants),
                );
                app.insert(
                    "focus.row.line".to_owned(),
                    serde_json::json!(said.latest_line),
                );
            }
        }
        if let Some(child) = &child {
            app.insert("focus.cursor.tag".to_owned(), serde_json::json!(child.tag));
            app.insert(
                "focus.cursor.line".to_owned(),
                serde_json::json!(child.line),
            );
        }
        if let Some(bar) = &bar {
            // One key each, because a check names an app field by its whole key.
            let highlighted = bar.highlighted();
            let fields = [
                ("focus.bar.typed", serde_json::json!(bar.typed())),
                ("focus.bar.hints", serde_json::json!(bar.hints())),
                (
                    "focus.bar.messages",
                    serde_json::json!(bar.result_subjects().len()),
                ),
                (
                    "focus.bar.highlighted",
                    serde_json::json!(highlighted.as_ref().map(|(kind, _)| *kind)),
                ),
                (
                    "focus.bar.highlighted_text",
                    serde_json::json!(highlighted.map(|(_, text)| text)),
                ),
            ];
            for (key, value) in fields {
                app.insert(key.to_owned(), value);
            }
        }
        if let Some(settings) = self.settings().filter(|settings| settings.is_open()) {
            let panel = settings.panel();
            app.insert(
                "focus.settings.section".to_owned(),
                serde_json::json!(panel.current_section().label()),
            );
            if panel.current_section() == postio_ui::settings::Section::Filtering {
                let (typed, says) = panel.words_shown();
                app.insert("focus.settings.words".to_owned(), serde_json::json!(typed));
                app.insert(
                    "focus.settings.words_says".to_owned(),
                    serde_json::json!(says),
                );
            }
            app.insert(
                "focus.settings.model.filing".to_owned(),
                serde_json::json!(panel.model_filing()),
            );
            app.insert(
                "focus.settings.model.notice".to_owned(),
                serde_json::json!(panel.model_notice()),
            );
            app.insert(
                "focus.settings.listed".to_owned(),
                serde_json::json!(
                    panel
                        .listed_sections()
                        .into_iter()
                        .map(|section| section.label())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            );
        }
        if let Some(digest) = &digest {
            app.insert(
                "focus.digest_page".to_owned(),
                serde_json::Value::String(format!("{:?}", digest.showing()).to_lowercase()),
            );
        }

        Observation {
            window: if self.is_visible() {
                WindowState::Open
            } else {
                WindowState::Closed
            },
            view,
            scope: Some(self.place_name()).filter(|place| !place.is_empty()),
            keyboard: Keyboard {
                region,
                field,
                // With the composition in a window of its own, the keyboard is that window's.
                // `is_typing` stays the main window's.
                typing: match detached.as_ref() {
                    Some(_) => {
                        target.is::<gtk::Text>()
                            || target.is::<gtk::TextView>()
                            || self.composer_body_has_keyboard()
                    }
                    None => self.is_typing(),
                },
                reachable: reach::reachable(toplevel)
                    || (focus.is_none() && dialog.is_none() && self.is_visible()),
                widget: path.join("/"),
            },
            cursor: match self.filtered() {
                Some(view) => Cursor {
                    index: view.focused_position(),
                    id: view.focused().map(|id| id.get().to_string()),
                    subject: view.focused_subject(),
                },
                None => Cursor {
                    index: at,
                    id: row.as_ref().map(|row| row.id().get().to_string()),
                    subject: row.as_ref().and_then(|row| match row {
                        crate::list::FocusRow::Digest(digest) => Some(digest.rule.clone()),
                        other => other
                            .as_conversation()
                            .and_then(|row| row.summary.subject.clone()),
                    }),
                },
            },
            rows: Rows {
                first_visible: None,
                count,
            },
            selection: SelectionCount { count: selected },
            overlay,
            notice,
            banner: Banner {
                title: self.banner_showing().map(|(title, _, _)| title),
            },
            reading: Reading {
                id: reading
                    .as_ref()
                    .filter(|_| view == View::Reader)
                    .and_then(|reading| reading.shown())
                    .map(|id| id.get().to_string()),
                focused: None,
                scroll,
            },
            composer: ComposerState {
                open: compose_open || composition_detached,
                detached: composition_detached,
            },
            back_depth: None,
            app,
        }
    }
}

fn typed_part(body: &str) -> String {
    match body.find("\n\nOn ") {
        Some(at) => body[..at].to_owned(),
        None => body.trim_end().to_owned(),
    }
}

fn forwarded_count(subject: &str) -> Option<u32> {
    let open = subject.rfind('(')?;
    subject[open + 1..]
        .split_whitespace()
        .next()
        .and_then(|count| count.parse().ok())
}
