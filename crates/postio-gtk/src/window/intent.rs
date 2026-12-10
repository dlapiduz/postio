//! Controller intent application, toasts, and message translation on [`FocusWindow`].

use super::*;

impl FocusWindow {
    pub(super) fn translate(&self, message: MessageId) {
        let (Some(pane), Some(reading)) = (self.pane(), self.reading()) else {
            return;
        };
        let feed = pane.feed().clone();
        let client = feed.client();
        let target =
            postio_ui::translation::language_from_environment(|name| std::env::var(name).ok());
        glib::spawn_future_local(async move {
            // POSTIO-GLIB-SAFE: a client call is a oneshot receive (ADR 0041).
            match client.translate_message(message, target).await {
                Ok(Some(Ok(shown))) => reading.show_translation(message, &shown.text),
                _ => feed.stop_translating(message),
            }
        });
    }

    pub(super) fn show_intent(&self, intent: &postio_focus::Intent) {
        use postio_focus::Intent;
        match intent {
            Intent::Cursor { position, to_top } => self.show_cursor(*position, *to_top),
            Intent::Selection { selection, summary } => {
                self.show_selection(selection, summary.as_deref());
            }
            Intent::SingleHeading(heading) => {
                if let Some(pane) = self.pane() {
                    pane.feed().list().set_single_heading(heading.clone());
                }
            }
            Intent::ListToTop => {
                if let Some(pane) = self.pane() {
                    pane.to_top();
                }
            }
            Intent::Footer(footer) if self.filtered().is_some() => {
                if let Some(view) = self.filtered() {
                    view.show_scope(footer);
                }
            }
            // A window opened over the results: its footer is drawn in the
            // results' (#2193), since the list's is not on screen.
            Intent::Footer(footer) if self.results().is_some() => {
                if let Some(results) = self.results() {
                    results.show_scope(footer);
                }
            }
            Intent::Footer(footer) if self.today().is_some() => {
                if let Some(today) = self.today() {
                    today.show_scope(footer);
                }
            }
            Intent::Footer(footer) => {
                if let Some(bar) = self.imp().scope_footer.borrow().as_ref() {
                    bar.set(footer);
                }
            }
            Intent::ThreadBar(bar) => {
                if let Some(reading) = self.reading() {
                    reading.set_thread_bar(bar);
                }
            }
            Intent::Kicker(kicker) => {
                if let Some(reading) = self.reading() {
                    reading.set_kicker(kicker);
                }
            }
            Intent::CatchUp(view) => self.imp().brief.set(view.as_deref()),
            Intent::ThreadSummary(view) => {
                if let Some(reading) = self.reading() {
                    reading.set_thread_summary(view.as_deref());
                }
            }
            Intent::OlderBanner(banner) => {
                if let Some(reading) = self.reading() {
                    reading.set_older_banner(banner.as_ref());
                }
            }
            Intent::ReplyTo(text) => {
                if let Some(reading) = self.reading() {
                    reading.set_reply_to(text.as_deref());
                }
            }
            Intent::Offer(banner) => {
                if let Some(reading) = self.reading() {
                    reading.set_offer(banner.as_ref());
                }
            }
            Intent::NewReply(banner) => {
                if let Some(reading) = self.reading() {
                    reading.set_new_reply(banner.as_ref());
                }
            }
            Intent::ThreadMenu(view) => self.show_thread_menu(view),
            Intent::Outline(view) => self.show_outline(view),
            Intent::OutlineFocusFilter => {
                if let Some(outline) = self.imp().outline.borrow().as_ref() {
                    outline.focus_filter();
                }
            }
            Intent::TimesChanged => {
                if let Some(pane) = self.pane() {
                    pane.redraw_rows();
                }
                if let Some(reading) = self.reading() {
                    reading.redraw_times();
                }
            }
            Intent::Counts(_) => self.show_counts(),
            Intent::Empty(page) => self.show_empty(page.as_ref()),
            Intent::Skeleton(shown) => self.show_skeleton(*shown),
            Intent::Toast { text, kind } => self.show_toast(text, kind),
            Intent::Reader(verb) => self.show_reader_verb(*verb),
            Intent::OpenSource { message, .. } => self.view_source(*message),
            Intent::Source(verb) => self.source_verb(*verb),
            Intent::OpenMessage {
                message,
                index,
                total,
                host: postio_focus::Host::Own,
            } => self.show_message(*message, *index, *total),
            // `j` onto a digest's row with a message open leaves the message up; the digest's
            // window opens with Enter. The controller's own copy of the digest is dropped.
            Intent::Passage { message, quote } => {
                if let Some(reading) = self.reading_dialog() {
                    reading.show_passage(*message, quote.clone());
                }
            }
            Intent::OpenDigest { .. } => {
                if let Some(pane) = self.pane() {
                    pane.feed()
                        .input(postio_focus::Input::SurfaceClosed(SurfaceKind::Digest));
                }
            }
            Intent::Composer {
                kind: postio_focus::ComposerKind::Draft,
                message: Some(message),
            } => self.open_draft(*message),
            Intent::Composer {
                kind: postio_focus::ComposerKind::ThreadDraft { draft },
                message: None,
            } => self.open_thread_draft(*draft),
            Intent::Composer {
                kind:
                    kind @ (postio_focus::ComposerKind::Reply
                    | postio_focus::ComposerKind::ReplyAll
                    | postio_focus::ComposerKind::Forward { .. }),
                message,
            } => self.begin_answer(*kind, *message),
            Intent::ForwardChooser(view) => {
                if let Some(compose) = self.compose() {
                    compose.thread.show_chooser(view);
                }
            }
            Intent::OlderReply(bar) => {
                if let Some(compose) = self.compose() {
                    compose.thread.show_older(bar.as_deref());
                }
            }
            Intent::SuggestReplyWanted => {
                if let (Some(compose), Some(pane)) = (self.compose(), self.pane()) {
                    let draft = postio_body::own_text(&compose.composer().draft().body);
                    pane.feed()
                        .input(postio_focus::Input::SuggestReply { draft });
                }
            }
            Intent::TranslateReplyWanted => {
                if let (Some(compose), Some(pane)) = (self.compose(), self.pane()) {
                    let draft = postio_body::own_text(&compose.composer().draft().body);
                    pane.feed()
                        .input(postio_focus::Input::TranslateReply { draft });
                }
            }
            Intent::RewriteWanted(style) => {
                if let (Some(compose), Some(pane)) = (self.compose(), self.pane()) {
                    let (text, selection) = compose.composer().rewrite_source().unwrap_or_default();
                    pane.feed().input(postio_focus::Input::Rewrite {
                        style: *style,
                        text,
                        selection,
                    });
                }
            }
            Intent::Suggestion(suggested) => {
                if let Some(compose) = self.compose() {
                    compose.thread.show_suggestion(suggested.as_ref());
                }
            }
            Intent::InsertSuggestion(paragraphs, replacing) => {
                if let Some(compose) = self.compose() {
                    compose.composer().insert_suggestion(paragraphs, *replacing);
                }
            }
            Intent::NewerMessages(ids) => self.show_newer(ids.as_deref()),
            Intent::QuotedExpanded(expanded) => {
                if let Some(compose) = self.compose() {
                    compose.thread.set_quoted_expanded(*expanded);
                    compose.sync_forwarded(self.expand_quoted_cap().as_deref());
                }
            }
            Intent::ComposerDraftWanted(edit) => {
                if let (Some(compose), Some(pane)) = (self.compose(), self.pane()) {
                    pane.feed().input(postio_focus::Input::ComposerDraft(
                        *edit,
                        Box::new(compose.composer().draft()),
                    ));
                }
            }
            Intent::DraftNote(line) => {
                if let Some(compose) = self.compose() {
                    compose.composer().note_draft(line.as_deref());
                }
            }
            Intent::SubjectSuggested { text, source } => {
                if let Some(compose) = self.compose() {
                    compose.composer().suggest_subject(text, source);
                }
            }
            Intent::ComposerDraft(draft) => {
                if let Some(compose) = self.compose() {
                    let in_reply_to = draft.in_reply_to;
                    compose.composer().resume(draft.as_ref().clone());
                    compose.sync_forwarded(self.expand_quoted_cap().as_deref());
                    self.note_replying_to(in_reply_to);
                }
            }
            Intent::Translate { message } => self.translate(*message),
            Intent::TranslationCleared { message } => {
                if let Some(reading) = self.reading() {
                    reading.show_original(*message);
                }
            }
            Intent::CloseSurface(kind) => self.close_surface(*kind),
            Intent::OpenPicker(view) if crate::controller_picker::drives(view.kind) => {
                self.open_driven_picker(view);
            }
            Intent::PickerRows(view) if crate::controller_picker::drives(view.kind) => {
                if let Some(driven) = self.imp().driven_picker.borrow().as_ref() {
                    driven.show_rows(view);
                }
            }
            Intent::Contacts(view) => self.show_contacts(view),
            Intent::Calendar(view) if view.popped => {
                if let Some((_, agenda)) = self.imp().calendar_window.borrow().as_ref() {
                    agenda.show_frame(view);
                }
            }
            Intent::Calendar(view) => self.show_calendar(view),
            Intent::CalendarScreen(screen) => self.show_calendar_screen(screen),
            Intent::Today(screen) => self.show_today(screen),
            Intent::Section(section) => {
                self.imp()
                    .in_calendar
                    .set(*section == postio_focus::Section::Calendar);
                if let Some(chrome) = self.imp().chrome.borrow().as_ref() {
                    chrome.show_section(*section);
                }
            }
            Intent::CalendarWindow(open) => self.calendar_window(*open),
            Intent::ComposerWindow(open) => self.composer_window(*open),
            Intent::PresentWindow(postio_focus::Window::Calendar) => {
                if let Some((host, _)) = self.imp().calendar_window.borrow().as_ref() {
                    host.present();
                }
            }
            Intent::PresentWindow(postio_focus::Window::Composer) => {
                if let Some(host) = self
                    .compose()
                    .and_then(|compose| compose.composer().detached_window())
                {
                    host.present();
                }
            }
            Intent::PresentWindow(_) => self.present(),
            Intent::ContactsRows { .. } => {
                if let Some(view) = self.contacts() {
                    view.show_rows();
                }
            }
            Intent::ContactsCursor(index) => {
                if let Some(view) = self.contacts() {
                    view.show_cursor(*index);
                }
            }
            Intent::ContactsCard(card) => {
                if let Some(view) = self.contacts() {
                    view.show_card(card.as_deref().cloned());
                }
            }
            Intent::OpenBar { text, select, .. } => {
                if let Some(bar) = self.bar() {
                    bar.open_on(text, *select);
                }
            }
            Intent::BarLines(view) => {
                if let Some(bar) = self.bar() {
                    bar.show(view);
                }
            }
            Intent::Dropdown(view) => {
                if let Some(bar) = self.bar() {
                    bar.show_dropdown(view);
                }
            }
            Intent::ShowResults(view) => self.show_results(view),
            Intent::ResultsPage { first, count } => {
                if let Some(results) = self.results() {
                    results.rows_changed(*first, *count);
                }
            }
            Intent::ResultsCursor(position) => {
                if let Some(results) = self.results() {
                    results.show_cursor(*position);
                }
            }
            Intent::ResultSplice(splice) => {
                if let Some(results) = self.results() {
                    results.show_splice(splice.as_deref());
                }
            }
            Intent::ResultChildFocus(child) => {
                if let Some(results) = self.results() {
                    results.show_child_focus(*child);
                }
            }
            Intent::MatchBanner(banner) => {
                if let Some(reading) = self.reading() {
                    reading.set_match_banner(banner.as_ref());
                    // As words, as the index found them: "rate limit headers" matched "rate-limit
                    // headers" (#2193).
                    let words = self.imp().search_words.borrow().clone();
                    let from_end = self.imp().match_from_end.replace(false);
                    let query = if banner.is_some() {
                        words
                    } else {
                        String::new()
                    };
                    reading
                        .reader()
                        .view()
                        .set_find_words_from(&query, from_end);
                }
            }
            Intent::Query(query) => {
                self.imp().search_words.replace(query.words.clone());
                if let Some(results) = self.results() {
                    results.show_query(query);
                }
            }
            Intent::LeaveResults => self.leave_results(),
            Intent::Popover(view) => {
                if let Some(results) = self.results() {
                    results.show_popover(view.as_deref());
                }
            }
            Intent::QuickLook(view) => {
                if let Some(results) = self.results() {
                    let commands = postio_ui::search_view::quick_look_commands(&self.keymap());
                    results.show_quick_look(view.as_deref(), &commands);
                }
            }
            Intent::FileCopy(copy) => self.file_copy(copy.as_ref()),
            Intent::Relaxations(view) => {
                if let Some(results) = self.results() {
                    results.show_relaxations(view.as_deref());
                }
            }
            Intent::Place { name } => self.show_place(name),
            Intent::OpenPlaces => self.open_places(),
            Intent::RenameFolder { token, name } => {
                if let Some(places) = self.places() {
                    places.rename(*token, name);
                }
            }
            Intent::RenamePickerRow { token, name } => {
                if let Some(driven) = self.imp().driven_picker.borrow().as_ref() {
                    driven.rename(*token, name);
                }
            }
            Intent::PlacesChanged => {
                if let Some(bar) = self.bar() {
                    bar.places_read();
                }
                if let Some(places) = self.places() {
                    places.redraw();
                }
                self.show_state();
            }
            Intent::ShowFiltered => self.show_filtered(),
            Intent::Filtered(frame) => {
                if let Some(view) = self.filtered() {
                    view.show(frame);
                }
            }
            Intent::FilteredFocus(position) => {
                if let Some(view) = self.filtered() {
                    view.show_focus(*position);
                }
            }
            Intent::FilteredSplice { anchor, children } => {
                if let Some(view) = self.filtered() {
                    view.show_splice(*anchor, children);
                }
            }
            Intent::FilteredUnsplice { anchor } => {
                if let Some(view) = self.filtered() {
                    view.show_unsplice(*anchor);
                }
            }
            Intent::FilteredSelection { selected, bar } => {
                if let Some(view) = self.filtered() {
                    view.show_selection(selected, bar.as_ref());
                }
            }
            Intent::SaveSearch(save) => self.save_search(save),
            Intent::SavePopover(view) => {
                if let Some(results) = self.results() {
                    results.show_save(view.as_deref());
                }
            }
            Intent::Run(id) => self.act(*id),
            Intent::ContactPopover(view) => self.show_contact_popover(view),
            Intent::Print { message } => self.print(*message),
            Intent::WarningDismissed { .. } => {
                let _ = self
                    .reading()
                    .is_some_and(|reading| reading.dismiss_warning());
            }
            Intent::Confirm(question) => self.ask_controller(question),
            Intent::ContactsSettings(view) => {
                if let Some(settings) = self.settings() {
                    settings.panel().show_suggestions(view);
                }
            }
            Intent::CalendarsSettings(view) => {
                if let Some(settings) = self.settings() {
                    settings.panel().show_calendars(view);
                }
            }
            Intent::CalendarAccounts(view) => {
                let popped = self
                    .imp()
                    .calendar_window
                    .borrow()
                    .as_ref()
                    .map(|(_, view)| Rc::clone(view));
                if let Some(host) = popped.or_else(|| self.calendar_host()) {
                    host.show_accounts(view.as_deref());
                }
            }
            Intent::AddMailAccount => self.open_add_account(),
            Intent::OpenSettings(section) => self.open_settings_at(*section),
            Intent::OpenInBrowser(link) => self.launch(link),
            Intent::OpenKeyMap => self.show_key_map(),
            Intent::CalendarTrouble(line) => {
                if let Some(chrome) = self.chrome() {
                    chrome.set_calendar_trouble(line.as_deref());
                }
            }
            Intent::ContactEdit(edit) => {
                if let Some(view) = self.contacts() {
                    view.show_edit(edit.as_deref().cloned());
                }
            }
            Intent::ProposalsWaiting(line) => {
                if let Some(chrome) = self.chrome() {
                    chrome.set_proposals(line.as_deref());
                }
            }
            Intent::ProposalReview(view) => self.show_proposal(view.as_deref()),
            Intent::ContactMerge(sheet) => {
                if let Some(view) = self.contacts() {
                    view.show_merge(sheet.as_deref().cloned());
                }
            }
            Intent::ContactsFocusFilter => {
                if let Some(view) = self.contacts() {
                    view.focus_filter();
                }
            }
            Intent::Mailto(mailto) => self.open_mailto((**mailto).clone()),
            Intent::WriteTo(address) => {
                self.open_mailto(postio_model::mailto::Mailto {
                    to: vec![postio_model::EmailAddress::new(None::<String>, address)],
                    ..Default::default()
                });
            }
            _ => {}
        }
    }

    pub(super) fn show_toast(&self, text: &str, kind: &postio_focus::ToastKind) {
        use postio_focus::ToastKind;
        let toast = &self.imp().toast;
        match kind {
            ToastKind::Completed {
                undoable,
                seconds: Some(seconds),
            } => {
                self.teach_undo_key();
                toast.show_action_completed_for(text, *undoable, *seconds);
            }
            ToastKind::Completed {
                undoable,
                seconds: None,
            } => {
                self.teach_undo_key();
                toast.show_action_completed(text, *undoable);
            }
            ToastKind::Undone => toast.show_undo_performed(text),
            ToastKind::Notice => toast.show_notice(text),
            ToastKind::Offer { .. } => return,
        }
        self.follow_toast();
    }
}
