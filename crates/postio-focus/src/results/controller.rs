use postio_core::CommandId;
use postio_model::MessageId;
use postio_search::ParsedQuery;
use postio_search::query::{Clause, Filter};
use postio_search::results::{ConversationOrder, ResultsTab};
use postio_ui::search_view::{self as words, FilterKind};

use super::*;
use crate::feed::Step;
use crate::history::{Entry, Snapshot};
use crate::{Effect, FocusController, Input, Intent, Reply, Request, SurfaceKind};

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ResultsAim {
    Targets {
        aims: Vec<postio_core::MessageTarget>,
        conversations: usize,
    },
    Matching {
        query: ParsedQuery,
        except: Vec<MessageId>,
    },
}

pub(crate) fn results_send(command: postio_core::Command, aim: ResultsAim) -> Request {
    match aim {
        ResultsAim::Targets { aims, .. } => Request::Send {
            command,
            aims,
            everything: None,
        },
        ResultsAim::Matching { query, except } => Request::Send {
            command,
            aims: Vec::new(),
            everything: Some(crate::Everything {
                accounts: Vec::new(),
                except,
                query: Some(query),
            }),
        },
    }
}

pub(crate) fn show(view: ResultsView) -> Step {
    Step::Show(Intent::ShowResults(Box::new(view)))
}

const RESULTS_KEYS: [CommandId; 34] = [
    CommandId::NextMessage,
    CommandId::PrevMessage,
    CommandId::FirstMessage,
    CommandId::LastMessage,
    CommandId::ToggleSelection,
    CommandId::SelectAll,
    CommandId::OpenMessage,
    CommandId::Back,
    CommandId::HistoryBack,
    CommandId::HistoryForward,
    CommandId::ResultsConversations,
    CommandId::ResultsFiles,
    CommandId::ResultsPeople,
    CommandId::ResultsEvents,
    CommandId::FilterFrom,
    CommandId::FilterTo,
    CommandId::FilterDate,
    CommandId::FilterAnywhere,
    CommandId::FilterLabel,
    CommandId::ToggleResultOrder,
    CommandId::ToggleHasAction,
    CommandId::SaveSearch,
    CommandId::StepRangeBack,
    CommandId::StepRangeForward,
    CommandId::QuickLook,
    CommandId::NextMatch,
    CommandId::PrevMatch,
    CommandId::PickRelaxation1,
    CommandId::PickRelaxation2,
    CommandId::PickRelaxation3,
    CommandId::PickRelaxation4,
    CommandId::SaveFile,
    CommandId::ExpandThread,
    CommandId::CollapseThread,
];

pub(crate) fn results_key(id: CommandId) -> bool {
    RESULTS_KEYS.contains(&id)
        || id == CommandId::ContactPopover
        || matches!(
            id,
            CommandId::Reply | CommandId::ReplyAll | CommandId::Forward
        )
        || postio_ui::focus_target::dispatch(id).is_some()
        || crate::pickers::opens_picker(id)
}

impl FocusController {
    pub fn in_results(&self) -> bool {
        self.results.is_some()
    }

    pub(crate) fn results_query(&self) -> Option<String> {
        self.results.as_ref().map(|results| results.query.clone())
    }

    pub fn result_count(&self) -> u64 {
        self.results.as_ref().map_or(0, Results::rows)
    }

    pub fn result_row(&self, position: u64) -> Option<ResultRow> {
        let words = self.results_words();
        self.results.as_ref()?.row(position, &words)
    }

    pub fn result_row_of(&self, message: MessageId) -> Option<ResultRow> {
        let position = self.results.as_ref()?.position_of(message)?;
        self.result_row(position)
    }

    pub fn result_file(&self, position: u64) -> Option<FileCard> {
        let words = self.results_words();
        self.results.as_ref()?.file_card(position, &words)
    }

    pub fn result_person(&self, position: u64) -> Option<PersonRow> {
        let words = self.results_words();
        self.results.as_ref()?.person_row(position, &words)
    }

    pub fn results_wanted(&mut self, position: u64) -> Vec<Effect> {
        let steps = match self.results.as_mut() {
            Some(results) => results.wanted(position),
            None => Vec::new(),
        };
        self.effects(steps)
    }

    pub(super) fn results_words(&self) -> Words<'_> {
        Words {
            keymap: self.bar.keymap(),
            now: self.bar.now(),
            folders: self.bar.folders(),
            owners: self.bar.owners(),
        }
    }

    fn draw_results(&self) -> Vec<Step> {
        let Some(results) = &self.results else {
            return Vec::new();
        };
        let words = self.results_words();
        vec![
            show(results.view(&words)),
            Step::Show(Intent::Query(self.query_view())),
        ]
    }

    fn query_view(&self) -> QueryView {
        let lookup = |address: &str| self.bar.name_for(address);
        let names = QueryNames { lookup: &lookup };
        let Some(results) = self.results.as_ref() else {
            return QueryView {
                chips: Vec::new(),
                words: String::new(),
                hint: String::new(),
                hint_key: None,
                ringed: false,
                buttons: Vec::new(),
            };
        };
        let mut view = results.query_view(self.bar.now().date(), &names);
        for button in &mut view.buttons {
            button.key = filter_command(button.kind)
                .and_then(|command| postio_ui::hints::key(self.bar.keymap(), command));
        }
        view.ringed = results.found_nothing();
        if results.can_clear_filters()
            && let Some(key) = postio_ui::hints::key(self.bar.keymap(), CommandId::BackToWords)
        {
            view.hint = words::CLEARS_FILTERS.to_owned();
            view.hint_key = Some(key);
        }
        view
    }

    fn draw_no_results(&self) -> Vec<Step> {
        let lookup = |address: &str| self.bar.name_for(address);
        let names = QueryNames { lookup: &lookup };
        self.results
            .as_ref()
            .and_then(|results| {
                results.no_results_view(self.bar.keymap(), self.bar.now().date(), &names)
            })
            .map(|view| Step::Show(Intent::Relaxations(Some(Box::new(view)))))
            .into_iter()
            .collect()
    }

    fn pick_way_out(&mut self, at: usize) -> Vec<Step> {
        let Some(query) = self
            .results
            .as_ref()
            .and_then(|results| results.way_out(at))
        else {
            return Vec::new();
        };
        let stamp = self.stamp();
        let parsed = self.bar.lower(&query);
        let Some(results) = self.results.as_mut() else {
            return Vec::new();
        };
        results.set_query(query, parsed);
        let asks = results.again(stamp);
        let mut steps = self.close_quick_look();
        steps.push(Step::Show(Intent::Query(self.query_view())));
        steps.extend(asks);
        steps
    }

    fn way_out_moved(&mut self, by: i64) -> Vec<Step> {
        if !self
            .results
            .as_mut()
            .is_some_and(|results| results.step_way_out(by))
        {
            return Vec::new();
        }
        let mut steps = self.draw_no_results();
        steps.push(Step::Show(Intent::Query(self.query_view())));
        steps
    }

    fn here(&self) -> Entry {
        match &self.results {
            Some(results) => Entry::Results(results.snapshot()),
            None => Entry::Inbox,
        }
    }

    pub(crate) fn show_all_results(&mut self) -> Vec<Step> {
        let Some(typed) = self.bar.search_words().map(str::to_owned) else {
            return Vec::new();
        };
        let leaving = self.here();
        self.history.visit(leaving);
        let parsed = self.bar.lower(&typed);
        let query = spelled(&parsed);
        let order = Results::default_order(&parsed);
        let remembered = self.bar.remember();
        let from_calendar = self.policy.caps.calendar && self.surfaces.has(SurfaceKind::Calendar);
        let mut steps = self.dismiss_bar(true);
        steps.extend(self.leave_calendar());
        steps.extend(self.open_results(Snapshot {
            query,
            tab: if from_calendar {
                ResultsTab::Events
            } else {
                ResultsTab::Conversations
            },
            order,
            cursor: None,
            checked: Vec::new(),
            all: false,
        }));
        if let Some(step) = remembered {
            if let Some(results) = self.results.as_mut() {
                results.remembered = true;
            }
            steps.push(step);
        }
        steps
    }

    fn open_results(&mut self, snapshot: Snapshot) -> Vec<Step> {
        let mut steps = Vec::new();
        if self.results.as_ref().is_some_and(Results::found_nothing) {
            steps.push(Step::Show(Intent::Relaxations(None)));
        }
        let parsed = self.bar.lower(&snapshot.query);
        let stamp = self.stamp();
        let mut results = Results::new(snapshot.query, parsed, snapshot.tab, snapshot.order, stamp);
        results.cursor = snapshot.cursor;
        results.checked = snapshot.checked;
        results.all = snapshot.all;
        results.events.wanted = self.policy.caps.calendar;
        let asks = results.asks();
        self.results = Some(results);
        steps.extend(self.draw_results());
        steps.extend(asks);
        steps
    }

    fn show_inbox(&mut self) -> Vec<Step> {
        let mut steps = self.close_quick_look();
        self.results = None;
        steps.push(Step::Show(Intent::LeaveResults));
        steps.extend(self.cursor.redraw(self.feed.total()));
        steps.extend(self.remember_list());
        steps
    }

    fn show_entry(&mut self, entry: Entry) -> Vec<Step> {
        let mut steps = self.close_quick_look();
        if self
            .results
            .as_ref()
            .is_some_and(|results| results.popover.is_some())
        {
            steps.push(Step::Show(Intent::Popover(None)));
        }
        steps.extend(match entry {
            Entry::Inbox => self.show_inbox(),
            Entry::Results(snapshot) => self.open_results(snapshot),
        });
        steps
    }

    pub(crate) fn history_command(&mut self, id: CommandId) -> Option<Vec<Step>> {
        let here = self.here();
        let to = match id {
            CommandId::HistoryBack => self.history.back(here),
            CommandId::HistoryForward => self.history.forward(here),
            _ => return None,
        };
        Some(to.map(|entry| self.show_entry(entry)).unwrap_or_default())
    }

    /// `None` hands it on to the list's table (`/`, `c`, `?`, the palette).
    pub(crate) fn results_command(&mut self, id: CommandId) -> Option<Vec<Step>> {
        if let Some(steps) = self.files_command(id) {
            return Some(steps);
        }
        if let Some(steps) = self.people_command(id) {
            return Some(steps);
        }
        if let Some(steps) = self.events_command(id) {
            return Some(steps);
        }
        if let Some(steps) = self.quick_look_command(id) {
            return Some(steps);
        }
        if id == CommandId::ContactPopover {
            let address = self.results.as_ref()?.cursor_sender();
            return Some(
                address
                    .map(|address| self.open_contact_popover(Some(address), &crate::cursor::NoRows))
                    .unwrap_or_default(),
            );
        }
        let results = self.results.as_mut()?;
        if results.found_nothing() {
            let steps = match id {
                CommandId::NextMessage | CommandId::PrevMessage => {
                    Some(self.way_out_moved(if id == CommandId::NextMessage { 1 } else { -1 }))
                }
                CommandId::FirstMessage => Some(self.way_out_moved(i64::MIN / 2)),
                CommandId::LastMessage => Some(self.way_out_moved(i64::MAX / 2)),
                CommandId::OpenMessage => {
                    let at = results.none.as_ref().map_or(0, |none| none.focus);
                    Some(self.pick_way_out(at))
                }
                CommandId::BackToWords if results.can_clear_filters() => {
                    Some(self.results_edit(postio_search::edit::Edit::ClearFilters))
                }
                _ => None,
            };
            if steps.is_some() {
                return steps;
            }
        }
        let results = self.results.as_mut()?;
        let steps = match id {
            CommandId::PickRelaxation1 => self.pick_way_out(0),
            CommandId::PickRelaxation2 => self.pick_way_out(1),
            CommandId::PickRelaxation3 => self.pick_way_out(2),
            CommandId::PickRelaxation4 => self.pick_way_out(3),
            CommandId::NextMessage | CommandId::PrevMessage => {
                let by = if id == CommandId::NextMessage { 1 } else { -1 };
                self.results_step(by)
            }
            CommandId::FirstMessage => self.results_step(i64::MIN / 2),
            CommandId::LastMessage => self.results_step(i64::MAX / 2),
            CommandId::ExpandThread => self.expand_result(),
            CommandId::CollapseThread => self.collapse_result(),
            // A conversation can be drawn twice -- a Top hit and its
            // month's row -- so every row redraws, which the toolkit does
            // for the ones on screen.
            CommandId::ToggleSelection => {
                if results.toggle_checked() {
                    self.redraw_checks()
                } else {
                    Vec::new()
                }
            }
            CommandId::SelectAll => {
                results.check_all();
                self.redraw_checks()
            }
            CommandId::Back if results.popover.is_some() => self.popover_done(false),
            CommandId::Back => {
                if !results.any_checked() {
                    let here = self.here();
                    self.history.home(here);
                    return Some(self.show_inbox());
                }
                results.clear_checked();
                self.redraw_checks()
            }
            CommandId::HistoryBack | CommandId::HistoryForward => {
                return self.history_command(id);
            }
            CommandId::ResultsConversations => self.results_tab(ResultsTab::Conversations),
            CommandId::ResultsFiles => self.results_tab(ResultsTab::Files),
            CommandId::ResultsPeople => self.results_tab(ResultsTab::People),
            CommandId::ResultsEvents if results.events.wanted => {
                self.results_tab(ResultsTab::Events)
            }
            CommandId::FilterFrom
            | CommandId::FilterTo
            | CommandId::FilterDate
            | CommandId::FilterAnywhere
            | CommandId::FilterLabel => {
                match FilterKind::ALL
                    .into_iter()
                    .find(|kind| filter_command(*kind) == Some(id))
                {
                    Some(kind) => self.open_popover(kind),
                    None => Vec::new(),
                }
            }
            CommandId::ToggleResultOrder => {
                let order = match results.order {
                    ConversationOrder::BestMatch => ConversationOrder::Newest,
                    _ => ConversationOrder::BestMatch,
                };
                self.results_order(order)
            }
            CommandId::ToggleHasAction => {
                self.results_edit(postio_search::edit::Edit::Toggle(Filter::HasAction))
            }
            CommandId::SaveSearch => self
                .save_view()
                .map(|view| vec![Step::Show(Intent::SavePopover(Some(Box::new(view))))])
                .unwrap_or_default(),
            CommandId::StepRangeBack | CommandId::StepRangeForward => {
                let today = self.bar.now().date();
                let back = id == CommandId::StepRangeBack;
                match results.stepped(back, today) {
                    Some((after, before)) => {
                        self.results_edit(postio_search::edit::Edit::SetDates { after, before })
                    }
                    None => Vec::new(),
                }
            }
            CommandId::OpenMessage => self.open_result(),
            CommandId::Reply | CommandId::ReplyAll | CommandId::Forward => {
                let kind = match id {
                    CommandId::Reply => crate::ComposerKind::Reply,
                    CommandId::ReplyAll => crate::ComposerKind::ReplyAll,
                    _ => crate::ComposerKind::Forward {
                        form: postio_model::ForwardForm::This,
                    },
                };
                match results.cursor_message() {
                    Some((message, _)) => self.write(kind, Some(message)),
                    None => Vec::new(),
                }
            }
            _ if crate::pickers::opens_picker(id) => self.picker_on_results(id).unwrap_or_default(),
            // A verb on nothing (Undo, Refresh) goes on to the list's path, which sends it as it
            // is:
            // ⌘Z after archiving a result takes it back.
            _ if matches!(
                postio_ui::focus_target::dispatch(id),
                Some(postio_ui::focus_target::Dispatch::OnMail(_))
            ) =>
            {
                self.results_verb(id)
            }
            _ => return None,
        };
        Some(steps)
    }

    /// Search spans every folder, so an archived result still matches; the focus ring stays where
    /// it was.
    pub(crate) fn results_heard(&mut self, event: &postio_core::Event) -> Vec<Step> {
        if let postio_core::Event::SearchRefined { query } = event {
            return match self.results.as_mut() {
                Some(results) if results.parsed.input() == query => results.refined(),
                _ => Vec::new(),
            };
        }
        if !matches!(
            event,
            postio_core::Event::ActionCompleted { .. }
                | postio_core::Event::UndoPerformed { .. }
                | postio_core::Event::MessagesChanged { .. }
        ) {
            return Vec::new();
        }
        let stamp = self.stamp();
        match self.results.as_mut() {
            Some(results) if results.frame.is_none() && results.asked.contains(&0) => {
                results.stale = true;
                Vec::new()
            }
            Some(results) => results.again(stamp),
            None => Vec::new(),
        }
    }

    pub(crate) fn clear_results_checks(&mut self) -> Vec<Step> {
        match self.results.as_mut() {
            Some(results) if results.any_checked() => {
                results.clear_checked();
                self.redraw_checks()
            }
            _ => Vec::new(),
        }
    }

    fn save_view(&self) -> Option<SaveView> {
        let results = self.results.as_ref()?;
        if results.query.trim().is_empty() {
            return None;
        }
        let today = self.bar.now().date();
        let query = self.query_view();
        let mut chips: Vec<String> = query
            .chips
            .iter()
            .map(|chip| {
                let not = if chip.excluded { "-" } else { "" };
                format!("{not}{}{}", chip.operator, chip.value)
            })
            .collect();
        if !query.words.trim().is_empty() {
            chips.push(query.words.trim().to_owned());
        }
        let lookup = |address: &str| results.name_of(address);
        let pin_key = postio_ui::command_bar::SAVED
            .get(self.bar.saved_len())
            .and_then(|id| postio_ui::hints::key(self.bar.keymap(), *id));
        let after = results
            .parsed
            .filters()
            .find_map(|clause| match clause.filter {
                postio_search::query::Filter::After(date) if !clause.negated => Some(date),
                _ => None,
            });
        Some(SaveView {
            title: words::SAVE_TITLE.to_owned(),
            name_label: words::SAVE_NAME.to_owned(),
            name: words::save_name(&results.parsed, &lookup),
            chips,
            pin: true,
            pin_label: words::SAVE_PIN.to_owned(),
            pin_note: if pin_key.is_some() {
                words::SAVE_PIN_NOTE.to_owned()
            } else {
                let taken =
                    postio_ui::hints::run(self.bar.keymap(), &postio_ui::command_bar::SAVED, "");
                words::save_pin_note_no_key(taken.as_ref().map(|hint| hint.key.as_str()))
            },
            pin_key,
            notify: false,
            notify_label: words::SAVE_NOTIFY.to_owned(),
            notify_note: words::SAVE_NOTIFY_NOTE.to_owned(),
            rolling: false,
            rolling_label: words::SAVE_ROLLING.to_owned(),
            rolling_note: after.map(|after| words::rolling_note(after, today)),
            cancel: words::SAVE_CANCEL.to_owned(),
            save: words::SAVE.to_owned(),
            save_key: postio_ui::hints::key(self.bar.keymap(), CommandId::OpenMessage),
        })
    }

    fn save_as(&mut self, name: String, pin: bool, notify: bool, rolling: bool) -> Vec<Step> {
        let Some(results) = self.results.as_ref() else {
            return Vec::new();
        };
        let today = self.bar.now().date();
        let name = name.trim();
        let save = crate::SaveSearch {
            query: results.query.clone(),
            name: (!name.is_empty()).then(|| name.to_owned()),
            pin,
            notify,
            dates: if rolling {
                postio_ui::saved_search::Dates::Rolling { today }
            } else {
                postio_ui::saved_search::Dates::Fixed { today }
            },
        };
        self.bar.set_saving(save.clone());
        vec![
            Step::Show(Intent::SavePopover(None)),
            Step::Show(Intent::SaveSearch(save)),
        ]
    }

    fn redraw_checks(&self) -> Vec<Step> {
        let rows = self.results.as_ref().map_or(0, Results::rows);
        let mut steps = self.draw_results();
        steps.push(Step::Show(Intent::ResultsPage {
            first: 0,
            count: rows,
        }));
        steps
    }

    fn results_verb(&mut self, id: CommandId) -> Vec<Step> {
        let Some(postio_ui::focus_target::Dispatch::OnMail(command)) =
            postio_ui::focus_target::dispatch(id)
        else {
            return Vec::new();
        };
        let Some(results) = self.results.as_mut() else {
            return Vec::new();
        };
        if !results.any_checked() {
            return self.result_verb(id);
        }
        let Some(aim) = results.aim() else {
            return Vec::new();
        };
        results.clear_checked();
        let mut steps = vec![Step::Ask(results_send(command, aim))];
        steps.extend(self.redraw_checks());
        steps
    }

    fn result_verb(&mut self, id: CommandId) -> Vec<Step> {
        let Some((message, thread)) = self.results.as_ref().and_then(Results::cursor_message)
        else {
            return Vec::new();
        };
        let row = crate::RowFacts {
            id: message,
            digest: false,
            threads: thread.into_iter().collect(),
            writes: false,
        };
        self.verbs.command_on(id, &row).unwrap_or_default()
    }

    fn quick_look_command(&mut self, id: CommandId) -> Option<Vec<Step>> {
        let results = self.results.as_mut()?;
        let open = results.quick_look.is_some();
        let steps = match id {
            CommandId::QuickLook if open => self.close_quick_look(),
            CommandId::QuickLook => self.look(),
            CommandId::NextMatch | CommandId::PrevMatch => {
                let by = if id == CommandId::NextMatch { 1 } else { -1 };
                if results.step_match(by) {
                    self.draw_quick_look()
                } else {
                    Vec::new()
                }
            }
            _ if !open => return None,
            CommandId::NextMessage
            | CommandId::PrevMessage
            | CommandId::FirstMessage
            | CommandId::LastMessage => {
                let by = match id {
                    CommandId::NextMessage => 1,
                    CommandId::PrevMessage => -1,
                    CommandId::FirstMessage => i64::MIN / 2,
                    _ => i64::MAX / 2,
                };
                let moved = results.step(by);
                let mut steps = cursor_moved(moved);
                if moved.is_some() {
                    steps.extend(self.look());
                }
                steps
            }
            CommandId::OpenMessage => {
                let mut steps = self.close_quick_look();
                steps.extend(self.open_result());
                steps
            }
            CommandId::Back => self.close_quick_look(),
            CommandId::Archive | CommandId::Delete => {
                let mut steps = self.result_verb(id);
                let moved = self.results.as_mut().and_then(|results| results.step(1));
                steps.extend(cursor_moved(moved));
                if moved.is_some() {
                    steps.extend(self.look());
                } else {
                    steps.extend(self.close_quick_look());
                }
                steps
            }
            _ => return None,
        };
        Some(steps)
    }

    pub(super) fn look(&mut self) -> Vec<Step> {
        let stamp = self.stamp();
        let Some(results) = self.results.as_mut() else {
            return Vec::new();
        };
        match results.look(stamp) {
            Some(request) => {
                let mut steps = self.draw_quick_look();
                steps.push(Step::Ask(request));
                steps
            }
            None => self.close_quick_look(),
        }
    }

    fn draw_quick_look(&self) -> Vec<Step> {
        let words = self.results_words();
        self.results
            .as_ref()
            .and_then(|results| results.quick_look_view(&words))
            .map(|view| Step::Show(Intent::QuickLook(Some(Box::new(view)))))
            .into_iter()
            .collect()
    }

    pub(crate) fn close_quick_look(&mut self) -> Vec<Step> {
        let mut steps = self.close_file_copy();
        if let Some(results) = self.results.as_mut()
            && results.quick_look.take().is_some()
        {
            steps.push(Step::Show(Intent::QuickLook(None)));
        }
        steps
    }

    fn open_result(&mut self) -> Vec<Step> {
        let Some(results) = self.results.as_mut() else {
            return Vec::new();
        };
        let Some((message, _)) = results.cursor_message() else {
            return Vec::new();
        };
        let mut walk = results.walk();
        let mut target = message;
        if let Some((child, matches, view)) = results.opened_child() {
            if let Some(entry) = walk.iter_mut().find(|(each, _)| *each == message) {
                entry.0 = child;
            }
            results.opening = Some(matches);
            self.walk_seed = Some(view);
            target = child;
        }
        self.bar.walk(walk);
        self.show_hit(target)
    }

    pub(crate) fn results_follow(&mut self, reading: Option<MessageId>) -> Vec<Step> {
        let Some(results) = self.results.as_mut() else {
            return Vec::new();
        };
        let Some(position) = reading.and_then(|message| results.position_of(message)) else {
            return Vec::new();
        };
        cursor_moved(results.point(position))
    }

    fn results_tab(&mut self, tab: ResultsTab) -> Vec<Step> {
        let Some(results) = self.results.as_mut() else {
            return Vec::new();
        };
        if results.tab == tab {
            return Vec::new();
        }
        results.tab = tab;
        let ask = results.ask_files().into_iter().chain(results.ask_people());
        let ask: Vec<Step> = ask.collect();
        let mut steps = self.close_quick_look();
        steps.extend(self.draw_results());
        steps.extend(ask);
        steps
    }

    /// A verb on mail has no mail here. `None` hands `id` on, to the results' own keys.
    fn people_command(&mut self, id: CommandId) -> Option<Vec<Step>> {
        let results = self.results.as_mut()?;
        if results.tab != ResultsTab::People {
            return None;
        }
        let steps = match id {
            CommandId::NextMessage | CommandId::PrevMessage => {
                cursor_moved(results.step(if id == CommandId::NextMessage { 1 } else { -1 }))
            }
            CommandId::FirstMessage => cursor_moved(results.step(i64::MIN / 2)),
            CommandId::LastMessage => cursor_moved(results.step(i64::MAX / 2)),
            CommandId::OpenMessage => {
                let Some(address) = results.cursor_person().map(|person| person.address.clone())
                else {
                    return Some(Vec::new());
                };
                let query = postio_search::query::spell(&Clause {
                    negated: false,
                    filter: Filter::From(address),
                });
                let leaving = self.here();
                self.history.visit(leaving);
                let order = Results::default_order(&self.bar.lower(&query));
                self.open_results(Snapshot {
                    query,
                    tab: ResultsTab::Conversations,
                    order,
                    cursor: None,
                    checked: Vec::new(),
                    all: false,
                })
            }
            CommandId::ToggleSelection
            | CommandId::SelectAll
            | CommandId::QuickLook
            | CommandId::SaveFile
            | CommandId::NextMatch
            | CommandId::PrevMatch => Vec::new(),
            _ if matches!(
                postio_ui::focus_target::dispatch(id),
                Some(postio_ui::focus_target::Dispatch::OnMail(_))
            ) || crate::pickers::opens_picker(id) =>
            {
                Vec::new()
            }
            _ => return None,
        };
        Some(steps)
    }

    /// A verb on mail has no mail here. `None` hands `id` on, to the results' own keys.
    fn files_command(&mut self, id: CommandId) -> Option<Vec<Step>> {
        let results = self.results.as_mut()?;
        if results.tab != ResultsTab::Files {
            return None;
        }
        let steps = match id {
            CommandId::NextMessage | CommandId::PrevMessage => {
                cursor_moved(results.step(if id == CommandId::NextMessage { 1 } else { -1 }))
            }
            CommandId::FirstMessage => cursor_moved(results.step(i64::MIN / 2)),
            CommandId::LastMessage => cursor_moved(results.step(i64::MAX / 2)),
            CommandId::QuickLook => {
                let previewing = results
                    .copy
                    .as_ref()
                    .is_some_and(|copy| copy.purpose == FilePurpose::Preview);
                if previewing {
                    self.close_file_copy()
                } else {
                    self.copy_file(FilePurpose::Preview)
                }
            }
            CommandId::SaveFile => self.copy_file(FilePurpose::Save),
            CommandId::OpenMessage => {
                let Some(message) = results.cursor_file().map(|file| file.message) else {
                    return Some(Vec::new());
                };
                let walk = results
                    .files
                    .iter()
                    .flatten()
                    .map(|file| (file.message, None))
                    .collect();
                let mut steps = self.close_file_copy();
                self.bar.walk(walk);
                steps.extend(self.show_hit(message));
                steps
            }
            CommandId::Back if results.copy.is_some() => self.close_file_copy(),
            CommandId::ToggleSelection
            | CommandId::SelectAll
            | CommandId::NextMatch
            | CommandId::PrevMatch => Vec::new(),
            _ if matches!(
                postio_ui::focus_target::dispatch(id),
                Some(postio_ui::focus_target::Dispatch::OnMail(_))
            ) || crate::pickers::opens_picker(id) =>
            {
                Vec::new()
            }
            _ => return None,
        };
        Some(steps)
    }

    fn copy_file(&mut self, purpose: FilePurpose) -> Vec<Step> {
        let mut steps = self.close_file_copy();
        let stamp = self.stamp();
        let Some(results) = self.results.as_mut() else {
            return steps;
        };
        let Some(file) = results.cursor_file() else {
            return steps;
        };
        let attachment = file.attachment;
        results.copy = Some(PendingCopy {
            purpose,
            stamp,
            name: file.name.clone(),
            path: None,
        });
        steps.push(Step::Ask(Request::AttachmentCopy {
            attachment,
            purpose,
            stamp,
        }));
        steps
    }

    pub(crate) fn close_file_copy(&mut self) -> Vec<Step> {
        let Some(copy) = self
            .results
            .as_mut()
            .and_then(|results| results.copy.take())
        else {
            return Vec::new();
        };
        let mut steps = Vec::new();
        if let Some(path) = copy.path {
            if copy.purpose == FilePurpose::Preview {
                steps.push(Step::Show(Intent::FileCopy(None)));
            }
            steps.push(Step::Ask(Request::RemoveCopy(path)));
        }
        steps
    }

    /// One that lands for a copy no longer wanted is removed at once.
    fn file_copied(
        &mut self,
        stamp: u64,
        purpose: FilePurpose,
        answer: Result<Option<std::path::PathBuf>, String>,
    ) -> Vec<Step> {
        let path = answer
            .map_err(|error| tracing::debug!(%error, "a file could not be copied"))
            .ok()
            .flatten();
        let wanted = self.results.as_mut().and_then(|results| {
            results.copy.as_mut().filter(|copy| {
                copy.stamp == stamp && copy.purpose == purpose && copy.path.is_none()
            })
        });
        match (wanted, path) {
            (Some(copy), Some(path)) => {
                copy.path = Some(path.clone());
                vec![Step::Show(Intent::FileCopy(Some(FileCopy {
                    path,
                    name: copy.name.clone(),
                    purpose,
                })))]
            }
            (Some(_), None) => {
                if let Some(results) = self.results.as_mut() {
                    results.copy = None;
                }
                vec![Step::Show(Intent::Toast {
                    text: words::file_not_here(self.bar.keymap()),
                    kind: crate::ToastKind::Notice,
                })]
            }
            (None, Some(path)) => vec![Step::Ask(Request::RemoveCopy(path))],
            (None, None) => Vec::new(),
        }
    }

    fn results_order(&mut self, order: ConversationOrder) -> Vec<Step> {
        let stamp = self.stamp();
        let Some(results) = self.results.as_mut() else {
            return Vec::new();
        };
        if results.order == order {
            return Vec::new();
        }
        results.order = order;
        results.cursor = None;
        let asks = results.again(stamp);
        let mut steps = self.close_quick_look();
        steps.extend(asks);
        steps
    }

    fn results_edit(&mut self, edit: postio_search::edit::Edit) -> Vec<Step> {
        let today = self.bar.now().date();
        let stamp = self.stamp();
        let Some(results) = self.results.as_ref() else {
            return Vec::new();
        };
        let query = postio_search::edit::apply(&results.query, edit, today);
        if query == results.query {
            return Vec::new();
        }
        let parsed = self.bar.lower(&query);
        let Some(results) = self.results.as_mut() else {
            return Vec::new();
        };
        results.set_query(query, parsed);
        let asks = results.again(stamp);
        let mut steps = self.close_quick_look();
        steps.push(Step::Show(Intent::Query(self.query_view())));
        steps.extend(self.draw_popover());
        steps.extend(asks);
        steps
    }

    fn draw_popover(&self) -> Option<Step> {
        let today = self.bar.now().date();
        let view = self.results.as_ref()?.popover_view(today)?;
        Some(Step::Show(Intent::Popover(Some(Box::new(view)))))
    }

    fn open_popover(&mut self, kind: FilterKind) -> Vec<Step> {
        if !kind.has_popover() {
            return Vec::new();
        }
        let mut steps = self.close_quick_look();
        if self
            .results
            .as_ref()
            .is_some_and(|results| results.popover.is_some())
        {
            steps.extend(self.popover_done(false));
        }
        let Some(results) = self.results.as_mut() else {
            return steps;
        };
        let field = own_field(kind).filter(|field| {
            results
                .parsed
                .filters()
                .any(|clause| clause.filter.field() == *field)
        });
        let base = match field {
            Some(_) => None,
            None => results.frame.as_ref().map(|frame| Base {
                facets: frame.facets.clone(),
                names: frame.names.clone(),
            }),
        };
        let before = results.query.clone();
        let rest = field.map(|field| without_field(&results.parsed, field));
        let own = rest.as_ref().map(|_| self.stamp());
        let Some(results) = self.results.as_mut() else {
            return steps;
        };
        let tallest = results.tallest_month();
        results.popover = Some(Popover {
            kind,
            before,
            base,
            own,
            filter: String::new(),
            words: String::new(),
            opened_over_tallest: tallest,
        });
        steps.push(Step::Show(Intent::Query(self.query_view())));
        steps.extend(self.draw_popover());
        if let (Some(query), Some(stamp)) = (rest, own) {
            steps.push(Step::Ask(Request::Facets {
                query: self.bar.lower(&query),
                stamp,
            }));
        }
        steps
    }

    /// No words put back the dates it opened on; words that are no date change nothing but what it
    /// says they became.
    fn date_words(&mut self, text: String) -> Vec<Step> {
        let today = self.bar.now().date();
        let Some(results) = self.results.as_mut() else {
            return Vec::new();
        };
        let Some(popover) = results.popover.as_mut() else {
            return Vec::new();
        };
        popover.words = text;
        let dates = if popover.words.trim().is_empty() {
            Some(dates_of(&postio_search::parse(&popover.before, today)))
        } else {
            date_terms(&popover.words, today).map(|(after, before, _)| (after, before))
        };
        match dates {
            Some((after, before)) if (after, before) != results.dates() => {
                self.results_edit(postio_search::edit::Edit::SetDates { after, before })
            }
            _ => self.draw_popover().into_iter().collect(),
        }
    }

    fn date_preset(&mut self, token: u64) -> Vec<Step> {
        let today = self.bar.now().date();
        let presets = words::date_presets(today);
        let Some(preset) = usize::try_from(token).ok().and_then(|at| presets.get(at)) else {
            return Vec::new();
        };
        let Some(popover) = self
            .results
            .as_mut()
            .and_then(|results| results.popover.as_mut())
        else {
            return Vec::new();
        };
        popover.words.clear();
        self.results_edit(postio_search::edit::Edit::SetDates {
            after: preset.start,
            before: None,
        })
    }

    fn popover_done(&mut self, apply: bool) -> Vec<Step> {
        let stamp = self.stamp();
        let Some(results) = self.results.as_mut() else {
            return Vec::new();
        };
        let Some(popover) = results.popover.take() else {
            return Vec::new();
        };
        let mut steps = vec![Step::Show(Intent::Popover(None))];
        if apply || popover.before == results.query {
            steps.extend(self.draw_results());
            return steps;
        }
        let parsed = self.bar.lower(&popover.before);
        let Some(results) = self.results.as_mut() else {
            return steps;
        };
        results.set_query(popover.before, parsed);
        let asks = results.again(stamp);
        steps.extend(self.close_quick_look());
        steps.push(Step::Show(Intent::Query(self.query_view())));
        steps.extend(asks);
        steps
    }

    fn term_edit(&self, edit: TermEdit) -> Option<postio_search::edit::Edit> {
        use postio_search::edit::Edit;
        let today = self.bar.now().date();
        Some(match edit {
            TermEdit::Add {
                field,
                value,
                negated,
            } => Edit::Add(clause_of(&field, &value, negated, today)?),
            TermEdit::Remove { token } => Edit::Remove {
                token: token as usize,
            },
            TermEdit::Toggle { field, value } => {
                Edit::Toggle(clause_of(&field, &value, false, today)?.filter)
            }
            TermEdit::SetMonths { first, last } => {
                let (after, before) = self.results.as_ref()?.months_to_dates(first, last)?;
                Edit::SetDates {
                    after: Some(after),
                    before: Some(before),
                }
            }
            TermEdit::ClearFilters => Edit::ClearFilters,
        })
    }

    pub(crate) fn results_input(&mut self, input: Input) -> Vec<Step> {
        if self.results.is_none() {
            return Vec::new();
        }
        match input {
            Input::SearchEdit(edit) => match self.term_edit(edit) {
                Some(edit) => self.results_edit(edit),
                None => Vec::new(),
            },
            Input::ResultsTab(tab) => self.results_tab(tab),
            Input::SaveSearchAs {
                name,
                pin,
                notify,
                rolling,
            } => self.save_as(name, pin, notify, rolling),
            Input::ResultsOrder(order) => self.results_order(order),
            Input::ResultsPoint(position) => {
                let Some(results) = self.results.as_mut() else {
                    return Vec::new();
                };
                let moved = results.point(position);
                let looking = results.quick_look.is_some();
                let mut steps = cursor_moved(moved);
                if moved.is_some() && looking {
                    steps.extend(self.look());
                }
                steps
            }
            Input::ResultsOpen(position) => {
                let Some(results) = self.results.as_mut() else {
                    return Vec::new();
                };
                let mut steps = cursor_moved(results.point(position));
                steps.extend(
                    self.results_command(CommandId::OpenMessage)
                        .unwrap_or_default(),
                );
                steps
            }
            Input::SearchPopover(kind) => self.open_popover(kind),
            Input::PopoverToggle { token, exclude } => {
                let today = self.bar.now().date();
                let edit = self
                    .results
                    .as_ref()
                    .and_then(|results| results.popover_toggle(token, exclude, today));
                match edit {
                    Some(edit) => self.results_edit(edit),
                    None => Vec::new(),
                }
            }
            Input::PopoverFilter(text) => {
                let Some(popover) = self
                    .results
                    .as_mut()
                    .and_then(|results| results.popover.as_mut())
                else {
                    return Vec::new();
                };
                popover.filter = text;
                self.draw_popover().into_iter().collect()
            }
            Input::PopoverDone { apply } => self.popover_done(apply),
            Input::FileCopyDone => match self
                .results
                .as_mut()
                .and_then(|results| results.copy.take())
                .and_then(|copy| copy.path)
            {
                Some(path) => vec![Step::Ask(Request::RemoveCopy(path))],
                None => Vec::new(),
            },
            Input::DateWords(text) => self.date_words(text),
            Input::DatePreset(token) => self.date_preset(token),
            _ => Vec::new(),
        }
    }

    pub(crate) fn results_reply(&mut self, reply: Reply) -> Vec<Step> {
        let now = self
            .pickers
            .clock
            .clone()
            .unwrap_or_else(postio_ui::clock::now);
        let Some(results) = self.results.as_mut() else {
            return Vec::new();
        };
        match reply {
            Reply::ResultsPage {
                stamp,
                order,
                offset,
                answer,
            } => {
                let landed = results.landed(stamp, order, offset, answer);
                if landed.nothing {
                    results.events_instead_of_nothing();
                }
                let query = results.query.clone();
                let ways_out = landed.nothing.then(|| Request::Relaxations {
                    query: results.parsed.clone(),
                    today: self.bar.now().date(),
                    stamp: results.stamp,
                });
                let mut steps = Vec::new();
                if landed.frame {
                    steps.extend(self.draw_results());
                    steps.extend(self.draw_popover());
                }
                // Nothing found: the page now, its ways out when counted, on a lane of their own so
                // they never hold up the next keystroke.
                if let Some(request) = ways_out {
                    steps.extend(self.draw_no_results());
                    steps.push(Step::Ask(request));
                }
                if let Some((first, count)) = landed.rows {
                    steps.push(Step::Show(Intent::ResultsPage { first, count }));
                }
                if let Some((hits, capped)) = landed.remember {
                    steps.push(Step::Ask(Request::RememberSearch {
                        query,
                        hits,
                        capped,
                    }));
                }
                steps.extend(landed.passages.map(Step::Ask));
                // The top result's matches ride with its page, asked beside the passages, so the
                // default expansion costs no trip of its own.
                steps.extend(self.default_expansion());
                let stamp = self.stamp();
                if let Some(results) = self.results.as_mut()
                    && results.stale
                    && results.frame.is_some()
                {
                    steps.extend(results.again(stamp));
                }
                steps
            }
            Reply::ResultsPassages { stamp, answer } => results
                .passages(stamp, answer)
                .map(|(first, count)| Step::Show(Intent::ResultsPage { first, count }))
                .into_iter()
                .collect(),
            Reply::Files { stamp, answer } => {
                if results.files_landed(stamp, answer) {
                    self.draw_results()
                } else {
                    Vec::new()
                }
            }
            Reply::People { stamp, answer } => {
                if results.people_landed(stamp, answer) {
                    self.draw_results()
                } else {
                    Vec::new()
                }
            }
            Reply::EventSearch { stamp, answer } => {
                if results.events_landed(stamp, answer) {
                    self.draw_results()
                } else {
                    Vec::new()
                }
            }
            Reply::AttachmentCopy {
                stamp,
                purpose,
                answer,
            } => self.file_copied(stamp, purpose, answer),
            Reply::QuickLookMatches { stamp, answer } => {
                if let Some(changed) = results.expansion_matches(stamp, &answer, now) {
                    return if changed {
                        results.draw_splice()
                    } else {
                        Vec::new()
                    };
                }
                if results.matches_landed(stamp, answer) {
                    self.draw_quick_look()
                } else {
                    Vec::new()
                }
            }
            Reply::Facets { stamp, answer } => {
                if results.facets_landed(stamp, answer) {
                    self.draw_popover().into_iter().collect()
                } else {
                    Vec::new()
                }
            }
            Reply::Relaxations { stamp, answer } => {
                if !results.ways_out_landed(stamp, answer) {
                    return Vec::new();
                }
                let mut steps = self.draw_results();
                steps.extend(self.draw_no_results());
                steps
            }
            _ => Vec::new(),
        }
    }
}

pub(super) fn cursor_moved(position: Option<u64>) -> Vec<Step> {
    position
        .map(|position| Step::Show(Intent::ResultsCursor(position)))
        .into_iter()
        .collect()
}

pub(super) fn spelled(parsed: &ParsedQuery) -> String {
    parsed
        .tokens()
        .iter()
        .map(|token| token.raw.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn undated_query(parsed: &ParsedQuery) -> String {
    use postio_search::query::Field;
    parsed
        .tokens()
        .iter()
        .filter(|token| !matches!(token.field(), Some(Field::After | Field::Before)))
        .map(|token| token.raw.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn own_field(kind: FilterKind) -> Option<postio_search::query::Field> {
    use postio_search::query::Field;
    match kind {
        FilterKind::From => Some(Field::From),
        FilterKind::To => Some(Field::To),
        FilterKind::Anywhere => Some(Field::In),
        FilterKind::Label => Some(Field::Label),
        _ => None,
    }
}

pub(super) fn without_field(parsed: &ParsedQuery, field: postio_search::query::Field) -> String {
    parsed
        .tokens()
        .iter()
        .filter(|token| token.field() != Some(field))
        .map(|token| token.raw.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn date_terms(
    words: &str,
    today: jiff::civil::Date,
) -> Option<(Option<jiff::civil::Date>, Option<jiff::civil::Date>, String)> {
    if words.trim().is_empty() {
        return None;
    }
    let lowered = postio_search::natural::lower(words, today, &|_| None);
    let mut after = None;
    let mut before = None;
    for clause in lowered.filters().filter(|clause| !clause.negated) {
        match clause.filter {
            Filter::After(day) => after = Some(day),
            Filter::Before(day) => before = Some(day),
            _ => {}
        }
    }
    if after.is_none() && before.is_none() {
        return None;
    }
    let spell = |filter| {
        postio_search::query::spell(&Clause {
            negated: false,
            filter,
        })
    };
    let terms = after
        .map(|day| spell(Filter::After(day)))
        .into_iter()
        .chain(before.map(|day| spell(Filter::Before(day))))
        .collect::<Vec<_>>()
        .join(" ");
    Some((after, before, terms))
}

pub(super) fn dates_of(
    parsed: &ParsedQuery,
) -> (Option<jiff::civil::Date>, Option<jiff::civil::Date>) {
    let mut after = None;
    let mut before = None;
    for clause in parsed.filters().filter(|clause| !clause.negated) {
        match clause.filter {
            Filter::After(day) => after = Some(day),
            Filter::Before(day) => before = Some(day),
            _ => {}
        }
    }
    (after, before)
}
