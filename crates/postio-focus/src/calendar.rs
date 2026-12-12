use postio_core::CommandId;
use postio_model::calendar::{AgendaAnchor, AgendaCursor, AgendaEntry, EventDetail, EventRole};
use postio_ui::calendar::{self as words, AgendaRow, EventView};
use postio_ui::hints::Hint;

use crate::cursor::Rows;
use crate::feed::Step;
use crate::{FocusController, Intent, Reply, Request, SurfaceKind};

pub const AGENDA_PAGE: u32 = 50;
const NEAR_EDGE: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    Replace,
    Before,
    After,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarView {
    pub rows: Vec<AgendaRow>,
    pub cursor: Option<usize>,
    pub loaded: bool,
    pub empty: Option<String>,
    pub footer: Vec<Hint>,
    pub open: Option<EventView>,
    pub popped: bool,
    pub open_keys: Vec<Hint>,
    pub editor: Option<postio_ui::calendar::editor::EditorView>,
    pub quick: Option<postio_ui::calendar::quick_add::QuickAddView>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WhenOpen {
    Edit,
    Mail,
    Join,
    Delete,
    KnowGuests,
}

#[derive(Debug)]
pub(crate) struct Calendar {
    entries: Vec<AgendaEntry>,
    cursor: Option<usize>,
    stamp: u64,
    loaded: bool,
    asked_before: bool,
    asked_after: bool,
    ended_before: bool,
    ended_after: bool,
    pending_cursor: Option<jiff::Timestamp>,
    pub(crate) open: Option<EventDetail>,
    detail_stamp: u64,
    pub(crate) popped: bool,
    pub(crate) editor: Option<crate::event_editor::Editor>,
    when_open: Option<WhenOpen>,
    /// A length dragged out, waiting for the editor the event's detail opens.
    pub(crate) stretched: Option<String>,
    pub(crate) follow: Option<jiff::Timestamp>,
    pub(crate) undo_follows: Option<jiff::Timestamp>,
    pub(crate) quick: Option<crate::quick_add::Quick>,
}

impl Calendar {
    fn new() -> Self {
        Calendar {
            entries: Vec::new(),
            cursor: None,
            stamp: 0,
            loaded: false,
            asked_before: false,
            asked_after: false,
            ended_before: false,
            ended_after: false,
            pending_cursor: None,
            open: None,
            detail_stamp: 0,
            popped: false,
            editor: None,
            when_open: None,
            stretched: None,
            follow: None,
            undo_follows: None,
            quick: None,
        }
    }

    pub(crate) fn current(&self) -> Option<&AgendaEntry> {
        self.entries.get(self.cursor?)
    }
}

fn day_start(day: jiff::civil::Date) -> jiff::Timestamp {
    let midnight = day.to_datetime(jiff::civil::Time::midnight());
    jiff::tz::TimeZone::system()
        .to_ambiguous_timestamp(midnight)
        .earlier()
        .unwrap_or_else(|_| {
            jiff::tz::Offset::UTC
                .to_timestamp(midnight)
                .unwrap_or_default()
        })
}

impl FocusController {
    pub(crate) fn open_calendar(&mut self) -> Vec<Step> {
        if self.policy.caps.calendar_grids {
            return self.open_grid(None);
        }
        if self.calendar.is_some() {
            return Vec::new();
        }
        let mut steps = self.calendar_up();
        let today = self.now().date();
        steps.extend(self.calendar_go_to(today));
        steps
    }

    pub(crate) fn calendar_up(&mut self) -> Vec<Step> {
        if self.calendar_popped() {
            self.focused = crate::Window::Calendar;
            return vec![Step::Show(Intent::PresentWindow(crate::Window::Calendar))];
        }
        if self.calendar.is_some() {
            return Vec::new();
        }
        self.calendar = Some(Calendar::new());
        self.surfaces
            .opened(SurfaceKind::Calendar, self.policy.caps.stacking)
    }

    pub(crate) fn calendar_show(&mut self, found: &AgendaEntry) -> Vec<Step> {
        if self.policy.caps.calendar_grids {
            let zone = jiff::tz::TimeZone::system();
            let day = postio_ui::calendar::screen::moment(found.start, &zone).date;
            let key = postio_ui::calendar::screen::occurrence_key(found);
            return self.open_grid(Some((day, key)));
        }
        let mut steps = self.calendar_up();
        steps.extend(
            self.calendar_go_to(
                found
                    .start
                    .to_zoned_datetime(jiff::tz::TimeZone::system())
                    .date(),
            ),
        );
        let Some(calendar) = self.calendar.as_mut() else {
            return steps;
        };
        calendar.pending_cursor = Some(found.start);
        calendar.detail_stamp += 1;
        steps.push(Step::Ask(Request::EventDetail {
            cursor: found.cursor(),
            stamp: calendar.detail_stamp,
        }));
        steps
    }

    pub(crate) fn reminder_opened(
        &mut self,
        event: postio_model::ids::EventId,
        starts: jiff::Timestamp,
    ) -> Vec<Step> {
        let zone = jiff::tz::TimeZone::system();
        if self.policy.caps.calendar_grids {
            let day = postio_ui::calendar::screen::moment(starts, &zone).date;
            return self.open_grid(Some((
                day,
                postio_ui::calendar::screen::key_of(event, starts),
            )));
        }
        let mut steps = self.calendar_up();
        steps.extend(self.calendar_go_to(starts.to_zoned_datetime(zone).date()));
        if let Some(calendar) = self.calendar.as_mut() {
            calendar.pending_cursor = Some(starts);
        }
        steps
    }

    fn calendar_go_to(&mut self, day: jiff::civil::Date) -> Vec<Step> {
        let now = self.now().timestamp();
        let Some(calendar) = self.calendar.as_mut() else {
            return Vec::new();
        };
        calendar.stamp += 1;
        calendar.entries.clear();
        calendar.cursor = None;
        calendar.open = None;
        calendar.asked_before = false;
        calendar.asked_after = true;
        calendar.ended_before = false;
        calendar.ended_after = false;
        calendar.pending_cursor = Some(now.max(day_start(day)));
        let mut steps = self.draw_calendar();
        steps.push(Step::Ask(Request::AgendaPage {
            anchor: AgendaAnchor::From(day_start(day)),
            limit: AGENDA_PAGE,
            stamp: self.calendar.as_ref().map_or(0, |calendar| calendar.stamp),
            placement: Placement::Replace,
        }));
        steps
    }

    /// Calendar's own commands come from the registry, so one added there is answered here; the
    /// rest are the keys it shares with mail.
    pub(crate) fn calendar_answers(id: CommandId) -> bool {
        use postio_core::Context;
        let contexts = postio_core::registry::get(id).contexts;
        let own = contexts == Context::Calendar.as_set().with(Context::CalendarWindow)
            || contexts == Context::CalendarsPopover.as_set()
            || contexts == Context::CalendarConflict.as_set()
            || contexts == Context::EventScope.as_set();
        (own && id != CommandId::PopIn)
            || matches!(
                id,
                CommandId::Back
                    | CommandId::PopOut
                    | CommandId::NextMessage
                    | CommandId::PrevMessage
                    | CommandId::FirstMessage
                    | CommandId::LastMessage
                    | CommandId::OpenMessage
                    | CommandId::GoToMail
                    | CommandId::GoToToday
                    | CommandId::GoToCalendar
                    | CommandId::Search
                    | CommandId::CommandPalette
                    | CommandId::Delete
                    | CommandId::AcceptInvite
                    | CommandId::DeclineInvite
            )
    }

    pub(crate) fn calendar_command(&mut self, id: CommandId, rows: &dyn Rows) -> Option<Vec<Step>> {
        if self.policy.caps.calendar_grids {
            return self.grid_command(id, rows);
        }
        if self.calendar.as_ref()?.editor.is_some() {
            return self.editor_command(id);
        }
        if matches!(id, CommandId::Search | CommandId::CommandPalette) {
            return self.going(id, rows);
        }
        if id == CommandId::Undo {
            if let Some(calendar) = self.calendar.as_mut() {
                calendar.follow = calendar.undo_follows.take();
            }
            return None;
        }
        let calendar = self.calendar.as_ref()?;
        let acted_on = match &calendar.open {
            Some(detail) => Some(detail.entry.clone()),
            None => calendar.current().cloned(),
        };
        if let Some(steps) = self.calendar_verb(id, acted_on) {
            return Some(steps);
        }
        let calendar = self.calendar.as_mut()?;
        if calendar.open.is_some() {
            return match id {
                CommandId::Back | CommandId::OpenMessage => {
                    calendar.open = None;
                    Some(self.draw_calendar())
                }
                CommandId::CheatSheet => None,
                _ => Some(Vec::new()),
            };
        }
        let today = self.now().date();
        let shown_day = self
            .calendar
            .as_ref()
            .and_then(Calendar::current)
            .map_or(today, |entry| {
                entry
                    .start
                    .to_zoned_datetime(jiff::tz::TimeZone::system())
                    .date()
            });
        match id {
            CommandId::Back => Some(self.close_calendar()),
            CommandId::NextMessage => Some(self.calendar_step(1)),
            CommandId::PrevMessage => Some(self.calendar_step(-1)),
            CommandId::FirstMessage => Some(self.calendar_step(i64::MIN / 2)),
            CommandId::LastMessage => Some(self.calendar_step(i64::MAX / 2)),
            CommandId::OpenMessage => Some(self.calendar_open()),
            CommandId::CalendarToday => Some(self.calendar_go_to(today)),
            CommandId::CalendarNext => {
                Some(self.calendar_go_to(shown_day + jiff::SignedDuration::from_hours(24 * 7)))
            }
            CommandId::CalendarPrevious => {
                Some(self.calendar_go_to(shown_day - jiff::SignedDuration::from_hours(24 * 7)))
            }
            CommandId::GoToCalendar => Some(Vec::new()),
            CommandId::GoToToday => {
                let mut steps = self.close_calendar();
                steps.extend(self.open_today());
                Some(steps)
            }
            CommandId::CheatSheet => None,
            id if crate::bar::goes(id) || is_destination(id) => {
                let mut steps = self.close_calendar();
                steps.extend(self.list_steps(id, rows));
                Some(steps)
            }
            _ => Some(Vec::new()),
        }
    }

    pub(crate) fn calendar_verb(
        &mut self,
        id: CommandId,
        acted_on: Option<AgendaEntry>,
    ) -> Option<Vec<Step>> {
        let now = self.now();
        let calendar = self.calendar.as_mut()?;
        if id == CommandId::NewEvent {
            calendar.editor = Some(crate::event_editor::Editor::new(now));
            let mut steps = self.read_calendars();
            steps.extend(self.draw_calendar());
            return Some(steps);
        }
        let known = calendar.open.as_ref().map(|detail| detail.role.clone());
        match (id, acted_on) {
            (CommandId::Delete, Some(entry)) => match known {
                Some(role) => Some(self.delete_knowing(&entry, role)),
                None if entry.recurrence_id.is_some() => {
                    calendar.editor = Some(crate::event_editor::Editor::deleting(
                        &entry,
                        self.policy.caps.scope_step,
                    ));
                    calendar.when_open = Some(WhenOpen::KnowGuests);
                    let mut steps = self.calendar_open_at(entry.cursor());
                    steps.extend(self.calendars_known());
                    steps.extend(self.draw_calendar());
                    Some(steps)
                }
                None => {
                    calendar.when_open = Some(WhenOpen::Delete);
                    Some(self.calendar_open_at(entry.cursor()))
                }
            },
            (CommandId::MoveEvent, Some(entry)) => {
                let mut mover = crate::event_editor::Editor::moving(&entry);
                let mut steps = Vec::new();
                match known {
                    Some(role) => mover.knowing(&role),
                    None => {
                        calendar.when_open = Some(WhenOpen::KnowGuests);
                        steps = self.calendar_open_at(entry.cursor());
                    }
                }
                if let Some(calendar) = self.calendar.as_mut() {
                    calendar.editor = Some(mover);
                }
                steps.extend(self.calendars_known());
                steps.extend(self.draw_calendar());
                Some(steps)
            }
            (CommandId::DuplicateEvent, Some(entry)) => {
                calendar.follow = Some(entry.start);
                Some(
                    self.verbs
                        .post(postio_core::Command::DuplicateEventOf { event: entry.event }),
                )
            }
            (CommandId::EditEvent, acted_on) => Some(match (&calendar.open, acted_on) {
                (Some(detail), _) if editable(detail) => {
                    let mut editor = crate::event_editor::Editor::of(detail);
                    if let Some(length) = calendar.stretched.take() {
                        editor.lasting(length);
                    }
                    calendar.editor = Some(editor);
                    let mut steps = self.read_calendars();
                    steps.extend(self.draw_calendar());
                    steps
                }
                (Some(detail), _) if matches!(detail.role, EventRole::Guest { .. }) => {
                    calendar.editor = Some(crate::event_editor::Editor::noting(detail));
                    self.draw_calendar()
                }
                (Some(_), _) | (None, None) => Vec::new(),
                (None, Some(entry)) => {
                    calendar.when_open = Some(WhenOpen::Edit);
                    self.calendar_open_at(entry.cursor())
                }
            }),
            (CommandId::EmailAttendees, Some(entry)) => {
                calendar.when_open = Some(WhenOpen::Mail);
                Some(self.calendar_open_at(entry.cursor()))
            }
            (CommandId::JoinCall, Some(entry)) => {
                calendar.when_open = Some(WhenOpen::Join);
                Some(self.calendar_open_at(entry.cursor()))
            }
            (
                CommandId::Delete
                | CommandId::MoveEvent
                | CommandId::DuplicateEvent
                | CommandId::EmailAttendees
                | CommandId::JoinCall,
                None,
            ) => Some(Vec::new()),
            _ => None,
        }
    }

    pub(crate) fn close_calendar(&mut self) -> Vec<Step> {
        let mut steps = self.leave_calendar();
        if !self.has_surface() {
            steps.push(Step::Show(Intent::KeyboardHome));
        }
        steps
    }

    pub(crate) fn leave_calendar(&mut self) -> Vec<Step> {
        if self.calendar_popped() || !self.surfaces.has(SurfaceKind::Calendar) {
            return Vec::new();
        }
        self.calendar = None;
        self.surfaces.dismiss(SurfaceKind::Calendar);
        let mut steps = vec![Step::Show(Intent::CloseSurface(SurfaceKind::Calendar))];
        if self.policy.caps.calendar_grids {
            steps.push(Step::Show(Intent::Section(crate::Section::Mail)));
        }
        steps
    }

    fn calendar_step(&mut self, by: i64) -> Vec<Step> {
        let Some(calendar) = self.calendar.as_mut() else {
            return Vec::new();
        };
        let total = calendar.entries.len() as i64;
        if total == 0 {
            return Vec::new();
        }
        let from = calendar.cursor.map_or(0, |at| at as i64);
        let to = (from + by).clamp(0, total - 1) as usize;
        let mut steps = Vec::new();
        if calendar.cursor != Some(to) {
            calendar.cursor = Some(to);
            steps.extend(self.draw_calendar());
        }
        steps.extend(self.calendar_page_ahead());
        steps
    }

    pub(crate) fn calendar_point(&mut self, row: usize) -> Vec<Step> {
        let Some(calendar) = self.calendar.as_ref() else {
            return Vec::new();
        };
        let rows = words::agenda_rows(
            &calendar.entries,
            self.now().timestamp(),
            &jiff::tz::TimeZone::system(),
        );
        let Some(AgendaRow::Occurrence(picked)) = rows.get(row) else {
            return self.draw_calendar();
        };
        let at = calendar
            .entries
            .iter()
            .position(|entry| entry.cursor() == picked.cursor);
        let from = calendar.cursor;
        match (at, from) {
            (Some(at), Some(from)) => self.calendar_step(at as i64 - from as i64),
            (Some(at), None) => self.calendar_step(at as i64),
            _ => Vec::new(),
        }
    }

    pub(crate) fn calendar_at_root(&self) -> bool {
        if self.policy.caps.calendar_grids {
            return self.grid_at_root();
        }
        self.calendar
            .as_ref()
            .is_none_or(|calendar| calendar.open.is_none())
    }

    fn calendar_page_ahead(&mut self) -> Vec<Step> {
        let Some(calendar) = self.calendar.as_mut() else {
            return Vec::new();
        };
        let Some(cursor) = calendar.cursor else {
            return Vec::new();
        };
        let mut steps = Vec::new();
        if cursor + NEAR_EDGE >= calendar.entries.len()
            && !calendar.asked_after
            && !calendar.ended_after
            && let Some(last) = calendar.entries.last()
        {
            calendar.asked_after = true;
            steps.push(Step::Ask(Request::AgendaPage {
                anchor: AgendaAnchor::After(last.cursor()),
                limit: AGENDA_PAGE,
                stamp: calendar.stamp,
                placement: Placement::After,
            }));
        }
        if cursor < NEAR_EDGE
            && !calendar.asked_before
            && !calendar.ended_before
            && let Some(first) = calendar.entries.first()
        {
            calendar.asked_before = true;
            steps.push(Step::Ask(Request::AgendaPage {
                anchor: AgendaAnchor::Before(first.cursor()),
                limit: AGENDA_PAGE,
                stamp: calendar.stamp,
                placement: Placement::Before,
            }));
        }
        steps
    }

    fn calendar_open(&mut self) -> Vec<Step> {
        let Some(cursor) = self
            .calendar
            .as_ref()
            .and_then(Calendar::current)
            .map(AgendaEntry::cursor)
        else {
            return Vec::new();
        };
        self.calendar_open_at(cursor)
    }

    fn calendar_open_at(&mut self, cursor: AgendaCursor) -> Vec<Step> {
        let Some(calendar) = self.calendar.as_mut() else {
            return Vec::new();
        };
        calendar.detail_stamp += 1;
        vec![Step::Ask(Request::EventDetail {
            cursor,
            stamp: calendar.detail_stamp,
        })]
    }

    pub(crate) fn calendar_reply(&mut self, reply: Reply) -> Vec<Step> {
        let Some(calendar) = self.calendar.as_mut() else {
            return Vec::new();
        };
        match reply {
            Reply::AgendaPage {
                stamp,
                placement,
                answer,
            } if stamp == calendar.stamp => {
                let Ok(page) = answer else {
                    calendar.loaded = true;
                    return self.draw_calendar();
                };
                let full = page.len() as u32 >= AGENDA_PAGE;
                match placement {
                    Placement::Replace => {
                        calendar.ended_after = !full;
                        calendar.asked_after = false;
                        let at = calendar.pending_cursor.take();
                        calendar.cursor = at
                            .and_then(|at| page.iter().position(|entry| entry.end > at))
                            .or_else(|| page.len().checked_sub(1));
                        calendar.entries = page;
                    }
                    Placement::After => {
                        calendar.ended_after = !full;
                        calendar.asked_after = false;
                        calendar.entries.extend(page);
                    }
                    Placement::Before => {
                        calendar.ended_before = !full;
                        calendar.asked_before = false;
                        let added = page.len();
                        calendar.cursor = calendar.cursor.map(|at| at + added);
                        let mut entries = page;
                        entries.append(&mut calendar.entries);
                        calendar.entries = entries;
                    }
                }
                calendar.loaded = true;
                let mut steps = self.draw_calendar();
                steps.extend(self.calendar_page_ahead());
                steps
            }
            Reply::EventDetail { stamp, answer } if stamp == calendar.detail_stamp => {
                let when_open = calendar.when_open.take();
                if when_open == Some(WhenOpen::KnowGuests) {
                    if let (Ok(Some(detail)), Some(editor)) = (answer, calendar.editor.as_mut()) {
                        if editor.is_moving()
                            && let EventRole::Guest { organiser } = &detail.role
                        {
                            let to = organiser
                                .name
                                .clone()
                                .filter(|name| !name.trim().is_empty())
                                .unwrap_or_else(|| organiser.address.clone());
                            calendar.editor = None;
                            return self.reschedule_knowing(Some(to), Some(detail.role));
                        }
                        editor.knowing(&detail.role);
                    }
                    return self.draw_calendar();
                }
                if when_open == Some(WhenOpen::Delete) {
                    let Ok(Some(detail)) = answer else {
                        return Vec::new();
                    };
                    return self.delete_knowing(&detail.entry, detail.role);
                }
                if when_open == Some(WhenOpen::Join) {
                    let Ok(Some(detail)) = answer else {
                        return Vec::new();
                    };
                    return vec![Step::Show(match detail.call {
                        Some(link) => Intent::OpenInBrowser(link),
                        None => Intent::Toast {
                            text: "This event has no call link".to_owned(),
                            kind: crate::ToastKind::Notice,
                        },
                    })];
                }
                if when_open == Some(WhenOpen::Mail) {
                    let Ok(Some(detail)) = answer else {
                        return Vec::new();
                    };
                    let mut to: Vec<postio_model::EmailAddress> = Vec::new();
                    for address in detail
                        .organiser
                        .iter()
                        .chain(detail.attendees.iter().map(|(address, _)| address))
                    {
                        if !to.iter().any(|kept| kept.same_address(address)) {
                            to.push(address.clone());
                        }
                    }
                    return vec![Step::Show(Intent::Mailto(Box::new(
                        postio_model::mailto::Mailto {
                            to,
                            cc: Vec::new(),
                            bcc: Vec::new(),
                            subject: Some(detail.entry.title.clone()),
                            body: None,
                        },
                    )))];
                }
                let mut steps = Vec::new();
                let stretched = calendar.stretched.take();
                if let Ok(Some(detail)) = answer {
                    let edits = when_open == Some(WhenOpen::Edit) && editable(&detail);
                    if edits {
                        let mut editor = crate::event_editor::Editor::of(&detail);
                        if let Some(length) = stretched {
                            editor.lasting(length);
                        }
                        calendar.editor = Some(editor);
                    } else if when_open == Some(WhenOpen::Edit)
                        && stretched.is_none()
                        && matches!(detail.role, EventRole::Guest { .. })
                    {
                        calendar.editor = Some(crate::event_editor::Editor::noting(&detail));
                    }
                    calendar.open = Some(*detail);
                    if edits {
                        steps = self.read_calendars();
                    }
                }
                steps.extend(self.draw_calendar());
                steps
            }
            _ => Vec::new(),
        }
    }

    pub(crate) fn calendar_heard(&mut self, event: &postio_core::Event) -> Vec<Step> {
        if !matches!(event, postio_core::Event::CalendarChanged) {
            return Vec::new();
        }
        if self.policy.caps.calendar_grids {
            return self.grid_heard();
        }
        let Some(calendar) = self.calendar.as_mut() else {
            return Vec::new();
        };
        let ringed = calendar.current().map(|entry| entry.start);
        let first = calendar.entries.first().map(|entry| entry.start);
        calendar.stamp += 1;
        calendar.pending_cursor = calendar.follow.take().or(ringed);
        calendar.asked_before = false;
        calendar.asked_after = false;
        let from = match (first, calendar.pending_cursor) {
            (Some(first), Some(at)) => first.min(at),
            (first, at) => first.or(at).unwrap_or_else(|| self.now().timestamp()),
        };
        let calendar = self.calendar.as_ref().expect("checked above");
        let mut steps = vec![Step::Ask(Request::AgendaPage {
            anchor: AgendaAnchor::From(from),
            limit: AGENDA_PAGE,
            stamp: calendar.stamp,
            placement: Placement::Replace,
        })];
        if calendar.open.is_some() {
            steps.extend(self.calendar_open());
        }
        steps
    }

    pub(crate) fn draw_calendar(&self) -> Vec<Step> {
        let Some(calendar) = self.calendar.as_ref() else {
            return self.draw_grid();
        };
        let now = self.now();
        let today = now.date();
        if self.policy.caps.calendar_grids {
            let mut steps = self.draw_grid();
            steps.push(Step::Show(Intent::Calendar(Box::new(CalendarView {
                rows: Vec::new(),
                cursor: None,
                loaded: true,
                empty: None,
                footer: Vec::new(),
                open: calendar
                    .open
                    .as_ref()
                    .map(|detail| words::event_view(detail, &jiff::tz::TimeZone::system(), today)),
                popped: calendar.popped,
                open_keys: words::open_keys(
                    self.bar.keymap(),
                    calendar.open.as_ref().is_some_and(editable),
                ),
                editor: self.editor_view(),
                quick: self.quick_view(),
            }))));
            return steps;
        }
        let rows = words::agenda_rows(
            &calendar.entries,
            self.now().timestamp(),
            &jiff::tz::TimeZone::system(),
        );
        let cursor = calendar.cursor.and_then(|at| {
            let event = calendar.entries.get(at)?.cursor();
            rows.iter().position(|row| match row {
                AgendaRow::Occurrence(row) => row.cursor == event,
                AgendaRow::Day { .. } => false,
            })
        });
        let empty = (calendar.loaded && calendar.entries.is_empty())
            .then(|| words::empty_line("these weeks"));
        vec![Step::Show(Intent::Calendar(Box::new(CalendarView {
            rows,
            cursor,
            loaded: calendar.loaded,
            empty,
            footer: words::footer(self.bar.keymap()),
            open: calendar
                .open
                .as_ref()
                .map(|detail| words::event_view(detail, &jiff::tz::TimeZone::system(), today)),
            popped: calendar.popped,
            open_keys: words::open_keys(
                self.bar.keymap(),
                calendar.open.as_ref().is_some_and(editable),
            ),
            editor: self.editor_view(),
            quick: self.quick_view(),
        })))]
    }
}

fn editable(detail: &EventDetail) -> bool {
    detail.writable && !matches!(detail.role, EventRole::Guest { .. })
}

impl FocusController {
    fn delete_knowing(&mut self, entry: &AgendaEntry, role: EventRole) -> Vec<Step> {
        let Some(calendar) = self.calendar.as_mut() else {
            return Vec::new();
        };
        if matches!(role, EventRole::Guest { .. }) && entry.recurrence_id.is_none() {
            calendar.open = None;
            return self.verbs.post(postio_core::Command::DeclineEvent {
                event: postio_model::calendar::EventTarget {
                    occurrence: entry.cursor(),
                    recurrence_id: None,
                },
            });
        }
        let guests = matches!(role, EventRole::Organiser { .. });
        if entry.recurrence_id.is_some() || guests {
            let mut picker =
                crate::event_editor::Editor::deleting(entry, self.policy.caps.scope_step);
            picker.knowing(&role);
            calendar.editor = Some(picker);
            let mut steps = self.calendars_known();
            steps.extend(self.draw_calendar());
            return steps;
        }
        calendar.open = None;
        calendar.undo_follows = Some(entry.start);
        let mut steps = self.verbs.post(postio_core::Command::DeleteEvent {
            event: postio_model::calendar::EventTarget {
                occurrence: entry.cursor(),
                recurrence_id: None,
            },
            scope: None,
            tell_guests: false,
        });
        steps.extend(self.draw_calendar());
        steps
    }
}

pub(crate) fn is_destination(id: CommandId) -> bool {
    matches!(
        id,
        CommandId::GoToInbox
            | CommandId::GoToDrafts
            | CommandId::GoToSent
            | CommandId::GoToFlagged
            | CommandId::GoToArchive
            | CommandId::GoToSnoozed
            | CommandId::GoToOutbox
            | CommandId::GoToJunk
            | CommandId::GoToTrash
            | CommandId::GoToFolders
            | CommandId::OpenContacts
    )
}
