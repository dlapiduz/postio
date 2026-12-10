use jiff::tz::TimeZone;
use postio_core::CommandId;
use postio_model::calendar::AgendaEntry;
use postio_model::today::NeedsYou;
use postio_ui::today::{self, RowKey};

use crate::cursor::{RowFacts, Rows};
use crate::feed::Step;
use crate::{FocusController, Intent, Request, Section, SurfaceKind};

pub(crate) const EVENTS_READ: u32 = 100;

#[derive(Debug, Default)]
pub(crate) struct Away {
    asked: bool,
    stamp: u64,
    brief: Option<today::Brief>,
    remembered: Option<RowKey>,
}

#[derive(Debug)]
pub(crate) struct Today {
    needs: Vec<NeedsYou>,
    events: Vec<AgendaEntry>,
    orders: Vec<postio_model::Order>,
    bills: Vec<postio_model::Bill>,
    follow_ups: Vec<postio_model::today::FollowUp>,
    coming: Vec<postio_model::today::ComingUp>,
    position: Option<usize>,
    stamp: u64,
    loaded: bool,
    whys: std::collections::HashMap<postio_model::MessageId, String>,
    readings: std::collections::HashMap<postio_model::OrderId, String>,
    quotes: std::collections::HashMap<postio_model::MessageId, String>,
    brief_subjects: std::collections::HashMap<postio_model::MessageId, String>,
    day: jiff::civil::Date,
}

struct OrderRows(postio_model::MessageId);

impl Rows for OrderRows {
    fn len(&self) -> u32 {
        1
    }

    fn facts(&self, position: u32) -> Option<RowFacts> {
        (position == 0).then_some(RowFacts {
            id: self.0,
            digest: false,
            threads: Vec::new(),
            writes: false,
        })
    }

    fn position_of(&self, message: postio_model::ids::MessageId) -> Option<u32> {
        (message == self.0).then_some(0)
    }
}

struct NeedsRows<'a>(&'a [NeedsYou]);

impl Rows for NeedsRows<'_> {
    fn len(&self) -> u32 {
        self.0.len() as u32
    }

    fn facts(&self, position: u32) -> Option<RowFacts> {
        let row = self.0.get(position as usize)?;
        Some(RowFacts {
            id: row.message,
            digest: false,
            threads: row.thread.into_iter().collect(),
            writes: false,
        })
    }

    fn position_of(&self, message: postio_model::ids::MessageId) -> Option<u32> {
        self.0
            .iter()
            .position(|row| row.message == message)
            .map(|at| at as u32)
    }
}

fn brief_subject_map(
    brief: &today::Brief,
) -> std::collections::HashMap<postio_model::MessageId, String> {
    let mut map = std::collections::HashMap::with_capacity(brief.lines.len());
    for line in &brief.lines {
        map.entry(line.message).or_insert_with(|| line.text.clone());
    }
    map
}

impl Today {
    pub(crate) fn subject_of(&self, message: postio_model::MessageId) -> Option<&str> {
        self.needs
            .iter()
            .find(|need| need.message == message)
            .and_then(|need| need.subject.as_deref())
            .or_else(|| {
                self.follow_ups
                    .iter()
                    .find(|up| up.message == message)
                    .and_then(|up| up.subject.as_deref())
            })
            .or_else(|| {
                self.coming
                    .iter()
                    .find(|item| item.message == message)
                    .map(|item| item.title.as_str())
                    .filter(|title| !title.is_empty())
            })
            .or_else(|| {
                self.brief_subjects
                    .get(&message)
                    .map(String::as_str)
                    .filter(|title| !title.is_empty())
            })
            .or_else(|| {
                self.orders
                    .iter()
                    .find(|order| order.latest == message)
                    .map(|order| order.domain.as_str())
                    .filter(|domain| !domain.is_empty())
            })
            .or_else(|| {
                self.bills
                    .iter()
                    .find(|bill| bill.message == message)
                    .map(|bill| bill.domain.as_str())
                    .filter(|domain| !domain.is_empty())
            })
    }
}

impl FocusController {
    pub(crate) fn open_today(&mut self) -> Vec<Step> {
        if !self.policy.caps.today || self.today.is_some() {
            return Vec::new();
        }
        let mut steps = self.leave_calendar();
        let brief_subjects = self
            .away
            .brief
            .as_ref()
            .map(brief_subject_map)
            .unwrap_or_default();
        self.today = Some(Today {
            needs: Vec::new(),
            events: Vec::new(),
            orders: Vec::new(),
            bills: Vec::new(),
            follow_ups: Vec::new(),
            coming: Vec::new(),
            position: None,
            stamp: 0,
            loaded: false,
            whys: std::collections::HashMap::new(),
            readings: std::collections::HashMap::new(),
            quotes: std::collections::HashMap::new(),
            brief_subjects,
            day: self.now().date(),
        });
        steps.extend(
            self.surfaces
                .opened(SurfaceKind::Today, self.policy.caps.stacking),
        );
        steps.push(Step::Show(Intent::Section(Section::Today)));
        steps.extend(self.draw_today());
        steps.extend(self.ask_today());
        steps.extend(self.ask_away());
        steps
    }

    fn ask_away(&mut self) -> Vec<Step> {
        if self.away.asked || !self.catching_up() {
            return Vec::new();
        }
        self.away.asked = true;
        self.away.stamp = self.stamp();
        vec![Step::Ask(Request::CatchUp {
            stamp: self.away.stamp,
            away: true,
        })]
    }

    pub(crate) fn away_read(
        &mut self,
        stamp: u64,
        answer: Result<postio_client::protocol::CatchUpReply, String>,
    ) -> Vec<Step> {
        if stamp != self.away.stamp {
            return Vec::new();
        }
        let Ok(postio_client::protocol::CatchUpReply::Written {
            synopsis, since, ..
        }) = answer
        else {
            return Vec::new();
        };
        let held = self
            .today
            .as_ref()
            .and_then(|today| today.position)
            .and_then(|at| self.row_key(at));
        let now = self.now();
        let title = postio_ui::thread_summary::brief_title(
            &postio_ui::row::timestamp(since, now),
            &synopsis,
        );
        let ordered = postio_ui::thread_summary::ordered(&synopsis);
        let lines = postio_ui::thread_summary::brief_sections(&synopsis)
            .into_iter()
            .flat_map(|section| {
                section
                    .lines
                    .into_iter()
                    .map(move |line| (section.heading, line))
            })
            .map(|(group, line)| today::BriefLine {
                message: line.message,
                group,
                text: line.text,
                excerpt: ordered
                    .get(line.index as usize)
                    .map(|statement| statement.reference.excerpt.clone())
                    .unwrap_or_default(),
            })
            .collect();
        let brief = today::Brief { title, lines };
        let subjects = brief_subject_map(&brief);
        self.away.brief = Some(brief);
        if let Some(today) = self.today.as_mut() {
            today.brief_subjects = subjects;
        } else {
            return Vec::new();
        }
        let position = held
            .and_then(|key| self.find_row(&key))
            .or_else(|| (self.today_rows() > 0).then_some(0));
        if let Some(today) = self.today.as_mut() {
            today.position = position;
        }
        self.draw_today()
    }

    fn ask_today(&mut self) -> Vec<Step> {
        let now = self.now().timestamp();
        let Some(today) = self.today.as_mut() else {
            return Vec::new();
        };
        today.stamp += 1;
        vec![Step::Ask(Request::Today {
            now,
            stamp: today.stamp,
        })]
    }

    pub(crate) fn today_read(
        &mut self,
        stamp: u64,
        needs: Result<Vec<NeedsYou>, String>,
        events: Result<Vec<AgendaEntry>, String>,
        orders: Result<Vec<postio_model::Order>, String>,
        bills: Result<Vec<postio_model::Bill>, String>,
        follow_ups: Result<Vec<postio_model::today::FollowUp>, String>,
    ) -> Vec<Step> {
        let Some(today) = self.today.as_mut().filter(|today| today.stamp == stamp) else {
            return Vec::new();
        };
        let before = today.position;
        let held = before
            .and_then(|at| self.row_key(at))
            .or_else(|| self.away.remembered.clone());
        let today = self.today.as_mut().expect("checked above");
        if let Ok(mut found) = needs {
            postio_model::today::rule_order(&mut found);
            today.needs = found;
        }
        if let Ok(found) = events {
            today.events = found;
        }
        if let Ok(found) = orders {
            today.orders = found;
        }
        if let Ok(found) = bills {
            today.bills = found;
        }
        if let Ok(found) = follow_ups {
            today.follow_ups = found;
        }
        today.loaded = true;
        let restored = held.as_ref().and_then(|key| self.find_row(key));
        // Keep a remembered ComingUp cursor until ComingUp arrives asynchronously.
        if restored.is_some() || !matches!(self.away.remembered, Some(RowKey::Coming(_))) {
            self.away.remembered = None;
        }
        let position = restored.or_else(|| {
            let rows = self.today_rows();
            (rows > 0).then(|| before.unwrap_or(0).min(rows - 1))
        });
        if let Some(today) = self.today.as_mut() {
            today.position = position;
        }
        let mut steps = self.draw_today();
        let messages: Vec<_> = self
            .today
            .as_ref()
            .map(|today| {
                today
                    .needs
                    .iter()
                    .take(today::NEEDS_YOU_SHOWN)
                    .map(|row| row.message)
                    .collect()
            })
            .unwrap_or_default();
        if messages.len() > 1 {
            steps.push(Step::Ask(Request::TodayOrder {
                stamp,
                messages: messages.clone(),
            }));
        }
        if !messages.is_empty() {
            steps.push(Step::Ask(Request::TodayWhy { stamp, messages }));
        }
        steps.push(Step::Ask(Request::ComingUp {
            now: self.now().timestamp(),
            stamp,
        }));
        let orders: Vec<_> = self
            .today
            .as_ref()
            .map(|today| {
                today
                    .orders
                    .iter()
                    .map(|order| (order.id, order.latest))
                    .collect()
            })
            .unwrap_or_default();
        if !orders.is_empty() {
            steps.push(Step::Ask(Request::OrderReading { stamp, orders }));
        }
        steps
    }

    pub(crate) fn today_order_read(
        &mut self,
        stamp: u64,
        order: Result<Vec<postio_model::MessageId>, String>,
    ) -> Vec<Step> {
        let Some(today) = self.today.as_ref().filter(|today| today.stamp == stamp) else {
            return Vec::new();
        };
        let Ok(order) = order else {
            return Vec::new();
        };
        let shown = today.needs.len().min(today::NEEDS_YOU_SHOWN);
        let mut held: Vec<_> = today.needs[..shown].iter().map(|row| row.message).collect();
        let mut listed = order.clone();
        held.sort_unstable();
        listed.sort_unstable();
        if order.is_empty() || held != listed {
            return Vec::new();
        }
        let kept = today.position.and_then(|at| self.row_key(at));
        let today = self.today.as_mut().expect("checked above");
        today.needs[..shown]
            .sort_by_key(|row| order.iter().position(|message| *message == row.message));
        let position = kept
            .and_then(|key| self.find_row(&key))
            .or_else(|| self.today.as_ref().and_then(|today| today.position));
        if let Some(today) = self.today.as_mut() {
            today.position = position;
        }
        self.draw_today()
    }

    pub(crate) fn order_reading_read(
        &mut self,
        stamp: u64,
        lines: Result<Vec<(postio_model::OrderId, postio_model::OrderWords)>, String>,
    ) -> Vec<Step> {
        let Some(today) = self.today.as_mut().filter(|today| today.stamp == stamp) else {
            return Vec::new();
        };
        let Ok(lines) = lines else {
            return Vec::new();
        };
        today.readings = lines
            .into_iter()
            .map(|(order, words)| {
                let said: Vec<_> = [words.arrival, words.items]
                    .into_iter()
                    .filter(|part| !part.is_empty())
                    .collect();
                (order, said.join(" \u{b7} "))
            })
            .filter(|(_, said)| !said.is_empty())
            .collect();
        self.draw_today()
    }

    pub(crate) fn today_coming_read(
        &mut self,
        stamp: u64,
        answer: Result<Vec<postio_model::today::ComingUp>, String>,
    ) -> Vec<Step> {
        let Some(today) = self.today.as_mut().filter(|today| today.stamp == stamp) else {
            return Vec::new();
        };
        let Ok(found) = answer else {
            return Vec::new();
        };
        today.coming = found;
        let remembered = self
            .away
            .remembered
            .take()
            .and_then(|key| self.find_row(&key));
        if let Some(at) = remembered {
            if let Some(today) = self.today.as_mut() {
                today.position = Some(at);
            }
        } else if self
            .today
            .as_ref()
            .is_some_and(|today| today.position.is_none())
            && self.today_rows() > 0
            && let Some(today) = self.today.as_mut()
        {
            today.position = Some(0);
        }
        self.draw_today()
    }

    pub(crate) fn today_why_read(
        &mut self,
        stamp: u64,
        lines: Result<Vec<(postio_model::MessageId, postio_model::today::WhyLine)>, String>,
    ) -> Vec<Step> {
        let Some(today) = self.today.as_mut().filter(|today| today.stamp == stamp) else {
            return Vec::new();
        };
        let Ok(lines) = lines else {
            return Vec::new();
        };
        today.quotes = lines
            .iter()
            .map(|(message, line)| (*message, line.quote.clone()))
            .collect();
        today.whys = lines
            .into_iter()
            .map(|(message, line)| (message, line.why))
            .collect();
        self.draw_today()
    }

    fn zone() -> TimeZone {
        TimeZone::system()
    }

    fn today_rows(&self) -> usize {
        self.today.as_ref().map_or(0, |today| {
            today::row_count(
                &today.needs,
                &today.events,
                &today.orders,
                &today.bills,
                &today.follow_ups,
                &today.coming,
                self.away.brief.as_ref(),
                self.now().timestamp(),
                &Self::zone(),
            )
        })
    }

    fn shown_rows(&self) -> Vec<postio_ui::today::TodayRow> {
        let Some(today) = self.today.as_ref() else {
            return Vec::new();
        };
        today::screen(&today::Inputs {
            needs: &today.needs,
            events: &today.events,
            now: self.now().timestamp(),
            zone: &Self::zone(),
            cursor: None,
            loaded: today.loaded,
            whys: &today.whys,
            orders: &today.orders,
            bills: &today.bills,
            follow_ups: &today.follow_ups,
            coming: &today.coming,
            readings: &today.readings,
            brief: self.away.brief.as_ref(),
        })
        .parts
        .into_iter()
        .flat_map(|part| part.rows)
        .collect()
    }

    fn row_key(&self, at: usize) -> Option<RowKey> {
        self.shown_rows().into_iter().nth(at).map(|row| row.key)
    }

    fn find_row(&self, key: &RowKey) -> Option<usize> {
        self.shown_rows().iter().position(|row| &row.key == key)
    }

    pub(crate) fn draw_today(&self) -> Vec<Step> {
        let Some(today) = self.today.as_ref() else {
            return Vec::new();
        };
        let mut screen = today::screen(&today::Inputs {
            needs: &today.needs,
            events: &today.events,
            now: self.now().timestamp(),
            zone: &Self::zone(),
            cursor: today.position,
            loaded: today.loaded,
            whys: &today.whys,
            orders: &today.orders,
            bills: &today.bills,
            follow_ups: &today.follow_ups,
            coming: &today.coming,
            readings: &today.readings,
            brief: self.away.brief.as_ref(),
        });
        let on = screen
            .parts
            .iter()
            .flat_map(|part| part.rows.iter())
            .find(|row| row.cursor)
            .map(|row| &row.key);
        let event_needs_rsvp = matches!(on, Some(RowKey::Event(ev, start)) if today.events.iter().any(|entry| {
            entry.event == *ev
                && entry.start == *start
                && entry.my_partstat.as_deref() == Some("NEEDS-ACTION")
        }));
        screen.footer = today::footer_for(self.bar.keymap(), on, event_needs_rsvp);
        vec![Step::Show(Intent::Today(Box::new(screen)))]
    }

    pub(crate) fn today_heard(&mut self, event: &postio_core::Event) -> Vec<Step> {
        use postio_core::Event as E;
        if self.today.is_some()
            && matches!(
                event,
                E::MessageListChanged { .. }
                    | E::MessagesChanged { .. }
                    | E::MessagesRemoved { .. }
                    | E::NewMail { .. }
                    | E::ThreadChanged { .. }
                    | E::CalendarChanged
                    | E::ActionCompleted { .. }
                    | E::UndoPerformed { .. }
            )
        {
            return self.ask_today();
        }
        Vec::new()
    }

    pub(crate) fn today_ticked(&mut self, now: &jiff::ZonedDateTime) -> Vec<Step> {
        let Some(today) = self.today.as_mut() else {
            return Vec::new();
        };
        if today.day == now.date() {
            return Vec::new();
        }
        today.day = now.date();
        let mut steps = self.ask_today();
        steps.extend(self.draw_today());
        steps
    }

    pub(crate) fn today_answers(id: CommandId) -> bool {
        matches!(
            id,
            CommandId::Back
                | CommandId::GoToMail
                | CommandId::GoToCalendar
                | CommandId::NextMessage
                | CommandId::PrevMessage
                | CommandId::FirstMessage
                | CommandId::LastMessage
        ) || crate::calendar::is_destination(id)
            || Self::is_row_verb(id)
    }

    fn is_row_verb(id: CommandId) -> bool {
        matches!(
            id,
            CommandId::OpenMessage
                | CommandId::Reply
                | CommandId::ReplyAll
                | CommandId::Forward
                | CommandId::Archive
                | CommandId::Delete
                | CommandId::Flag
                | CommandId::ToggleRead
                | CommandId::Snooze
                | CommandId::RemindIfNoReply
                | CommandId::AddLabel
                | CommandId::Move
                | CommandId::ViewSource
                | CommandId::Print
                | CommandId::AcceptInvite
                | CommandId::DeclineInvite
                | CommandId::TentativeInvite
        )
    }

    pub(crate) fn today_command(&mut self, id: CommandId, rows: &dyn Rows) -> Option<Vec<Step>> {
        let total = self.today_rows() as i64;
        match id {
            CommandId::Back | CommandId::GoToMail => Some(self.close_today()),
            CommandId::GoToCalendar => {
                let mut steps = self.leave_today();
                steps.extend(self.open_calendar());
                Some(steps)
            }
            CommandId::NextMessage => Some(self.today_step(1, total)),
            CommandId::PrevMessage => Some(self.today_step(-1, total)),
            CommandId::FirstMessage => Some(self.today_step(i64::MIN / 2, total)),
            CommandId::LastMessage => Some(self.today_step(i64::MAX / 2, total)),
            CommandId::OpenMessage => Some(self.today_open(rows)),
            id if Self::is_row_verb(id) => Some(self.today_verb(id)),
            CommandId::Search | CommandId::CommandPalette => self.going(id, rows),
            id if crate::bar::goes(id) || crate::calendar::is_destination(id) => {
                let mut steps = self.close_today();
                steps.extend(self.list_steps(id, rows));
                Some(steps)
            }
            CommandId::CheatSheet => None,
            _ => Some(Vec::new()),
        }
    }

    pub(crate) fn today_point(&mut self, index: u32) -> Vec<Step> {
        let total = self.today_rows();
        match self.today.as_mut() {
            Some(today) if (index as usize) < total => {
                today.position = Some(index as usize);
                self.away.remembered = None;
            }
            _ => return Vec::new(),
        }
        self.draw_today()
    }

    fn today_step(&mut self, by: i64, total: i64) -> Vec<Step> {
        let Some(today) = self.today.as_mut() else {
            return Vec::new();
        };
        if total == 0 {
            return Vec::new();
        }
        let from = today.position.map_or(-1, |at| at as i64);
        today.position = Some((from + by).clamp(0, total - 1) as usize);
        self.away.remembered = None;
        self.draw_today()
    }

    fn today_open(&mut self, rows: &dyn Rows) -> Vec<Step> {
        let Some(key) = self
            .today
            .as_ref()
            .and_then(|today| today.position)
            .and_then(|at| self.row_key(at))
        else {
            return Vec::new();
        };
        match key {
            RowKey::Message(message) => {
                let mut steps = self.today_verb(CommandId::OpenMessage);
                if let Some(quote) = self
                    .today
                    .as_ref()
                    .and_then(|today| today.quotes.get(&message).cloned())
                {
                    steps.push(Step::Show(Intent::Passage { message, quote }));
                }
                steps
            }
            RowKey::Brief(message, quote) => {
                let mut held = crate::cursor::Cursor::default();
                std::mem::swap(&mut self.cursor, &mut held);
                self.cursor.moved_to(Some(0));
                let mut steps = self.list_steps(CommandId::OpenMessage, &OrderRows(message));
                std::mem::swap(&mut self.cursor, &mut held);
                steps.push(Step::Show(Intent::Passage { message, quote }));
                steps
            }
            RowKey::BriefMore => {
                let mut steps = self.close_today();
                steps.extend(
                    self.brief_command(CommandId::CatchMeUp, rows)
                        .unwrap_or_default(),
                );
                steps
            }
            RowKey::Coming(message) => {
                let mut held = crate::cursor::Cursor::default();
                std::mem::swap(&mut self.cursor, &mut held);
                self.cursor.moved_to(Some(0));
                let mut steps = self.list_steps(CommandId::OpenMessage, &OrderRows(message));
                std::mem::swap(&mut self.cursor, &mut held);
                let stamp = self.stamp();
                self.offers.asked = Some((stamp, message));
                steps.push(Step::Ask(Request::EventFromProse { message, stamp }));
                steps
            }
            RowKey::Bill(message) | RowKey::FollowUp(message) => {
                let mut held = crate::cursor::Cursor::default();
                std::mem::swap(&mut self.cursor, &mut held);
                self.cursor.moved_to(Some(0));
                let steps = self.list_steps(CommandId::OpenMessage, &OrderRows(message));
                std::mem::swap(&mut self.cursor, &mut held);
                steps
            }
            RowKey::Order(_, latest) => {
                let mut held = crate::cursor::Cursor::default();
                std::mem::swap(&mut self.cursor, &mut held);
                self.cursor.moved_to(Some(0));
                let steps = self.list_steps(CommandId::OpenMessage, &OrderRows(latest));
                std::mem::swap(&mut self.cursor, &mut held);
                steps
            }
            RowKey::Event(event, start) => {
                let Some(entry) = self.today.as_ref().and_then(|today| {
                    today
                        .events
                        .iter()
                        .find(|entry| entry.event == event && entry.start == start)
                        .cloned()
                }) else {
                    return Vec::new();
                };
                let mut steps = self.leave_today();
                steps.extend(self.calendar_show(&entry));
                steps
            }
            RowKey::More => {
                let mut steps = self.close_today();
                steps.extend(self.list_steps(CommandId::ToggleHasAction, rows));
                steps
            }
        }
    }

    fn today_verb(&mut self, id: CommandId) -> Vec<Step> {
        let Some(key) = self
            .today
            .as_ref()
            .and_then(|today| today.position)
            .and_then(|at| self.row_key(at))
        else {
            return Vec::new();
        };
        match key {
            RowKey::Event(event_id, start)
                if matches!(
                    id,
                    CommandId::AcceptInvite | CommandId::DeclineInvite | CommandId::TentativeInvite
                ) =>
            {
                let Some(entry) = self.today.as_ref().and_then(|today| {
                    today
                        .events
                        .iter()
                        .find(|entry| entry.event == event_id && entry.start == start)
                }) else {
                    return Vec::new();
                };
                let event = postio_model::calendar::EventTarget {
                    occurrence: entry.cursor(),
                    recurrence_id: entry.recurrence_id.clone(),
                };
                let command = match id {
                    CommandId::AcceptInvite => postio_core::Command::AcceptEvent { event },
                    CommandId::DeclineInvite => postio_core::Command::DeclineEvent { event },
                    _ => postio_core::Command::TentativeEvent { event },
                };
                vec![Step::Ask(Request::Post(command))]
            }
            RowKey::Bill(message) if id == CommandId::Archive => vec![Step::Ask(Request::Post(
                postio_core::Command::DismissBill {
                    message,
                    dismissed: true,
                },
            ))],
            RowKey::Order(order, _) if id == CommandId::Archive => vec![Step::Ask(Request::Post(
                postio_core::Command::DismissOrder {
                    order,
                    dismissed: true,
                },
            ))],
            RowKey::Message(message) => {
                // `compose_verb` only aims over Mail/Message/Digest, so invoke `write` directly.
                if matches!(
                    id,
                    CommandId::Reply | CommandId::ReplyAll | CommandId::Forward
                ) {
                    let kind = match id {
                        CommandId::Reply => crate::ComposerKind::Reply,
                        CommandId::ReplyAll => crate::ComposerKind::ReplyAll,
                        _ => crate::ComposerKind::Forward {
                            form: postio_model::ForwardForm::This,
                        },
                    };
                    return self.write(kind, Some(message));
                }
                let Some(today) = self.today.as_ref() else {
                    return Vec::new();
                };
                // Resolve against needs directly: CatchUp rows above NeedsYou shift today.position.
                let Some(at) = today.needs.iter().position(|row| row.message == message) else {
                    return Vec::new();
                };
                let needs = today.needs.clone();
                let mut held = crate::cursor::Cursor::default();
                std::mem::swap(&mut self.cursor, &mut held);
                self.cursor.moved_to(Some(at as u32));
                let steps = self.list_steps(id, &NeedsRows(&needs));
                std::mem::swap(&mut self.cursor, &mut held);
                steps
            }
            _ => Vec::new(),
        }
    }

    pub(crate) fn leave_today(&mut self) -> Vec<Step> {
        let Some(loaded) = self.today.as_ref().map(|today| today.loaded) else {
            return Vec::new();
        };
        let remembered = self
            .today
            .as_ref()
            .and_then(|today| today.position)
            .and_then(|at| self.row_key(at));
        if remembered.is_some() || loaded {
            self.away.remembered = remembered;
        }
        self.today = None;
        self.surfaces.dismiss(SurfaceKind::Today);
        vec![Step::Show(Intent::CloseSurface(SurfaceKind::Today))]
    }

    fn close_today(&mut self) -> Vec<Step> {
        let mut steps = self.leave_today();
        steps.push(Step::Show(Intent::Section(Section::Mail)));
        if !self.has_surface() {
            steps.push(Step::Show(Intent::KeyboardHome));
        }
        steps
    }
}
