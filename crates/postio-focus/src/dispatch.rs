//! Top-level input dispatch for `FocusController`.

use crate::*;

impl FocusController {
    pub fn handle(&mut self, input: Input) -> Vec<Effect> {
        self.handle_on(input, &NoRows)
    }

    pub fn handle_on(&mut self, input: Input, rows: &dyn Rows) -> Vec<Effect> {
        let reading = self.surfaces.has(SurfaceKind::Message);
        let raw = rows;
        let through = self.through(raw);
        let rows: &dyn Rows = through.as_ref().map_or(raw, |through| through);
        if let Input::Command(id) = &input
            && let Some(steps) = self.brief_command(*id, rows)
        {
            return self.effects(steps);
        }
        let mut stepped = self.filtered_thread_input(&input);
        if (stepped.is_none() || Self::also_for_the_rest(&input))
            && let Some(steps) = self.thread_input(&input, raw, rows)
        {
            stepped.get_or_insert_with(Vec::new).extend(steps);
        }
        let mut effects = match stepped {
            Some(steps) => {
                let mut effects = self.effects(steps);
                if Self::also_for_the_rest(&input) {
                    effects.extend(self.handle_input(input, rows));
                }
                effects
            }
            None => self.handle_input(input, rows),
        };
        if reading && !self.surfaces.has(SurfaceKind::Message) {
            let steps = self.hit_closed(rows);
            effects.extend(self.effects(steps));
        }
        let steps = self.walk_after(&effects, rows);
        effects.extend(self.effects(steps));
        let steps = self.composer_gone();
        effects.extend(self.effects(steps));
        let footer = self.footer_after(&effects, raw).or_else(|| {
            let respliced = effects.iter().any(|effect| {
                matches!(
                    effect,
                    Effect::Show(Intent::Splice { .. } | Intent::Unsplice { .. })
                )
            });
            let position = self
                .cursor
                .position()
                .filter(|_| respliced && self.walk.is_none() && self.filtered.is_none())?;
            thread_expand::footer_at(self.expansion.as_ref(), position, raw, self.keymap())
        });
        if let Some(footer) = footer {
            effects.push(Effect::Show(Intent::Footer(footer)));
        }
        self.settle_footer(&mut effects, raw);
        effects
    }

    fn also_for_the_rest(input: &Input) -> bool {
        matches!(
            input,
            Input::Event(_) | Input::Reply(_, Reply::ThreadOf { .. })
        )
    }

    fn handle_input(&mut self, input: Input, rows: &dyn Rows) -> Vec<Effect> {
        if let Input::Command(id) = &input {
            if let Some(steps) = self.thread_summary_command(*id, rows) {
                return self.effects(steps);
            }
            if let Some(away) = self.put_thread_summary_away() {
                let mut effects = self.effects(vec![away]);
                effects.extend(self.handle_input(input, rows));
                return effects;
            }
        }
        if let Input::Command(id) = &input
            && let Some(steps) = self.picker_command(*id)
        {
            return self.effects(steps);
        }
        if let Input::Command(id) = &input
            && self.surfaces.top().is_none()
            && let Some(steps) = self.results_command(*id)
        {
            return self.effects(steps);
        }
        match input {
            Input::Command(CommandId::Quit) => vec![Effect::Show(Intent::Quit)],
            Input::Command(CommandId::CloseWindow) => {
                let steps = self.close_window(rows);
                self.effects(steps)
            }
            Input::Command(id) if self.focused == Window::Calendar && self.calendar_popped() => {
                let steps = self.calendar_window_command(id, rows);
                self.effects(steps)
            }
            Input::Command(CommandId::GoToCalendar) if self.calendar_popped() => {
                self.focused = Window::Calendar;
                self.effects(vec![feed::Step::Show(Intent::PresentWindow(
                    Window::Calendar,
                ))])
            }
            Input::Command(id) if self.focused == Window::Composer && self.composer_popped() => {
                let steps = self.composer_window_command(id, rows);
                self.effects(steps)
            }
            Input::Command(CommandId::PopOut)
                if matches!(
                    self.surfaces.top(),
                    Some(SurfaceKind::Calendar | SurfaceKind::Composer)
                ) =>
            {
                let steps = self.pop_out();
                self.effects(steps)
            }
            Input::Command(id @ (CommandId::HistoryBack | CommandId::HistoryForward))
                if self.surfaces.top().is_none() =>
            {
                let steps = self.history_command(id).unwrap_or_default();
                self.effects(steps)
            }
            Input::Command(id) if self.surfaces.top().is_some() => {
                match self.surface_command(id, rows) {
                    Some(steps) => self.effects(steps),
                    None => self.list_command(id, rows),
                }
            }
            // Back's last rung: the surfaces above the list are still the
            // frontend's to close first.
            Input::Command(CommandId::Back) => {
                let steps = self.cursor.clear(self.feed.total());
                self.effects(steps)
            }
            Input::Command(id) => self.list_command(id, rows),
            Input::SurfaceOpened(kind) => {
                let mut steps = Vec::new();
                if kind == SurfaceKind::Composer {
                    steps.extend(self.composer_opened());
                }
                steps.extend(self.surfaces.opened(kind, self.policy.caps.stacking));
                self.forget_closed();
                self.effects(steps)
            }
            Input::Shown(message) => {
                self.shown = message;
                Vec::new()
            }
            Input::SurfaceClosed(kind) => {
                if kind == SurfaceKind::Message {
                    self.shown = None;
                }
                if kind == SurfaceKind::Bar {
                    self.bar.close();
                }
                let mut steps = Vec::new();
                if kind == SurfaceKind::Picker {
                    steps.extend(self.picker_gone(false));
                }
                if kind == SurfaceKind::Composer {
                    self.popped_composer_closed();
                }
                steps.extend(self.surfaces.closed(kind));
                self.forget_closed();
                self.effects(steps)
            }
            Input::ReaderState { more_open, finding } => {
                self.surfaces.reader_state(more_open, finding);
                Vec::new()
            }
            Input::BarRoom(room) => {
                let steps = self.bar_room(room);
                self.effects(steps)
            }
            Input::MatchEdge { forward } => {
                let steps = self.match_edge(forward);
                self.effects(steps)
            }
            Input::Accounts(accounts) => {
                self.compose.set_no_account(accounts.is_empty());
                self.cursor.set_accounts(accounts);
                Vec::new()
            }
            Input::Verb(command) => {
                let total = self.feed.total();
                let steps = self.verbs.send(command, &mut self.cursor, rows, total);
                self.effects(steps)
            }
            Input::Post(command) => {
                let mut steps: Vec<_> = self.step_past_posted(&command, rows).into_iter().collect();
                steps.extend(self.verbs.post(command));
                self.effects(steps)
            }
            Input::ArchiveDigest(delivery) => {
                let steps = self.verbs.archive_digest(delivery);
                self.effects(steps)
            }
            Input::AtTop(at_top) => {
                self.verbs.set_at_top(at_top);
                Vec::new()
            }
            Input::Point(position) => {
                let steps = self.cursor.point(position, rows);
                self.effects(steps)
            }
            Input::Follow => {
                let steps = self.follow_cursor(rows);
                self.effects(steps)
            }
            Input::Pick { position, range } => {
                let total = self.feed.total();
                let steps = self.cursor.pick(position, range, rows, total);
                self.effects(steps)
            }
            // Who the accounts are is true whatever was invalidated since:
            // the list's generation is no stamp on it.
            Input::Reply(_, Reply::Accounts(read)) => {
                let steps = self.accounts_read(read);
                self.effects(steps)
            }
            // The surfaces' answers carry their own stamps: a list replaced
            // under them does not make them stale.
            Input::Reply(
                _,
                reply @ (Reply::FilteredTabs(_)
                | Reply::Filtered { .. }
                | Reply::SweepPreview(_)
                | Reply::DigestRead { .. }
                | Reply::ThreadSummary { .. }
                | Reply::CaughtUp { .. }
                | Reply::ModelInput { .. }
                | Reply::Unsubscribed(_)
                | Reply::DigestPreview { .. }
                | Reply::LikeThis { .. }
                | Reply::EventOffer { .. }
                | Reply::ContactOffer { .. }
                | Reply::ReplySuggested { .. }
                | Reply::ReplyTranslated { .. }
                | Reply::Rewritten { .. }
                | Reply::RuleSaved { .. }
                | Reply::DigestWaiting { .. }
                | Reply::DigestRuleDeleted { .. }
                | Reply::Vault { .. }
                | Reply::Captured { .. }
                | Reply::ContactGlance { .. }
                | Reply::ContactsOverview(_)
                | Reply::Today { .. }
                | Reply::TodayWhy { .. }
                | Reply::Coming { .. }
                | Reply::TodayOrder { .. }
                | Reply::OrderReading { .. }
                | Reply::AgendaPage { .. }
                | Reply::EventDetail { .. }
                | Reply::CalendarRange { .. }
                | Reply::ComposeSubject { .. }
                | Reply::ComposeCheck { .. }
                | Reply::EventConflict(_)
                | Reply::ConflictResolved(_)
                | Reply::Calendars { .. }
                | Reply::WorkHours(_)
                | Reply::Invitees { .. }
                | Reply::CalendarSync { .. }
                | Reply::CalendarOffers(_)
                | Reply::TurnedOn(_)
                | Reply::TurnedOff(_)
                | Reply::ContactsPage { .. }
                | Reply::ContactsFiltered { .. }
                | Reply::ContactCard { .. }
                | Reply::ContactGroups(_)
                | Reply::ContactReview(_)
                | Reply::ContactPosition { .. }
                | Reply::ContactMergeOf(_)
                | Reply::ContactSeen(_)
                | Reply::ContactSuggestions(_)
                | Reply::FoundMessage { .. }
                | Reply::ThreadOf { .. }
                | Reply::DraftBehind { .. }
                | Reply::Proposals(_)
                | Reply::ProposalReview { .. }
                | Reply::ProposalAccepted { .. }
                | Reply::ProposalDismissed { .. }
                | Reply::Forwarded { .. }
                | Reply::RepliedToLatest(_)),
            ) => {
                let steps = self.surface_reply(reply, rows);
                self.effects(steps)
            }
            Input::Reply(
                _,
                reply @ (Reply::ResultsPage { .. }
                | Reply::ResultsPassages { .. }
                | Reply::Files { .. }
                | Reply::People { .. }
                | Reply::EventSearch { .. }
                | Reply::AttachmentCopy { .. }
                | Reply::QuickLookMatches { .. }
                | Reply::Facets { .. }
                | Reply::Relaxations { .. }),
            ) => {
                let steps = self.results_reply(reply);
                self.effects(steps)
            }
            Input::Reply(ticket, _) if ticket.generation != self.generation => Vec::new(),
            Input::Reply(_, Reply::FocusCounts(Ok(counts))) => {
                let before = self.counts.replace(counts);
                let mut steps = vec![feed::Step::Show(Intent::Counts(counts))];
                steps.extend(self.bar.filtered_counted(
                    before.map(|before| before.filtered_today),
                    counts.filtered_today,
                ));
                steps.extend(self.show_empty());
                steps.extend(self.proposals_counted());
                self.effects(steps)
            }
            Input::Reply(_, Reply::FocusCounts(Err(error))) => {
                tracing::debug!(%error, "focus counts unavailable");
                Vec::new()
            }
            Input::Reply(_, Reply::Opened(opened)) => {
                self.compose.set_no_account(opened.accounts.is_empty());
                self.cursor.set_accounts(opened.accounts.clone());
                let mut steps = self.feed.opened(opened);
                if !steps.is_empty() {
                    steps.extend(self.calendar_sync_first_read());
                }
                self.effects(steps)
            }
            Input::Reply(
                _,
                Reply::Page {
                    page,
                    stamp,
                    start,
                    count,
                    answer,
                },
            ) => {
                let steps = self.feed.page(page, stamp, start, count, answer);
                self.effects(steps)
            }
            Input::Reply(_, Reply::Surfaced(surfaced)) => {
                let steps = self.feed.resurfaced(surfaced);
                self.rereading(&steps, rows);
                self.effects(steps)
            }
            Input::Reply(_, Reply::ThreadRead { .. }) => Vec::new(),
            Input::Reply(_, Reply::LastPlace(place)) => {
                let steps = self.resumed(place, rows);
                self.effects(steps)
            }
            Input::Reply(_, Reply::Noted) => Vec::new(),
            Input::Reply(_, Reply::Sent(result)) => {
                if let Err(error) = result {
                    tracing::warn!(%error, "Focus could not send a command");
                }
                Vec::new()
            }
            Input::Reply(
                _,
                reply @ (Reply::Places(_)
                | Reply::Conversations { .. }
                | Reply::BarEvents { .. }
                | Reply::Passages { .. }
                | Reply::Suggest { .. }
                | Reply::SuggestedQuery { .. }
                | Reply::AskedMail { .. }
                | Reply::LatestFrom { .. }
                | Reply::RecentSearches(_)
                | Reply::SavedCounts(_)
                | Reply::RoleFolder(_)),
            ) => {
                let steps = self.bar_reply(reply, rows);
                self.effects(steps)
            }
            Input::Event(event) => {
                let mut steps = self.verbs.event(&event);
                steps.extend(self.results_heard(&event));
                steps.extend(self.bar.heard(&event));
                steps.extend(self.bar.places_heard(&event));
                steps.extend(self.folder_heard(&event));
                steps.extend(self.feed.event(&event));
                steps.extend(self.walk_heard(&event));
                steps.extend(self.hear_sync(&event));
                steps.extend(self.filtered_event(&event));
                steps.extend(self.contacts_heard(&event));
                steps.extend(self.calendar_heard(&event));
                steps.extend(self.today_heard(&event));
                steps.extend(self.calendar_sync_heard(&event));
                steps.extend(self.contact_popover_heard(&event));
                steps.extend(self.picker_heard(&event));
                steps.extend(self.proposals_heard(&event));
                self.rereading(&steps, rows);
                self.effects(steps)
            }
            Input::Config(config) => {
                self.bar.set_catching_up(
                    config
                        .model_for(postio_config::ModelFeature::CatchUp)
                        .zip(config.model_for(postio_config::ModelFeature::ThreadSummary))
                        .is_some(),
                );
                self.bar.set_asking(
                    config
                        .model_for(postio_config::ModelFeature::AskMail)
                        .is_some(),
                );
                self.bar.set_suggesting(
                    config
                        .model_for(postio_config::ModelFeature::QuerySuggestion)
                        .is_some(),
                );
                self.bar.set_summarising(
                    config
                        .model_for(postio_config::ModelFeature::ThreadSummary)
                        .is_some(),
                );
                let mut steps = self.bar_input(Input::Filtering(config.filtering), rows);
                steps.extend(self.set_config(config));
                self.effects(steps)
            }
            Input::ClockTick(now) => {
                let basis = postio_ui::row::TimeBasis::of(&now);
                let moved = self
                    .time_basis
                    .replace(basis.clone())
                    .is_some_and(|was| was != basis);
                let mut effects = if moved {
                    vec![Effect::Show(Intent::TimesChanged)]
                } else {
                    Vec::new()
                };
                let mut steps = self.throttle_tick();
                steps.extend(self.today_ticked(&now));
                effects.extend(self.effects(steps));
                effects
            }
            Input::HourCycle(cycle) => {
                if postio_ui::times::hour_cycle() == cycle {
                    return Vec::new();
                }
                postio_ui::times::set_hour_cycle(cycle);
                vec![Effect::Show(Intent::TimesChanged)]
            }
            Input::Clock(clock) => {
                self.pickers.clock = clock.clone();
                self.bar.set_clock(clock);
                Vec::new()
            }
            Input::PickerTyped { text } => {
                let steps = self.picker_typed(text);
                self.effects(steps)
            }
            Input::PickerChoose(token) => {
                let steps = self.picker_choose(token);
                self.effects(steps)
            }
            Input::PickerToggle(token) => {
                let steps = self.picker_toggle(token);
                self.effects(steps)
            }
            Input::SendQueued { draft, at } => {
                self.compose.drop_checks();
                let text = match at {
                    Some(_) => postio_ui::sending::SEND_SCHEDULED,
                    None => postio_ui::sending::QUEUED_TO_SEND,
                };
                let effects = self.effects(vec![feed::Step::Show(Intent::Toast {
                    text: text.to_owned(),
                    kind: ToastKind::Completed {
                        undoable: true,
                        seconds: None,
                    },
                })]);
                // After its own toast, which would otherwise replace it.
                self.toast_undo = Some(draft);
                effects
            }
            Input::Reply(
                _,
                reply @ (Reply::Labels { .. }
                | Reply::LabelCreated { .. }
                | Reply::FolderAsked { .. }
                | Reply::FolderCreated { .. }
                | Reply::Folders { .. }),
            ) => {
                let steps = self.picker_reply(reply);
                self.effects(steps)
            }
            Input::Keymap(keymap) => {
                let steps = self.set_keymap(keymap);
                self.effects(steps)
            }
            Input::TodayPoint(index) => {
                let steps = self.today_point(index);
                self.effects(steps)
            }
            Input::FilteredPoint(index) => {
                let steps = self.filtered_point(index);
                self.effects(steps)
            }
            Input::FilteredPick { position, range } => {
                let steps = self.filtered_pick(position, range);
                self.effects(steps)
            }
            Input::FilteredMore => {
                let steps = self.filtered_more();
                self.effects(steps)
            }
            Input::DigestPoint(index) => {
                let steps = self.digest_point(index);
                self.effects(steps)
            }
            Input::DigestReference(index) => {
                let steps = self.digest_reference(index);
                self.effects(steps)
            }
            Input::Confirmed(token) => {
                let steps = self
                    .rules_confirmed(token)
                    .unwrap_or_else(|| self.confirmed(token));
                self.effects(steps)
            }
            Input::RulesPoint(index) => {
                let steps = self.rules_point(index);
                self.effects(steps)
            }
            Input::SuggestReply { draft } => {
                let steps = self.suggestion_asked(draft);
                self.effects(steps)
            }
            Input::TranslateReply { draft } => {
                let steps = self.translation_asked(draft);
                self.effects(steps)
            }
            Input::Rewrite {
                style,
                text,
                selection,
            } => {
                let steps = self.rewrite_asked(style, text, selection);
                self.effects(steps)
            }
            Input::UseChoice(at) => {
                let steps = self.suggestion_used(at);
                self.effects(steps)
            }
            Input::EditRule { name } => {
                let steps = self.edit_rule(&name);
                self.effects(steps)
            }
            input @ (Input::RuleQuery { .. }
            | Input::RuleMatchInstead
            | Input::RuleLikeThis
            | Input::RuleSchedule(_)
            | Input::RuleCreate) => {
                let steps = self.rule_input(input);
                self.effects(steps)
            }
            input @ (Input::CaptureTyped { .. }
            | Input::CaptureDue(_)
            | Input::CaptureFilter { .. }
            | Input::CaptureProject(_)) => {
                let steps = self.capture_input(input);
                self.effects(steps)
            }
            Input::OpenLink(uri) => {
                let steps = self.open_link(&uri);
                self.effects(steps)
            }
            Input::ThreadMenuPick(id) => {
                let steps = self.thread_menu_pick(id, rows);
                self.effects(steps)
            }
            Input::Outline(input) => {
                let steps = self.outline_input(input, rows);
                self.effects(steps)
            }
            Input::ThreadBarChipClicked(index) => {
                let steps = self.chip_clicked(index);
                self.effects(steps)
            }
            Input::ThreadBarMoreClicked { from } => {
                let steps = self.more_chip_clicked(from);
                self.effects(steps)
            }
            Input::ForwardFormClicked(form) => {
                let steps = self.forward_form_chosen(form);
                self.effects(steps)
            }
            Input::CodeCopied => self.effects(vec![feed::Step::Show(Intent::Toast {
                text: postio_ui::focus_row::CODE_COPIED.to_owned(),
                kind: ToastKind::Notice,
            })]),
            Input::ComposerDraft(edit, draft) => {
                let steps = self.composer_draft(edit, draft);
                self.effects(steps)
            }
            Input::ContactPopoverAt(address) => {
                let steps = self.open_contact_popover(Some(address), rows);
                self.effects(steps)
            }
            Input::ContactsTab(tab) => {
                let steps = self.contacts_tab(tab);
                self.effects(steps)
            }
            Input::ContactsFilterTyped(text) => {
                let steps = self.contacts_filter_typed(text);
                self.effects(steps)
            }
            Input::QuickAddAt { day, minute } => {
                let steps = self.quick_open_at(day, minute);
                self.effects(steps)
            }
            Input::QuickAddTyped(text) => {
                let steps = self.quick_typed(text);
                self.effects(steps)
            }
            Input::QuickAddNextCalendar => {
                let steps = self.quick_next_calendar();
                self.effects(steps)
            }
            Input::EventEditorTyped { field, text } => {
                let steps = self.editor_typed(field, text);
                self.effects(steps)
            }
            Input::EventEditorScope(scope) => {
                let steps = self.editor_scope(scope);
                self.effects(steps)
            }
            Input::EventEditorNextOffer => {
                let steps = self.editor_next_offer();
                self.effects(steps)
            }
            Input::EventEditorTellGuests(on) => {
                let steps = self.editor_tell_guests(on);
                self.effects(steps)
            }
            Input::WindowFocused(window) => {
                let steps = self.window_focused(window);
                self.effects(steps)
            }
            Input::CalendarPoint(row) => {
                let steps = self.calendar_point(row);
                self.effects(steps)
            }
            Input::CalendarWidth(width) => {
                let steps = self.grid_width(width);
                self.effects(steps)
            }
            Input::CalendarPick(key) => {
                let steps = self.grid_pick(key);
                self.effects(steps)
            }
            Input::CalendarPickDay(day) => {
                let steps = self.grid_pick_day(day);
                self.effects(steps)
            }
            Input::CalendarEventDropped { event, day, minute } => {
                let steps = self.grid_dropped(event, day, minute);
                self.effects(steps)
            }
            Input::CalendarEventStretched { event, minutes } => {
                let steps = self.grid_stretched(event, minutes);
                self.effects(steps)
            }
            Input::CalendarOpenMail(message) => {
                let steps = self.grid_open_mail(message);
                self.effects(steps)
            }
            Input::ConflictPick(row, side) => {
                let steps = self.conflict_pick(row, side);
                self.effects(steps)
            }
            Input::ContactsPoint(index) => {
                let steps = self.contacts_point(index);
                self.effects(steps)
            }
            Input::ContactEditChange(change) => {
                let steps = self.contact_edit_changed(change);
                self.effects(steps)
            }
            Input::ContactSplit(address) => {
                let steps = self.contact_split(&address);
                self.effects(steps)
            }
            Input::ContactMergeKeep(index) => {
                let steps = self.contact_merge_keep(index as usize);
                self.effects(steps)
            }
            Input::ContactsImported { made, touched } => {
                let steps = self.contacts_imported(made, touched);
                self.effects(steps)
            }
            Input::ContactCardSwitch(index) => {
                let steps = self.contact_card_switch(index);
                self.effects(steps)
            }
            Input::CalendarWorkHoursSet(typed) => {
                let steps = self.work_hours_typed(typed);
                self.effects(steps)
            }
            Input::CalendarsSettingsOpened => {
                self.grids.calendars.settings_open = true;
                let mut steps = self.read_calendars();
                steps.push(feed::Step::Ask(Request::CalendarOffers));
                self.effects(steps)
            }
            Input::ReminderOpened { event, starts } => {
                let steps = self.reminder_opened(event, starts);
                self.effects(steps)
            }
            Input::ReminderSnoozed { event, starts, due } => {
                self.effects(vec![feed::Step::Ask(Request::SnoozeReminder {
                    event,
                    starts,
                    due,
                })])
            }
            Input::CalendarReminderSet { calendar, minutes } => {
                self.effects(vec![feed::Step::Ask(Request::SetCalendarReminder {
                    calendar,
                    minutes,
                })])
            }
            Input::CalendarsTurnOff(account) => {
                self.effects(vec![feed::Step::Ask(Request::TurnOffCalendars(account))])
            }
            Input::CalendarAccountsOpened(account) => {
                let steps = self.calendar_accounts_opened(account);
                self.effects(steps)
            }
            Input::CalendarAccountsClosed => {
                let steps = self.calendar_accounts_closed();
                self.effects(steps)
            }
            Input::CalendarAccountPicked(at) => {
                let steps = self.calendar_account_picked(at);
                self.effects(steps)
            }
            Input::CalendarAccountTyped { field, text } => {
                let steps = self.calendar_account_typed(field, text);
                self.effects(steps)
            }
            Input::CalendarAccountConnect => {
                let steps = self.calendar_account_connect();
                self.effects(steps)
            }
            Input::CalendarAccountAction(action) => {
                let steps = self.calendar_account_action(action);
                self.effects(steps)
            }
            Input::CalendarsSettingsClosed => {
                self.grids.calendars.settings_open = false;
                Vec::new()
            }
            Input::CalendarsSyncNow => {
                let stamp = self.next_sync_stamp();
                self.effects(vec![feed::Step::Ask(Request::SyncCalendarsNow { stamp })])
            }
            Input::CalendarShownSet { calendar, shown } => {
                self.effects(vec![feed::Step::Ask(Request::SetCalendarShown {
                    calendar,
                    shown,
                })])
            }
            Input::CalendarDefaultSet {
                calendar,
                default_for,
            } => self.effects(vec![feed::Step::Ask(Request::SetCalendarDefault {
                calendar,
                default_for,
            })]),
            Input::ContactsSettingsOpened => {
                let steps = self.contacts_settings_opened();
                self.effects(steps)
            }
            Input::ContactsSuggestion(index) => {
                let steps = self.contacts_suggestion_clicked(index);
                self.effects(steps)
            }
            Input::ContactArrival(arrival) => {
                let steps = self.contact_arrival_picked(arrival, rows);
                self.effects(steps)
            }
            Input::ComposerEdited => {
                let steps = self.composer_edited();
                self.effects(steps)
            }
            Input::DraftSaved { composition, saved } => {
                let steps = self.draft_saved(composition, saved);
                self.effects(steps)
            }
            Input::Timer(token) if token == feed::THREAD_REFRESH_TIMER => {
                let steps = self.feed.thread_refresh_due();
                self.rereading(&steps, rows);
                self.effects(steps)
            }
            Input::Timer(calendar_grid::NOW_TIMER) => {
                let steps = self.grid_tick();
                self.effects(steps)
            }
            Input::Timer(token) if surfaces::is_reader_timer(token) => {
                self.surfaces.timed_out(token);
                Vec::new()
            }
            Input::Timer(token) => {
                let steps = self.timer(token);
                self.effects(steps)
            }
            input @ (Input::SearchEdit(_)
            | Input::SearchPopover(_)
            | Input::PopoverToggle { .. }
            | Input::PopoverFilter(_)
            | Input::PopoverDone { .. }
            | Input::DateWords(_)
            | Input::DatePreset(_)
            | Input::ResultsTab(_)
            | Input::ResultsOrder(_)
            | Input::ResultsPoint(_)
            | Input::ResultsOpen(_)
            | Input::FileCopyDone
            | Input::SaveSearchAs { .. }) => {
                let steps = self.results_input(input);
                self.effects(steps)
            }
            input @ (Input::Typed { .. }
            | Input::BarRun(_)
            | Input::BarTab
            | Input::SearchHighlighted(_)
            | Input::SearchForget(_)
            | Input::SearchExclude(_)
            | Input::OpenPlace(_)
            | Input::PlaceVerb { .. }
            | Input::RenameFolderTo { .. }
            | Input::PickerVerb { .. }
            | Input::PickerRenameTo { .. }
            | Input::PlacesShown(_)
            | Input::SavedSearches(_)
            | Input::SearchSaved(_)
            | Input::Filtering(_)) => {
                let steps = self.bar_input(input, rows);
                self.effects(steps)
            }
        }
    }
}
