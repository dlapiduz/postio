//! Command routing, list actions, surface replies, and controller queries.

use crate::*;

impl FocusController {
    pub fn open_draft_reminder(&mut self, target: &str) -> Vec<Effect> {
        let steps = self.picker_for_draft(target.to_owned());
        self.effects(steps)
    }

    pub fn places(&self, filter: &str) -> Vec<(u64, postio_ui::places::Entry)> {
        self.listed_places(filter)
    }

    pub fn landed(&mut self, rows: &dyn Rows, opened: bool) -> Vec<Effect> {
        let raw = rows;
        let mut steps = self.expansion_followed(rows);
        let unfolded = self
            .verbs
            .restoring_rows()
            .and_then(|restored| self.unfold_restored(raw, &restored));
        let child = unfolded.and_then(|(unfold, child)| {
            steps.extend(unfold);
            child
        });
        let through = self.through(rows);
        let rows: &dyn Rows = through.as_ref().map_or(rows, |through| through);
        steps.extend(self.cursor.landed(rows, opened));
        steps.extend(self.verbs.landed(&mut self.cursor, rows, child));
        match self.surfaces.landed(rows) {
            Some(surfaces::Landing::Open(index)) => {
                steps.extend(self.cursor.place(index, rows));
                steps.extend(self.open_at(index, rows));
            }
            Some(surfaces::Landing::Close) => {
                steps.push(feed::Step::Show(Intent::CloseSurface(SurfaceKind::Message)));
                steps.push(feed::Step::Show(Intent::KeyboardHome));
            }
            // A place just opened with nothing in it: the message open over the list came from the
            // place left, and its verbs would act on mail no longer in view (#1757). The thread's
            // walk goes with it.
            None if opened && rows.is_empty() && self.surfaces.reading().is_some() => {
                steps.extend(self.walk_close());
            }
            None => {}
        }
        steps.extend(self.show_empty());
        let mut effects = self.effects(steps);
        if self.surfaces.has(SurfaceKind::Message) {
            let mut steps = self.walk_after(&effects, rows);
            if !self.verbs.restored() {
                steps.extend(self.cursor_to_walk(rows));
            }
            effects.extend(self.effects(steps));
        }
        // A landing that did not move the cursor may still be the first with its row read, so the
        // footer is said again from where it is, unless a message window owns it.
        let footer = self
            .footer_after(&effects, raw)
            .or_else(|| {
                let position = self.cursor.position().filter(|_| self.walk.is_none())?;
                thread_expand::footer_at(self.expansion.as_ref(), position, raw, self.keymap())
            })
            // No row to name: the footer of the place left behind would offer verbs on a message
            // that is not here (#2195).
            .or_else(|| {
                (rows.is_empty() && self.walk.is_none()).then(postio_ui::scope::FooterView::default)
            });
        if let Some(footer) = footer {
            effects.push(Effect::Show(Intent::Footer(footer)));
        }
        self.settle_footer(&mut effects, raw);
        effects.push(self.refresh_counts());
        effects
    }

    pub fn has_surface(&self) -> bool {
        self.surfaces.top().is_some()
    }

    /// The host gave a translator, so `t` is offered on an open message.
    pub fn offer_translation(&mut self) {
        self.policy.caps.translate = true;
    }

    /// Forget a translation that never came, so the same key asks again.
    pub fn stop_translating(&mut self, message: MessageId) {
        self.surfaces.stop_translating(message);
    }

    pub fn is_translating(&self, message: MessageId) -> bool {
        self.surfaces.is_translating(message)
    }

    pub fn top_surface(&self) -> Option<SurfaceKind> {
        self.surfaces.top()
    }

    pub fn route(&self, id: CommandId) -> Route {
        self.surfaces.route(id)
    }

    pub fn focused_window(&self) -> Window {
        self.focused
    }

    pub fn key_context(&self) -> postio_ui::keymap::KeyContext {
        if self.grid_conflict_open() {
            return postio_ui::keymap::KeyContext::CalendarConflict;
        }
        if self.scope_asked() {
            return postio_ui::keymap::KeyContext::EventScope;
        }
        if self.grid_popover_open() {
            return postio_ui::keymap::KeyContext::CalendarsPopover;
        }
        if self.focused == Window::Calendar && self.calendar_popped() {
            return postio_ui::keymap::KeyContext::CalendarWindow;
        }
        if self.focused == Window::Composer && self.composer_popped() {
            return postio_ui::keymap::KeyContext::ComposerWindow;
        }
        if self.surfaces.top().is_none() && self.results.is_some() {
            return postio_ui::keymap::KeyContext::Results;
        }
        self.surfaces.key_context()
    }

    pub fn reading(&self) -> Option<MessageId> {
        self.surfaces.reading()
    }

    pub(crate) fn shown_apart(&self, rows: &dyn Rows) -> Option<MessageId> {
        let shown = self.shown?;
        (self.surfaces.top() == Some(SurfaceKind::Message)
            && self.cursor.row(rows).map(|row| row.id) != Some(shown))
        .then_some(shown)
    }

    pub(crate) fn shown_facts(&self, shown: MessageId, rows: &dyn Rows) -> RowFacts {
        rows.position_of(shown)
            .and_then(|at| rows.facts(at))
            .or_else(|| self.elsewhere_facts(shown))
            .unwrap_or(RowFacts {
                id: shown,
                digest: false,
                threads: Vec::new(),
                writes: false,
            })
    }

    pub(crate) fn step_past_posted(
        &mut self,
        command: &Command,
        rows: &dyn Rows,
    ) -> Option<feed::Step> {
        let (Command::Archive {
            target: MessageTarget::Messages(ids),
        }
        | Command::Delete {
            target: MessageTarget::Messages(ids),
        }) = command
        else {
            return None;
        };
        let reading = self.surfaces.reading()?;
        let at = rows
            .position_of(reading)
            .filter(|_| ids.contains(&reading))?;
        Some(self.surfaces.step_past(at, reading))
    }

    pub(crate) fn leaves_the_list(&self, id: CommandId) -> bool {
        match id {
            CommandId::Archive | CommandId::Delete => true,
            CommandId::Unsnooze => self
                .feed
                .scope()
                .is_some_and(|scope| scope == ListScope::Focus(postio_model::FocusScope::Snoozed)),
            _ => false,
        }
    }

    pub(crate) fn list_command(&mut self, id: CommandId, rows: &dyn Rows) -> Vec<Effect> {
        let steps = self.list_steps(id, rows);
        self.effects(steps)
    }

    pub(crate) fn list_steps(&mut self, id: CommandId, rows: &dyn Rows) -> Vec<feed::Step> {
        // A toast with an Undo of its own -- a send, queued -- is the last
        // thing said, so Undo takes that back first (#1752).
        if id == CommandId::Undo
            && let Some(draft) = self.toast_undo.take()
        {
            return vec![feed::Step::Ask(Request::Post(Command::CancelSend {
                draft: Some(draft),
            }))];
        }
        if id == CommandId::CheatSheet {
            return self.open_key_map();
        }
        if let Some(steps) = self.compose_verb(id, rows) {
            return steps;
        }
        match id {
            CommandId::CaptureTask => {
                return self.open_capture(postio_ui::capture::Mode::Task, rows);
            }
            CommandId::CaptureNote => {
                return self.open_capture(postio_ui::capture::Mode::Note, rows);
            }
            CommandId::DigestRule => return self.new_rule(rows),
            CommandId::GoToDigestRules if self.policy.caps.rules_list => {
                return self.open_rules();
            }
            CommandId::GoToProposals => return self.open_proposals(),
            CommandId::ViewSource => {
                return self
                    .cursor
                    .row(rows)
                    .map(|row| self.open_source(row.id, Over::List))
                    .unwrap_or_default();
            }
            CommandId::Print => {
                return self
                    .cursor
                    .row(rows)
                    .map(|row| vec![feed::Step::Show(Intent::Print { message: row.id })])
                    .unwrap_or_default();
            }
            CommandId::MuteThread | CommandId::ThreadOutline => {
                return self.thread_list_command(id, rows);
            }
            CommandId::ContactPopover => return self.open_contact_popover(None, rows),
            CommandId::GoToCalendar => return self.open_calendar(),
            CommandId::GoToToday => return self.open_today(),
            CommandId::GoToMail => return Vec::new(),
            CommandId::RenameFolder | CommandId::DeleteFolder => {
                return self.folder_verb_in_view(id);
            }
            CommandId::OpenContacts => {
                let mut steps = self.open_contacts();
                steps.extend(self.contacts_go_to_import());
                return steps;
            }
            CommandId::ContactsSuggestions if self.policy.caps.contacts_view => {
                let mut steps = self.open_contacts();
                steps.extend(self.contacts_review_ask());
                steps.extend(self.contacts_go_to_import());
                return steps;
            }
            _ => {}
        }
        if let Some(shown) = self.shown_apart(rows) {
            if pickers::opens_picker(id) {
                return self.picker_on_message(id, shown, rows).unwrap_or_default();
            }
            if let Some(mut steps) = self.verbs.command_on(id, &self.shown_facts(shown, rows)) {
                if self.leaves_the_list(id) {
                    self.surfaces.dismiss(SurfaceKind::Message);
                    steps.push(feed::Step::Show(Intent::CloseSurface(SurfaceKind::Message)));
                    if !self.has_surface() {
                        steps.push(feed::Step::Show(Intent::KeyboardHome));
                    }
                }
                return steps;
            }
        }
        if let Some(steps) = self.picker_on_list(id, rows) {
            return steps;
        }
        if id == CommandId::OpenMessage {
            return self
                .cursor
                .position()
                .map(|position| self.open_at(position, rows))
                .unwrap_or_default();
        }
        if let Some(steps) = self.going(id, rows) {
            return steps;
        }
        // Archive on a digest's row archives its delivery, whatever else is
        // selected: a message verb has nothing to aim at there.
        if id == CommandId::Archive
            && let Some(delivery) = self.digest_at_cursor(rows)
        {
            return self.verbs.archive_digest(delivery);
        }
        let has_action = self.counts.map(|counts| counts.has_action);
        let total = self.feed.total();
        self.cursor
            .command(id, rows, self.feed.scope(), total, has_action)
            .or_else(|| self.verbs.command(id, &mut self.cursor, rows, total))
            .unwrap_or_default()
    }

    pub(crate) fn digest_at_cursor(&self, rows: &dyn Rows) -> Option<postio_model::DeliveryId> {
        let row = self.cursor.row(rows).filter(|row| row.digest)?;
        let position = self.cursor.position()?;
        match rows.row(position) {
            Some(FocusRow::Digest(digest)) => Some(digest.delivery),
            _ => self.feed.digest(row.id).map(|digest| digest.delivery),
        }
    }

    pub fn aim(&self, rows: &dyn Rows) -> Aimed {
        self.aim_for(rows, CommandId::Archive)
    }

    pub fn aim_for(&self, rows: &dyn Rows, action: CommandId) -> Aimed {
        let through = self.through(rows);
        let rows: &dyn Rows = through.as_ref().map_or(rows, |through| through);
        verbs::Verbs::aimed(&self.cursor, rows, action)
    }

    pub fn restoring(&self) -> bool {
        self.verbs.restoring()
    }

    pub fn take_restored(&mut self) -> bool {
        self.verbs.take_restored()
    }

    pub(crate) fn open_at(&mut self, position: u32, rows: &dyn Rows) -> Vec<feed::Step> {
        let Some(row) = rows.facts(position) else {
            return Vec::new();
        };
        if row.digest {
            return self.open_digest(row.id, position, rows);
        }
        if row.writes {
            return self.write(ComposerKind::Draft, Some(row.id));
        }
        let (index, total) = self.place_of(position, rows);
        self.surfaces
            .open(&row, index, total, self.policy.caps.stacking)
    }

    pub(crate) fn surface_command(
        &mut self,
        id: CommandId,
        rows: &dyn Rows,
    ) -> Option<Vec<feed::Step>> {
        if self.surfaces.top() == Some(SurfaceKind::Bar) && id == CommandId::Back {
            return Some(self.dismiss_bar(false));
        }
        if self.surfaces.top() == Some(SurfaceKind::Composer) {
            return Some(self.composer_command(id, rows));
        }
        if let Some(steps) = self.compose_verb(id, rows) {
            return Some(steps);
        }
        match self.surfaces.top() {
            Some(SurfaceKind::Dialog) if self.rules_list.is_some() => {
                return self.rules_command(id);
            }
            Some(SurfaceKind::Proposal) => return self.proposal_command(id),
            Some(SurfaceKind::Filtered) if self.filtered.is_some() => {
                return self.filtered_command(id, rows);
            }
            Some(SurfaceKind::Digest) if self.digest.is_some() => {
                return self.digest_command(id, rows);
            }
            Some(SurfaceKind::Capture) if self.capture.is_some() => {
                return self.capture_command(id);
            }
            Some(SurfaceKind::ContactPopover) if self.contact_popover.is_some() => {
                return self.contact_popover_command(id, rows);
            }
            Some(SurfaceKind::Contacts) if self.contacts.is_some() => {
                return self.contacts_command(id, rows);
            }
            Some(SurfaceKind::Calendar) if self.calendar.is_some() => {
                return self.calendar_command(id, rows);
            }
            Some(SurfaceKind::Today) if self.today.is_some() => {
                return self.today_command(id, rows);
            }
            Some(SurfaceKind::ThreadMenu | SurfaceKind::Outline) => {
                return self.thread_surface_command(id, rows);
            }
            Some(SurfaceKind::Source) => return Some(self.source_command(id)),
            Some(SurfaceKind::Message) if id == CommandId::ViewSource => {
                if let Some(message) = self.surfaces.reading() {
                    return Some(self.open_source(message, Over::Message));
                }
            }
            Some(SurfaceKind::Message)
                if id == CommandId::TranslateMessage && self.policy.caps.translate =>
            {
                return Some(self.surfaces.translate());
            }
            Some(SurfaceKind::Message) if id == CommandId::DismissWarning => {
                if let Some(message) = self.surfaces.reading() {
                    return Some(vec![feed::Step::Show(Intent::WarningDismissed { message })]);
                }
            }
            Some(SurfaceKind::Message) if id == CommandId::Print => {
                if let Some(message) = self.surfaces.reading() {
                    return Some(vec![feed::Step::Show(Intent::Print { message })]);
                }
            }
            _ => {}
        }
        if self.surfaces.top() != Some(SurfaceKind::Message) {
            let closed = self.surfaces.close_top(id);
            self.forget_closed();
            return closed.or_else(|| {
                (self.surfaces.takes_keyboard() && keys::key_map_takes(id)).then(Vec::new)
            });
        }
        if let Some(steps) = self.offer_command(id) {
            return Some(steps);
        }
        if let Some(steps) = self.walk_command(id) {
            return Some(steps);
        }
        if let Some(steps) = self.thread_window_command(id, rows) {
            return Some(steps);
        }
        if let Some(steps) = self.surfaces.reader_key(id) {
            return Some(steps);
        }
        let reading = self.surfaces.reading()?;
        if self.surfaces.origin() != surfaces::Origin::List {
            return self.elsewhere_command(id, reading, rows);
        }
        if matches!(id, CommandId::HistoryBack | CommandId::HistoryForward) {
            let mut steps = self.history_command(id)?;
            if !steps.is_empty() {
                self.surfaces.dismiss(SurfaceKind::Message);
                steps.insert(
                    0,
                    feed::Step::Show(Intent::CloseSurface(SurfaceKind::Message)),
                );
            }
            return Some(steps);
        }
        let position = rows.position_of(reading);
        match id {
            CommandId::NextMessage | CommandId::PrevMessage
                if self.hit_facts(reading).is_some() =>
            {
                let by = if id == CommandId::NextMessage { 1 } else { -1 };
                let mut steps = self.step_hit(reading, by)?;
                steps.extend(self.results_follow(self.surfaces.reading()));
                Some(steps)
            }
            CommandId::NextMessage | CommandId::PrevMessage => {
                let next = match self.cursor.position() {
                    Some(at) if id == CommandId::NextMessage => {
                        surfaces::readable_toward(rows, at + 1, 1)
                    }
                    Some(at) => surfaces::readable_toward(rows, at, -1),
                    None => surfaces::readable_toward(rows, 0, 1),
                };
                let Some(next) = next else {
                    return Some(Vec::new());
                };
                let mut steps = self.cursor.place(next, rows);
                steps.extend(self.open_at(next, rows));
                Some(steps)
            }
            CommandId::FirstMessage | CommandId::LastMessage => {
                let has_action = self.counts.map(|counts| counts.has_action);
                let total = self.feed.total();
                let mut steps = self
                    .cursor
                    .command(id, rows, self.feed.scope(), total, has_action)
                    .unwrap_or_default();
                if let Some(at) = self.cursor.position()
                    && rows.facts(at).is_some_and(|row| row.id != reading)
                {
                    steps.extend(self.open_at(at, rows));
                }
                Some(steps)
            }
            CommandId::ContactPopover => Some(self.open_contact_popover(None, rows)),
            CommandId::DismissMarker => Some(self.verbs.post(Command::DismissMarker {
                target: MessageTarget::Messages(vec![reading]),
                dismissed: true,
            })),
            CommandId::OpenMessage => Some(self.edit_open_draft(rows).unwrap_or_default()),
            _ if pickers::opens_picker(id) => self.picker_on_message(id, reading, rows),
            _ => {
                let row = position
                    .and_then(|at| rows.facts(at))
                    .or_else(|| self.hit_facts(reading))
                    .or_else(|| self.linked.clone().filter(|row| row.id == reading))?;
                let mut steps = self.verbs.command_on(id, &row)?;
                if self.leaves_the_list(id)
                    && let Some(mut at) = position
                {
                    // The whole thread goes: the next row lands where the thread's own row was.
                    while at > 0 && rows.is_child(at) {
                        at -= 1;
                    }
                    steps.push(self.surfaces.step_past(at, row.id));
                }
                Some(steps)
            }
        }
    }

    pub(crate) fn follow_cursor(&mut self, rows: &dyn Rows) -> Vec<feed::Step> {
        if self.surfaces.top() != Some(SurfaceKind::Message) {
            return Vec::new();
        }
        let Some(at) = self.cursor.position() else {
            return Vec::new();
        };
        let Some(row) = rows.facts(at) else {
            return Vec::new();
        };
        if self.surfaces.reading() == Some(row.id)
            || self.opened_for(row.id, self.surfaces.reading())
        {
            return Vec::new();
        }
        if row.digest || row.writes {
            self.surfaces.dismiss(SurfaceKind::Message);
            let mut steps = vec![feed::Step::Show(Intent::CloseSurface(SurfaceKind::Message))];
            if !self.has_surface() {
                steps.push(feed::Step::Show(Intent::KeyboardHome));
            }
            return steps;
        }
        self.open_at(at, rows)
    }

    pub fn answers(&self, id: CommandId) -> bool {
        if self.focused == Window::Calendar && self.calendar_popped() {
            return true;
        }
        if self.surfaces.top() == Some(SurfaceKind::Bar) && bar::bar_key(id) {
            return true;
        }
        if id == CommandId::TranslateMessage {
            return self.policy.caps.translate && self.surfaces.top() == Some(SurfaceKind::Message);
        }
        if matches!(
            id,
            CommandId::EventFromMessage | CommandId::ContactFromSignature | CommandId::AcceptOffer
        ) {
            return self.surfaces.top() == Some(SurfaceKind::Message);
        }
        if id == CommandId::TranslateReply {
            return self.policy.caps.translate
                && self.surfaces.top() == Some(SurfaceKind::Composer);
        }
        if pickers::picker_key(id) {
            return true;
        }
        if matches!(id, CommandId::HistoryBack | CommandId::HistoryForward) {
            return self.surfaces.top().is_none()
                || (self.surfaces.top() == Some(SurfaceKind::Message)
                    && self.surfaces.origin() == surfaces::Origin::List);
        }
        if self.surfaces.top().is_none() {
            if self.results.is_some() && results::results_key(id) {
                return true;
            }
            // ⌘⌫ clears the filters while nothing matches, and is nobody's otherwise.
            if id == CommandId::BackToWords
                && self
                    .results
                    .as_ref()
                    .is_some_and(results::Results::can_clear_filters)
            {
                return true;
            }
        }
        if self.surfaces.top() == Some(SurfaceKind::Composer) {
            return Self::composer_answers(id);
        }
        if id == CommandId::GoToDigestRules
            && self.policy.caps.rules_list
            && self.surfaces.top().is_none()
        {
            return true;
        }
        if id == CommandId::GoToProposals && self.surfaces.top().is_none() {
            return true;
        }
        let own = match self.surfaces.top() {
            Some(SurfaceKind::Filtered) => Self::filtered_answers(id),
            Some(SurfaceKind::Digest) => Self::digest_answers(id),
            Some(SurfaceKind::Capture) => Self::capture_answers(id),
            Some(SurfaceKind::ContactPopover) => Self::contact_popover_answers(id),
            Some(SurfaceKind::Contacts) => Self::contacts_answers(id),
            Some(SurfaceKind::Calendar) => Self::calendar_answers(id),
            Some(SurfaceKind::Today) => Self::today_answers(id),
            Some(SurfaceKind::ThreadMenu | SurfaceKind::Outline) => {
                Self::thread_surface_answers(id)
            }
            Some(SurfaceKind::Source) => source::Source::owns(id),
            Some(SurfaceKind::Dialog) if self.rules_list.is_some() => Self::rules_answers(id),
            Some(SurfaceKind::Proposal) => Self::proposal_answers(id),
            _ => false,
        };
        if own {
            return true;
        }
        if let Some(answer) = self.surfaces.answers(id) {
            return answer;
        }
        matches!(
            id,
            CommandId::NextMessage
                | CommandId::PrevMessage
                | CommandId::FirstMessage
                | CommandId::LastMessage
                | CommandId::ToggleSelection
                | CommandId::ExtendSelectionDown
                | CommandId::ExtendSelectionUp
                | CommandId::SelectAll
                | CommandId::ToggleHasAction
                | CommandId::Back
                | CommandId::AcceptInvite
                | CommandId::TentativeInvite
                | CommandId::DeclineInvite
                | CommandId::DismissMarker
                | CommandId::OpenMessage
                | CommandId::ExpandThread
                | CommandId::CollapseThread
                | CommandId::CheatSheet
                | CommandId::ViewSource
                | CommandId::Print
                | CommandId::CaptureTask
                | CommandId::CaptureNote
                | CommandId::DigestRule
                | CommandId::ContactPopover
                | CommandId::ThreadMenu
                | CommandId::ThreadOutline
                | CommandId::MuteThread
                | CommandId::SplitThread
                | CommandId::MoveThisMessage
                | CommandId::CreateFolder
                | CommandId::RenameFolder
                | CommandId::DeleteFolder
                | CommandId::DeleteThisMessage
                | CommandId::OpenContacts
                | CommandId::GoToCalendar
                | CommandId::GoToMail
                | CommandId::GoToToday
                | CommandId::ContactsSuggestions
        ) || bar::goes(id)
            || compose::compose_key(id)
            || pickers::opens_picker(id)
            || postio_ui::focus_target::dispatch(id).is_some()
    }

    pub fn cursor(&self) -> Option<u32> {
        self.cursor.position()
    }

    pub fn selection(&self) -> Selection {
        self.cursor.selection()
    }

    /// Kept from when it was selected, so a row scrolled out of the window is still aimed at in
    /// full. Empty with nothing selected.
    pub fn selection_reach(
        &self,
    ) -> &std::collections::HashMap<MessageId, Vec<postio_model::ThreadId>> {
        self.cursor.reach()
    }

    pub fn has_action(&self) -> bool {
        self.cursor.has_action()
    }

    pub fn cursor_is(&mut self, position: Option<u32>) {
        self.cursor.moved_to(position);
    }

    pub fn clear_selection(&mut self) -> Vec<Effect> {
        let steps = self.cursor.clear(self.feed.total());
        self.effects(steps)
    }

    /// The caller opens the place and names it with `note_place`.
    pub fn leave_list(&mut self) -> Vec<Effect> {
        self.expansion = None;
        self.folded = None;
        let mut steps = self.cursor.leave(self.feed.total());
        steps.push(feed::Step::Show(Intent::SingleHeading(None)));
        self.effects(steps)
    }

    pub fn keymap(&self) -> &postio_core::Keymap {
        self.bar.keymap()
    }

    pub fn counts(&self) -> Option<FocusCounts> {
        self.counts
    }

    pub fn open(&mut self, scope: ListScope) -> Vec<Effect> {
        self.expansion = None;
        self.folded = None;
        self.cursor.opening();
        let request = self.feed.open(scope);
        let mut effects = vec![Effect::Ask(self.ticket(), request)];
        if last_place::remembers(scope) {
            let kept = self.remember(postio_model::LastPlace::Scope(scope));
            effects.extend(self.effects(kept.into_iter().collect()));
        }
        effects
    }

    /// The stamp is the list's own (GTK's model generation, the Mac's window generation), echoed in
    /// every answer.
    pub fn page_wanted(&mut self, page: u32, stamp: u64) -> Vec<Effect> {
        let steps = self.feed.wanted(page, stamp);
        self.effects(steps)
    }

    pub fn scope(&self) -> Option<ListScope> {
        self.feed.scope()
    }

    pub fn list_total(&self) -> u32 {
        self.feed.total()
    }

    pub fn pages_asked(&self) -> &[u32] {
        self.feed.pages_asked()
    }

    pub fn has_landed(&self) -> bool {
        self.feed.has_landed()
    }

    pub fn take_opened(&mut self) -> bool {
        self.feed.take_opened()
    }

    pub fn is_inbox(&self, mailbox: MailboxId) -> bool {
        self.feed.is_inbox(mailbox)
    }

    pub fn message_place(&self, index: u32, total: u32) -> (u32, u32) {
        self.feed.message_place(index, total)
    }

    pub(crate) fn rereading(&mut self, steps: &[feed::Step], rows: &dyn Rows) {
        if steps
            .iter()
            .any(|step| matches!(step, feed::Step::Show(Intent::RefreshList)))
        {
            self.cursor.rereading(rows);
        }
    }

    pub(crate) fn effects(&mut self, steps: Vec<feed::Step>) -> Vec<Effect> {
        steps
            .into_iter()
            .map(|step| match step {
                feed::Step::Show(intent) => {
                    if matches!(intent, Intent::Toast { .. }) {
                        self.toast_undo = None;
                    }
                    if let Intent::Place { name } = &intent {
                        self.note_place(name);
                    }
                    if let Intent::PresentWindow(window) = intent {
                        self.presenting(window);
                    }
                    Effect::Show(intent)
                }
                // Refresh is posted from many places; only here is the place on screen known to all
                // of them.
                feed::Step::Ask(Request::Post(Command::Refresh)) => {
                    let viewing = self.viewing();
                    Effect::Ask(self.ticket(), Request::Refresh { viewing })
                }
                feed::Step::Ask(request) => Effect::Ask(self.ticket(), request),
                feed::Step::Open(scope) => {
                    self.expansion = None;
                    self.folded = None;
                    self.cursor.opening();
                    let request = self.feed.open(scope);
                    Effect::Ask(self.ticket(), request)
                }
                feed::Step::Timer { token, after } => Effect::Timer { token, after },
            })
            .collect()
    }

    /// Every filter of Focus's inbox draws from the same inboxes, so each refreshes them all.
    pub(crate) fn viewing(&self) -> Option<postio_core::state::ViewScope> {
        let accounts = self.cursor.accounts();
        match self.feed.scope()? {
            ListScope::Focus(_) => postio_core::aim::view_scope(
                ListScope::Focus(postio_model::FocusScope::Inbox),
                accounts,
            ),
            scope => postio_core::aim::view_scope(scope, accounts),
        }
    }

    pub fn refresh_counts(&mut self) -> Effect {
        Effect::Ask(self.ticket(), Request::FocusCounts)
    }

    pub fn invalidate(&mut self) {
        self.generation += 1;
        self.pending = None;
        self.bar.places_forgotten();
    }

    pub(crate) fn open_source(&mut self, message: MessageId, over: Over) -> Vec<feed::Step> {
        self.source = Some(source::Source::new(message));
        let mut steps = self
            .surfaces
            .opened(SurfaceKind::Source, self.policy.caps.stacking);
        steps.push(feed::Step::Show(Intent::OpenSource {
            message,
            tab: postio_ui::source::Tab::Verification,
            over,
        }));
        steps
    }

    pub(crate) fn source_command(&mut self, id: CommandId) -> Vec<feed::Step> {
        if id == CommandId::Back {
            self.surfaces.dismiss(SurfaceKind::Source);
            self.source = None;
            let mut steps = vec![feed::Step::Show(Intent::CloseSurface(SurfaceKind::Source))];
            if self.surfaces.top().is_none() {
                steps.push(feed::Step::Show(Intent::KeyboardHome));
            }
            return steps;
        }
        if let Some(message) = self.source.as_ref().map(|source| source.message) {
            let command = match id {
                CommandId::AcceptKey => Some(Command::AcceptKey {
                    message: Some(message),
                    accepted: true,
                    kept: None,
                }),
                CommandId::ForgetKey => Some(Command::ForgetKey {
                    message: Some(message),
                    forgotten: true,
                    kept: None,
                }),
                _ => None,
            };
            if let Some(command) = command {
                return vec![feed::Step::Ask(Request::Post(command))];
            }
        }
        self.source
            .as_mut()
            .and_then(|source| source.verb(id))
            .map(|verb| vec![feed::Step::Show(Intent::Source(verb))])
            .unwrap_or_default()
    }

    pub(crate) fn forget_closed(&mut self) {
        if !self.surfaces.has(SurfaceKind::Filtered) {
            self.filtered = None;
        }
        if !self.surfaces.has(SurfaceKind::Digest) {
            self.digest = None;
        }
        if !self.surfaces.has(SurfaceKind::Dialog) {
            self.rule = None;
            self.rules_list = None;
        }
        if !self.surfaces.has(SurfaceKind::Capture) {
            self.capture = None;
        }
        if !self.surfaces.has(SurfaceKind::ContactPopover) {
            self.contact_popover = None;
        }
        if !self.surfaces.has(SurfaceKind::Contacts) {
            self.contacts = None;
        }
        if !self.surfaces.has(SurfaceKind::Source) {
            self.source = None;
        }
        if !self.surfaces.has(SurfaceKind::Proposal) {
            self.forget_proposal_review();
        }
        if !self.surfaces.has(SurfaceKind::Calendar) && !self.calendar_popped() {
            self.calendar = None;
        }
        if !self.surfaces.has(SurfaceKind::Today) {
            self.today = None;
        }
        self.forget_thread_surfaces();
    }

    pub(crate) fn surface_reply(&mut self, reply: Reply, rows: &dyn Rows) -> Vec<feed::Step> {
        match reply {
            reply @ (Reply::FilteredTabs(_) | Reply::Filtered { .. } | Reply::SweepPreview(_)) => {
                self.filtered_reply(reply)
            }
            reply @ (Reply::DigestRead { .. } | Reply::Unsubscribed(_)) => self.digest_reply(reply),
            Reply::CaughtUp { stamp, answer } => self.caught_up(stamp, answer),
            reply @ (Reply::ThreadSummary { .. } | Reply::ModelInput { .. }) => {
                self.thread_summary_reply(reply)
            }
            reply @ (Reply::DigestPreview { .. }
            | Reply::LikeThis { .. }
            | Reply::RuleSaved { .. }) => self.rule_reply(reply),
            reply @ (Reply::EventOffer { .. } | Reply::ContactOffer { .. }) => {
                self.offer_reply(reply)
            }
            Reply::ReplySuggested { stamp, answer } => self.suggestion_reply(stamp, answer),
            Reply::ReplyTranslated { stamp, answer } => self.translated_reply(stamp, answer),
            Reply::Rewritten { stamp, answer } => self.rewrite_reply(stamp, answer),
            reply @ (Reply::DigestWaiting { .. } | Reply::DigestRuleDeleted { .. }) => {
                self.rules_reply(reply)
            }
            reply @ (Reply::Proposals(_)
            | Reply::ProposalReview { .. }
            | Reply::ProposalAccepted { .. }
            | Reply::ProposalDismissed { .. }) => self.proposals_reply(reply),
            reply @ (Reply::Vault { .. } | Reply::Captured { .. }) => self.capture_reply(reply),
            Reply::ContactGlance { stamp, glance } => self.contact_popover_reply(stamp, glance),
            reply @ (Reply::ContactsOverview(_)
            | Reply::ContactsPage { .. }
            | Reply::ContactsFiltered { .. }
            | Reply::ContactCard { .. }
            | Reply::ContactGroups(_)
            | Reply::ContactReview(_)
            | Reply::ContactPosition { .. }
            | Reply::ContactMergeOf(_)
            | Reply::ContactSeen(_)) => self.contacts_reply(reply),
            reply @ (Reply::CalendarRange { .. }
            | Reply::EventConflict(_)
            | Reply::ConflictResolved(_)) => self.grid_reply(reply),
            reply @ Reply::Calendars { .. } => self.calendars_read(reply),
            Reply::WorkHours(answer) => self.work_hours_read(answer),
            Reply::Invitees { stamp, answer } => self.invitees_read(stamp, answer),
            Reply::ComposeSubject {
                composition,
                subject,
            } => self.subject_read(composition, subject),
            Reply::ComposeCheck {
                composition,
                token,
                note,
            } => self.check_read(composition, token, note),
            Reply::CalendarSync { stamp, answer } => self.calendar_sync_read(stamp, answer),
            Reply::CalendarOffers(answer) => self.calendar_offers_read(answer),
            Reply::TurnedOn(answer) => self.calendars_turned_on(answer),
            Reply::TurnedOff(answer) => self.calendars_turned_off(answer),
            reply @ Reply::EventDetail { stamp, .. }
                if stamp & calendar_grid::DETAIL_STAMP != 0 =>
            {
                self.grid_detail_reply(reply)
            }
            reply @ (Reply::AgendaPage { .. } | Reply::EventDetail { .. }) => {
                self.calendar_reply(reply)
            }
            Reply::Today {
                stamp,
                needs,
                events,
                orders,
                bills,
                follow_ups,
            } => self.today_read(stamp, needs, events, orders, bills, follow_ups),
            Reply::TodayWhy { stamp, lines } => self.today_why_read(stamp, lines),
            Reply::Coming { stamp, answer } => self.today_coming_read(stamp, answer),
            Reply::TodayOrder { stamp, order } => self.today_order_read(stamp, order),
            Reply::OrderReading { stamp, lines } => self.order_reading_read(stamp, lines),
            Reply::ContactSuggestions(answer) => self.contacts_suggestions_read(answer),
            Reply::FoundMessage { message, row } => self.link_found(message, row, rows),
            Reply::ThreadOf { message, thread } => self.walk_followed(message, thread),
            Reply::DraftBehind { command, draft, .. } => self.draft_behind(command, draft),
            Reply::Forwarded { form, answer } => self.forwarded(form, answer),
            Reply::RepliedToLatest(answer) => self.replied_to_latest(answer),
            _ => Vec::new(),
        }
    }

    pub(crate) fn elsewhere_command(
        &mut self,
        id: CommandId,
        reading: MessageId,
        rows: &dyn Rows,
    ) -> Option<Vec<feed::Step>> {
        let origin = self.surfaces.origin();
        let (at, len) = match origin {
            surfaces::Origin::Filtered => {
                let filtered = self.filtered.as_ref()?;
                (filtered.index_of(reading), filtered.len())
            }
            surfaces::Origin::Digest => {
                let window = self.digest.as_ref()?;
                (window.index_of(reading), window.len())
            }
            surfaces::Origin::List => return None,
        };
        match id {
            CommandId::NextMessage | CommandId::PrevMessage => {
                let by = if id == CommandId::NextMessage { 1 } else { -1 };
                let next = at.map_or(0, |at| at as i64 + by);
                if next < 0 || next >= len as i64 {
                    return Some(Vec::new());
                }
                Some(match origin {
                    surfaces::Origin::Filtered => self.open_filtered(next as usize),
                    _ => self.open_digest_message(next as usize),
                })
            }
            CommandId::OpenMessage => Some(Vec::new()),
            _ if pickers::opens_picker(id) => self.picker_on_message(id, reading, rows),
            _ => {
                let row = self.elsewhere_facts(reading)?;
                self.verbs.command_on(id, &row)
            }
        }
    }

    pub(crate) fn elsewhere_facts(&self, reading: MessageId) -> Option<RowFacts> {
        if let Some(found) = self.hit_facts(reading) {
            return Some(found);
        }
        if let Some(filtered) = &self.filtered
            && let Some(at) = filtered.index_of(reading)
        {
            return filtered.facts(at);
        }
        let window = self.digest.as_ref()?;
        window.facts(window.index_of(reading)?)
    }

    pub(crate) fn elsewhere_said(&self, reading: MessageId) -> Option<(String, String)> {
        if let Some(filtered) = &self.filtered
            && let Some(at) = filtered.index_of(reading)
        {
            return filtered.said(at);
        }
        let window = self.digest.as_ref()?;
        window.said(window.index_of(reading)?)
    }

    pub(crate) fn stamp(&mut self) -> u64 {
        self.stamps += 1;
        self.stamps
    }

    pub(crate) fn ticket(&mut self) -> Ticket {
        self.next_ticket += 1;
        Ticket {
            id: self.next_ticket,
            generation: self.generation,
        }
    }
}
