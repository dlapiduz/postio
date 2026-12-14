//! Command dispatch, focus/cursor movement, and selection actions on [`FocusWindow`].

use super::*;

impl FocusWindow {
    pub fn act(&self, id: CommandId) {
        postio_widgets::jank::note_action(id);
        // A search's results are the controller's to drive, but not a message open over them: its
        // reply is the window's composer.
        if self.results().is_some()
            && self.top_surface().is_none()
            && let Some(pane) = self.pane()
            && pane.feed().answers(id)
        {
            return self.run_in_controller(id);
        }
        if postio_core::registry::get(id).contexts
            == postio_core::ContextSet::of(postio_core::Context::Results)
        {
            return self.run_in_controller(id);
        }
        if (self.calendar().is_some() || self.imp().calendar_window.borrow().is_some())
            && let Some(pane) = self.pane()
            && pane.feed().answers(id)
        {
            return self.run_in_controller(id);
        }
        if self.rules().is_some() && self.rules_act(id) {
            return;
        }
        if self.filtered().is_some() && filtered_owns(id) {
            return self.run_in_controller(id);
        }
        match id {
            CommandId::NextMessage
            | CommandId::PrevMessage
            | CommandId::FirstMessage
            | CommandId::LastMessage
            | CommandId::ToggleSelection
            | CommandId::ExtendSelectionDown
            | CommandId::ExtendSelectionUp
            | CommandId::SelectAll
            | CommandId::ExpandThread
            | CommandId::CollapseThread
            | CommandId::MuteThread
            | CommandId::ThreadOutline
            | CommandId::ThreadMenu
            | CommandId::SplitThread
            | CommandId::ToggleHasAction => self.cursor_command(id),
            CommandId::Back => {
                if let Some(places) = self.places().filter(|places| places.is_open()) {
                    places.close();
                } else if self.bar().is_some_and(|bar| bar.is_open()) || self.filtered().is_some() {
                    self.run_in_controller(CommandId::Back);
                } else {
                    self.cursor_command(CommandId::Back);
                }
            }
            CommandId::SavedSearch1
            | CommandId::SavedSearch2
            | CommandId::SavedSearch3
            | CommandId::SavedSearch4
            | CommandId::Search
            | CommandId::CommandPalette
            | CommandId::BackToWords
            | CommandId::SaveSearch
            | CommandId::ToggleResultOrder
            | CommandId::ShowAllResults
            | CommandId::ForgetRecent
            | CommandId::ExcludeSuggestion
            | CommandId::HistoryBack
            | CommandId::HistoryForward
            | CommandId::ResultsConversations
            | CommandId::ResultsFiles
            | CommandId::ResultsPeople
            | CommandId::ResultsEvents
            | CommandId::GoToFolders
            | CommandId::GoToInbox
            | CommandId::GoToFiltered
            | CommandId::GoToDrafts
            | CommandId::GoToSent
            | CommandId::GoToArchive
            | CommandId::GoToSnoozed
            | CommandId::GoToFlagged
            | CommandId::GoToJunk
            | CommandId::GoToTrash
            | CommandId::GoToOutbox => self.run_in_controller(id),
            // Undo is the last action this window took, however long ago the toast went: the host
            // keeps the stack.
            // A toast with an Undo of its own (a send, queued) is the last thing said, so Undo
            // takes that back first (#1752).
            CommandId::Undo if self.imp().toast.activate_undo() => {}
            CommandId::Archive
            | CommandId::Delete
            | CommandId::ToggleRead
            | CommandId::Flag
            | CommandId::Unsnooze
            | CommandId::Undo
            | CommandId::Refresh => self.cursor_command(id),
            CommandId::Quit | CommandId::CloseWindow => self.close(),
            CommandId::UpdateCredential => self.update_credential(),
            CommandId::CheatSheet => self.show_key_map(),
            CommandId::Settings => self.toggle_settings(),
            CommandId::EditConfig => self.edit_config(),
            CommandId::ToggleAccountEnabled
            | CommandId::RemoveAccount
            | CommandId::RebuildAccountIndex
            | CommandId::SetDefaultAccount
            | CommandId::MapMailboxRole => self.account_verb(id),
            // The composer takes a waiting send off the queue before anything is edited.
            CommandId::OpenMessage if self.offered_on_open_draft(id) => {
                if let Some(reading) = self.reading()
                    && let Some(message) = reading.shown()
                {
                    reading.close();
                    self.open_draft(message);
                }
            }
            CommandId::OpenMessage if self.imp().brief.keys_said().starts_with("Open") => {
                self.run_in_controller(id);
            }
            CommandId::OpenMessage => match self.digest_at_cursor() {
                Some(digest) => self.open_digest(digest),
                None => self.open_message(),
            },
            CommandId::NextScope => self.next_scope(),
            CommandId::ViewSource
            | CommandId::Print
            | CommandId::SummariseThread
            | CommandId::CatchMeUp
            | CommandId::ShowModelInput => self.run_in_controller(id),
            CommandId::OpenContacts
            | CommandId::ContactsSuggestions
            | CommandId::ContactPopover
            | CommandId::GoToCalendar
            | CommandId::GoToToday
            | CommandId::DismissOrder
            | CommandId::CalendarPrevious
            | CommandId::CalendarNext
            | CommandId::CalendarToday => {
                self.run_in_controller(id);
            }
            CommandId::ContactOpenCard
            | CommandId::ContactAdd
            | CommandId::ContactIgnore
            | CommandId::ContactArrivalPrev
            | CommandId::ContactArrivalNext
            | CommandId::ContactSetArrival
            | CommandId::ContactShowMail
            | CommandId::ContactCompose
            | CommandId::ContactsFilter
            | CommandId::ContactsTabPrevious
            | CommandId::ContactsTabNext
            | CommandId::ContactsToggleEveryone
            | CommandId::ContactJoin
            | CommandId::ContactAddAddress
            | CommandId::ContactDetachAddress
            | CommandId::ContactSetPreferred
            | CommandId::ContactNew
            | CommandId::ContactEdit
            | CommandId::ContactSave
            | CommandId::ContactDelete
            | CommandId::ContactRestore
            | CommandId::ContactsToggleDeleted
            | CommandId::SuggestionDismiss
            | CommandId::ContactGroupNew
            | CommandId::ContactGroupRename
            | CommandId::ContactGroupAdd
            | CommandId::ContactGroupRemove => self.run_in_controller(id),
            CommandId::ContactsImport => self.contacts_import(),
            CommandId::ContactsExport => self.contacts_export(),
            CommandId::SweepInbox => self.ask_sweep(),
            CommandId::ClearListMail => {
                if !self.imp().toast.take_offer() {
                    self.say(postio_ui::unsubscribe::NO_OFFER);
                }
            }
            CommandId::DismissMarker => self.dismiss_marker(),
            CommandId::DismissWarning => {
                let _ = self
                    .reading()
                    .is_some_and(|reading| reading.dismiss_warning());
            }
            CommandId::MoreActions => {
                if let Some(reading) = self.reading() {
                    reading.show_more();
                }
            }
            CommandId::DigestRule => self.new_digest_rule(false),
            CommandId::DigestLikeThis => self.new_digest_rule(true),
            CommandId::ToggleReadingPane => self.toggle_reading_pane(),
            CommandId::GoToDigestRules => self.show_rules(),
            CommandId::GoToProposals
            | CommandId::AcceptProposal
            | CommandId::DismissProposal
            | CommandId::NextProposal
            | CommandId::PreviousProposal => self.run_in_controller(id),
            CommandId::Snooze => self.open_when(When::Snooze),
            CommandId::RemindIfNoReply => self.open_when(When::Remind),
            CommandId::AddLabel => self.open_labels(),
            CommandId::Move | CommandId::CreateFolder => self.run_in_controller(id),
            CommandId::RenameFolder | CommandId::DeleteFolder => {
                match self.places().filter(|places| places.is_open()) {
                    Some(places) => places.run_verb(id),
                    None => self.run_in_controller(id),
                }
            }
            CommandId::AcceptInvite | CommandId::DeclineInvite | CommandId::TentativeInvite => {
                if let Some(message) = self.aimed_message() {
                    self.answer(message, id);
                }
            }
            CommandId::CancelSend | CommandId::RetrySend | CommandId::MarkSent => {
                // One the open message offers moves the message out of the list it was opened from,
                // so it closes; the cursor stays, and the list's next row is not opened in its
                // place.
                let offered = self.offered_on_open_draft(id);
                self.settle_send(id);
                if offered && let Some(reading) = self.reading() {
                    reading.close();
                }
            }
            CommandId::CaptureTask => self.open_capture(crate::capture::Mode::Task),
            CommandId::CaptureNote => self.open_capture(crate::capture::Mode::Note),
            CommandId::Compose => match self.compose() {
                Some(compose) => compose.dispatch(id),
                None => self.offer_add_account_for_compose(),
            },
            CommandId::Reply | CommandId::ReplyAll
                if postio_ui::focus_target::refuses_reply(self.aimed_send_state()) =>
            {
                self.imp()
                    .toast
                    .show_notice(postio_ui::focus_target::NO_REPLY_TO_OUTGOING);
                self.follow_toast();
            }
            CommandId::Reply | CommandId::ReplyAll | CommandId::Forward
                if self
                    .reading()
                    .filter(|reading| reading.is_open())
                    .is_some_and(|reading| {
                        reading.foreign_draft()
                            && !postio_ui::focus_dialog::received_offers(id, true)
                    }) =>
            {
                self.imp()
                    .toast
                    .show_notice(postio_ui::focus_target::NO_REPLY_TO_OUTGOING);
                self.follow_toast();
            }
            CommandId::Reply
            | CommandId::ReplyAll
            | CommandId::Forward
            | CommandId::ReplyToLatest
            | CommandId::NextInConversation
            | CommandId::PrevInConversation
            | CommandId::FirstInConversation
            | CommandId::LatestInConversation
            | CommandId::EventFromMessage
            | CommandId::ContactFromSignature
            | CommandId::AcceptOffer
            | CommandId::FirstUnreadInConversation
            | CommandId::OutlineFirstUnread
            | CommandId::MoveThisMessage
            | CommandId::DeleteThisMessage
            | CommandId::ForwardWhat1
            | CommandId::ForwardWhat2
            | CommandId::ForwardWhat3
            | CommandId::ShowNewer
            | CommandId::TranslateMessage
            | CommandId::ExpandQuoted => self.run_in_controller(id),
            CommandId::AddAccount if self.imp().in_calendar.get() => self.run_in_controller(id),
            CommandId::AddAccount => self.open_add_account(),
            CommandId::ZoomIn | CommandId::ZoomOut | CommandId::ZoomReset => {
                if let Some(reading) = self.reading().filter(|reading| reading.is_open()) {
                    match id {
                        CommandId::ZoomIn => reading.reader().zoom_in(),
                        CommandId::ZoomOut => reading.reader().zoom_out(),
                        _ => reading.reader().zoom_reset(),
                    }
                }
            }
            // `M` leaves the list on any message the shared rule allows: the key is not tied to the
            // band, which shows only for list mail.
            CommandId::Unsubscribe => {
                if let Some(reading) = self.reading().filter(|reading| reading.is_open())
                    && postio_ui::reader::header::ReaderAction::unsubscribable(reading.send_state())
                    && let Some(message) = reading.shown()
                {
                    self.unsubscribe(message);
                }
            }
            CommandId::ShowImages | CommandId::AlwaysShowImages => {
                if let Some(reading) = self.reading().filter(|reading| reading.is_open()) {
                    reading.reader().run_banner_command(id);
                }
            }
            _ => {
                tracing::debug!(command = %id, "no Focus surface answers this command yet");
                self.imp().unanswered.borrow_mut().push(id);
            }
        }
    }

    pub fn take_unanswered(&self) -> Vec<CommandId> {
        std::mem::take(&mut *self.imp().unanswered.borrow_mut())
    }

    /// GTK's focus on a row other than the cursor's would be a second ring, and on the top bar's
    /// Compose button Space or Return would press a control instead of acting on the row.
    pub fn focus_list(&self) {
        if let Some(today) = self.today() {
            today.focus();
            return;
        }
        if let Some(results) = self.results() {
            results.focus();
            return;
        }
        if self.take_keyboard_to_the_empty_page() {
            return;
        }
        // Given to the view alone, GTK puts the keyboard on whichever row it last had: a row other
        // than the cursor's is a second place the keyboard seems to be.
        if let Some(pane) = self.pane() {
            gtk::prelude::GtkWindowExt::set_focus(self, Some(pane.view()));
            pane.focus_cursor();
        }
    }

    pub(super) fn focus_list_soon(&self) {
        glib::idle_add_local_once(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move || {
                if window.keyboard_is_free() {
                    window.focus_list();
                }
            }
        ));
    }

    pub(super) fn focus_cursor_soon(&self) {
        glib::idle_add_local_once(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move || {
                if window.keyboard_is_free() {
                    window.focus_cursor();
                }
            }
        ));
    }

    pub fn focus_cursor(&self) {
        if let Some(today) = self.today() {
            today.focus();
        } else if let Some(results) = self.results() {
            results.focus();
        } else if !self.take_keyboard_to_the_empty_page()
            && let Some(pane) = self.pane()
        {
            pane.focus_cursor();
        }
    }

    pub(super) fn empty_page_showing(&self) -> bool {
        self.imp()
            .list_or_empty
            .borrow()
            .as_ref()
            .is_some_and(|stack| stack.visible_child_name().as_deref() == Some(EMPTY))
    }

    pub(super) fn take_keyboard_to_the_empty_page(&self) -> bool {
        self.empty_page_showing()
            && self
                .imp()
                .empty
                .borrow()
                .as_ref()
                .is_some_and(|page| page.take_the_keyboard())
    }

    pub(super) fn keyboard_is_free(&self) -> bool {
        self.visible_dialog().is_none()
            && !self.is_typing()
            && self.bar().is_none_or(|bar| !bar.is_open())
            && self.places().is_none_or(|places| !places.is_open())
    }

    pub(super) fn point_cursor(&self, position: u32) {
        if let Some(pane) = self.pane() {
            pane.feed().input(postio_focus::Input::Point(position));
        }
    }

    pub(super) fn cursor_command(&self, id: CommandId) {
        self.sync_surfaces();
        if let Some(pane) = self.pane() {
            pane.feed().command(id);
        }
    }

    pub(super) fn show_cursor(&self, position: u32, to_top: bool) {
        let Some(pane) = self.pane() else {
            return;
        };
        // A click on a row gives GTK's focus to that row, and the cursor
        // moving on would leave it behind with a ring of its own.
        let on_a_row = gtk::prelude::GtkWindowExt::focus(self).is_some_and(|focus| {
            focus != *pane.view().upcast_ref::<gtk::Widget>() && focus.is_ancestor(pane.view())
        });
        if position >= pane.feed().shown().n_items() {
            return;
        }
        pane.cursor().set_selected(position);
        if on_a_row {
            // The list view's own focus lands on its first row, so
            // the keyboard follows the cursor to its row instead.
            pane.focus_cursor();
        } else {
            pane.view()
                .scroll_to(position, gtk::ListScrollFlags::NONE, None);
        }
        if to_top {
            pane.to_top();
        }
    }

    pub(super) fn pick(&self, row: &FocusRow, pick: crate::list::row::Pick) {
        use crate::list::row::Pick;
        let Some(pane) = self.pane() else {
            return;
        };
        if let Some(target) = pane.feed().shown().position_of(row.id()) {
            pane.feed().pick(target, pick == Pick::Range);
        }
    }

    pub fn clear_selection(&self) {
        if let Some(pane) = self.pane() {
            pane.feed().clear_selection();
        }
    }

    pub fn selection(&self) -> Selection {
        self.pane().map_or_else(
            || Selection::These(Vec::new()),
            |pane| pane.feed().selection(),
        )
    }

    pub fn cursor_row(&self) -> Option<FocusRow> {
        let pane = self.pane()?;
        let at = pane.cursor().selected();
        if at == gtk::INVALID_LIST_POSITION {
            return None;
        }
        pane.feed()
            .shown()
            .item(at)
            .and_downcast::<RowObject>()
            .and_then(|row| row.item())
    }

    pub fn cursor_child(&self) -> Option<postio_ui::thread_list::ChildRowView> {
        let pane = self.pane()?;
        let at = pane.cursor().selected();
        if at == gtk::INVALID_LIST_POSITION {
            return None;
        }
        pane.feed().shown().child_at(at)
    }

    pub(super) fn aims(&self) -> Vec<MessageTarget> {
        let Some(pane) = self.pane() else {
            return Vec::new();
        };
        let aimed = pane.feed().aim();
        let Some(everything) = aimed.everything else {
            return aimed.aims;
        };
        if let Some(state) = self.imp().state.borrow().as_ref() {
            let (sink, _) = postio_core::bridge::event_channel();
            state.update(&sink, |app| {
                let mut events = app.open_view(ViewScope::Focus {
                    accounts: everything.accounts.clone(),
                });
                events.extend(app.select_all());
                events
            });
            state.update(&sink, |app| {
                let mut events = Vec::new();
                for message in &everything.except {
                    events.extend(app.toggle_selection(*message));
                }
                events
            });
        }
        vec![MessageTarget::Selection]
    }

    pub(super) fn post(&self, command: Command) {
        if let Some(pane) = self.pane() {
            pane.feed().input(postio_focus::Input::Post(command));
        }
    }

    pub(super) fn send(&self, command: Command) {
        if let Some(pane) = self.pane() {
            pane.feed().input(postio_focus::Input::Verb(command));
        }
    }
}

/// The sweep is the window's (it asks first, in a dialog); everything else is the app's wherever it
/// is.
pub(super) fn filtered_owns(id: CommandId) -> bool {
    postio_ui::filtered::TAB_COMMANDS.contains(&id)
        || matches!(
            id,
            CommandId::NextMessage
                | CommandId::PrevMessage
                | CommandId::OpenMessage
                | CommandId::ToggleSelection
                | CommandId::ExtendSelectionDown
                | CommandId::ExtendSelectionUp
                | CommandId::SelectAll
                | CommandId::ExpandThread
                | CommandId::CollapseThread
                | CommandId::RestoreFiltered
                | CommandId::Delete
                | CommandId::DeleteThisMessage
                | CommandId::Flag
                | CommandId::ToggleRead
                | CommandId::Back
                | CommandId::GoToInbox
        )
}
