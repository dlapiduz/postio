use postio_core::{Command, CommandId};
use postio_model::calendar::{
    AgendaEntry, Change, EditScope, EventDetail, EventFields, EventRole, EventTarget,
};
use postio_model::ids::CalendarId;
use postio_ui::calendar::editor::{self as words, EditorField, EditorView};
use postio_ui::calendar::quick_add::Choice;
use std::collections::HashMap;

use crate::FocusController;
use crate::feed::Step;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Edit,
    Move {
        keep: jiff::civil::Time,
        length: jiff::SignedDuration,
    },
    Delete,
    Note,
}

#[derive(Debug)]
pub(crate) struct Editor {
    mode: Mode,
    target: Option<EventTarget>,
    kept_on: Option<CalendarId>,
    recurs: bool,
    texts: HashMap<EditorField, String>,
    opened: Option<Opened>,
    scope: EditScope,
    guests: Option<Guests>,
    offered: Vec<(String, jiff::Timestamp)>,
    proposing: Option<String>,
    error: Option<String>,
    asking: Option<Asking>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Asking {
    send: bool,
}

/// A field still reading as it opened keeps what the event has: its instants are not parsed
/// again from a text that names no year, and a rule Postio cannot spell is not rewritten.
#[derive(Debug)]
struct Opened {
    texts: HashMap<EditorField, String>,
    start: jiff::Timestamp,
    end: jiff::Timestamp,
    all_day: bool,
    far_zone: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Span {
    start: jiff::Timestamp,
    end: jiff::Timestamp,
    all_day: bool,
}

fn midnight(day: jiff::civil::Date) -> Option<jiff::Timestamp> {
    day.to_zoned_datetime(jiff::tz::TimeZone::system())
        .ok()
        .map(|at| at.timestamp())
}

fn day_of(at: jiff::Timestamp) -> jiff::civil::Date {
    at.to_zoned_datetime(jiff::tz::TimeZone::system()).date()
}

fn days_between(start: jiff::Timestamp, end: jiff::Timestamp) -> i64 {
    i64::from((day_of(end) - day_of(start)).get_days()).max(1)
}

#[derive(Debug, Clone, Copy)]
struct Guests {
    count: usize,
    tell: bool,
}

impl Editor {
    pub(crate) fn new(now: jiff::ZonedDateTime) -> Self {
        let start = (now.clone() + jiff::SignedDuration::from_hours(1))
            .with()
            .minute(0)
            .second(0)
            .subsec_nanosecond(0)
            .build()
            .unwrap_or(now)
            .timestamp();
        let mut texts = HashMap::new();
        texts.insert(
            EditorField::Starts,
            words::start_text(start, &jiff::tz::TimeZone::system()),
        );
        texts.insert(
            EditorField::Ends,
            words::length_text(jiff::SignedDuration::from_hours(1)),
        );
        Editor {
            mode: Mode::Edit,
            target: None,
            kept_on: None,
            recurs: false,
            texts,
            opened: None,
            scope: EditScope::This,
            guests: None,
            offered: Vec::new(),
            proposing: None,
            error: None,
            asking: None,
        }
    }

    pub(crate) fn of(detail: &EventDetail) -> Self {
        let entry = &detail.entry;
        let zone = jiff::tz::TimeZone::system();
        let (starts, ends) = if entry.all_day {
            (
                words::day_text(day_of(entry.start)),
                words::days_text(days_between(entry.start, entry.end)),
            )
        } else {
            (
                words::start_text(entry.start, &zone),
                words::length_text(entry.end.duration_since(entry.start)),
            )
        };
        let people = detail
            .attendees
            .iter()
            .map(|(address, _)| address.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        let texts = HashMap::from([
            (EditorField::Title, entry.title.clone()),
            (EditorField::Starts, starts),
            (EditorField::Ends, ends),
            (
                EditorField::Repeat,
                detail
                    .repeat
                    .as_ref()
                    .map(postio_ui::calendar::repeat_words)
                    .unwrap_or_default(),
            ),
            (EditorField::Location, entry.location.clone()),
            (EditorField::Calendar, entry.calendar_name.clone()),
            (EditorField::People, people),
            (
                EditorField::Remind,
                words::reminders_text(&detail.minutes_before),
            ),
            (EditorField::Notes, detail.notes.clone()),
        ]);
        Editor {
            mode: Mode::Edit,
            target: Some(EventTarget {
                occurrence: entry.cursor(),
                recurrence_id: entry.recurrence_id.clone(),
            }),
            kept_on: Some(entry.calendar),
            recurs: detail.repeat.is_some() || entry.recurrence_id.is_some(),
            opened: Some(Opened {
                texts: texts.clone(),
                start: entry.start,
                end: entry.end,
                all_day: entry.all_day,
                far_zone: detail
                    .zone
                    .clone()
                    .filter(|kept| zone.iana_name() != Some(kept.as_str())),
            }),
            texts,
            scope: EditScope::This,
            guests: None,
            offered: Vec::new(),
            proposing: None,
            error: None,
            asking: None,
        }
    }

    /// What a guest may change: their reminders and a note nobody else sees.
    pub(crate) fn noting(detail: &EventDetail) -> Self {
        let texts = HashMap::from([
            (
                EditorField::Remind,
                words::reminders_text(&detail.minutes_before),
            ),
            (
                EditorField::Notes,
                detail.private_note.clone().unwrap_or_default(),
            ),
        ]);
        let mut editor = Editor::on(&detail.entry, Mode::Note);
        editor.recurs = false;
        editor.opened = Some(Opened {
            texts: texts.clone(),
            start: detail.entry.start,
            end: detail.entry.end,
            all_day: detail.entry.all_day,
            far_zone: None,
        });
        editor.texts = texts;
        editor
    }

    fn on(entry: &AgendaEntry, mode: Mode) -> Self {
        Editor {
            mode,
            target: Some(EventTarget {
                occurrence: entry.cursor(),
                recurrence_id: entry.recurrence_id.clone(),
            }),
            kept_on: Some(entry.calendar),
            recurs: entry.recurrence_id.is_some(),
            texts: HashMap::new(),
            opened: None,
            scope: EditScope::This,
            guests: None,
            offered: Vec::new(),
            proposing: None,
            error: None,
            asking: None,
        }
    }

    pub(crate) fn moving(entry: &AgendaEntry) -> Self {
        let keep = entry
            .start
            .to_zoned_datetime(jiff::tz::TimeZone::system())
            .time();
        Editor::on(
            entry,
            Mode::Move {
                keep,
                length: entry.end.duration_since(entry.start),
            },
        )
    }

    pub(crate) fn rescheduling(entry: &AgendaEntry, slots: &[jiff::Timestamp]) -> Self {
        let zone = jiff::tz::TimeZone::system();
        let mut mover = Editor::moving(entry);
        mover.offered = slots
            .iter()
            .map(|start| (words::start_text(*start, &zone), *start))
            .collect();
        if let Some((first, _)) = mover.offered.first() {
            mover.texts.insert(EditorField::Starts, first.clone());
        }
        mover
    }

    pub(crate) fn proposing(entry: &AgendaEntry, slots: &[jiff::Timestamp], to: &str) -> Self {
        let mut prompt = Editor::rescheduling(entry, slots);
        prompt.proposing = Some(format!("Propose a new time for {} to {to}", entry.title));
        prompt
    }

    /// `asked_alone` where which occurrences is a step of its own: a delete has nothing else
    /// to type, so it opens on the question.
    pub(crate) fn deleting(entry: &AgendaEntry, asked_alone: bool) -> Self {
        let mut editor = Editor::on(entry, Mode::Delete);
        if asked_alone && editor.recurs {
            editor.asking = Some(Asking { send: false });
        }
        editor
    }

    pub(crate) fn is_asking(&self) -> bool {
        self.asking.is_some()
    }

    pub(crate) fn lasting(&mut self, length: String) {
        self.texts.insert(EditorField::Ends, length);
    }

    pub(crate) fn is_moving(&self) -> bool {
        matches!(self.mode, Mode::Move { .. })
    }

    pub(crate) fn knowing(&mut self, role: &EventRole) {
        self.guests = match role {
            EventRole::Organiser { guests } => Some(Guests {
                count: *guests,
                tell: true,
            }),
            EventRole::Alone | EventRole::Guest { .. } => None,
        };
    }

    fn tell_guests(&self) -> bool {
        self.guests.is_some_and(|guests| guests.tell)
    }

    fn scope_sentences(&self, now: jiff::ZonedDateTime) -> Vec<(EditScope, String)> {
        use postio_ui::calendar::editor::{ScopeChange, scope_sentence};
        let Some(target) = &self.target else {
            return Vec::new();
        };
        let zone = jiff::tz::TimeZone::system();
        let was = target.occurrence.start.to_zoned_datetime(zone.clone());
        let change = match self.mode {
            Mode::Delete => ScopeChange::Goes { day: was.date() },
            _ => match self.moved_to(now) {
                Ok((start, _)) if start != target.occurrence.start => ScopeChange::Moves {
                    day: was.date(),
                    from: was.time(),
                    to: start.to_zoned_datetime(zone).time(),
                },
                _ => ScopeChange::Changes { day: was.date() },
            },
        };
        [EditScope::This, EditScope::ThisAndFollowing, EditScope::All]
            .into_iter()
            .map(|scope| (scope, scope_sentence(&change, scope)))
            .collect()
    }

    fn moved_to(
        &self,
        now: jiff::ZonedDateTime,
    ) -> Result<(jiff::Timestamp, jiff::Timestamp), String> {
        let Mode::Move { keep, length } = self.mode else {
            return self.when(now).map(|span| (span.start, span.end));
        };
        let typed = self.text(EditorField::Starts);
        if typed.trim().is_empty() {
            return Err(words::NO_MOVE_TIME.to_owned());
        }
        if let Some((_, start)) = self.offered.iter().find(|(label, _)| label == typed) {
            return Ok((*start, *start + length));
        }
        let start = postio_search::date::parse_move(typed, now, keep)
            .map(|at| at.clone().timestamp())
            .ok_or_else(|| words::unread_start(typed))?;
        Ok((start, start + length))
    }

    fn text(&self, field: EditorField) -> &str {
        self.texts.get(&field).map_or("", String::as_str)
    }

    fn untouched(&self, field: EditorField) -> bool {
        match &self.opened {
            Some(opened) => opened.texts.get(&field).map_or("", String::as_str) == self.text(field),
            None => self.text(field).trim().is_empty(),
        }
    }

    fn when(&self, now: jiff::ZonedDateTime) -> Result<Span, String> {
        let (starts, ends) = (self.text(EditorField::Starts), self.text(EditorField::Ends));
        let opened = self.opened.as_ref();
        let kept = |field| opened.filter(|_| self.untouched(field));
        let (start, all_day) = match kept(EditorField::Starts) {
            Some(opened) => (opened.start, opened.all_day),
            None => match postio_search::date::parse_day(starts, now.clone()) {
                Some(day) => (
                    midnight(day).ok_or_else(|| words::unread_start(starts))?,
                    true,
                ),
                None => (
                    postio_search::date::parse_when(starts, now.clone())
                        .map(|at| at.timestamp())
                        .ok_or_else(|| words::unread_start(starts))?,
                    false,
                ),
            },
        };
        let unread = || words::unread_end(ends);
        let end = match kept(EditorField::Ends).filter(|opened| opened.all_day == all_day) {
            Some(opened) if all_day => day_of(start)
                .checked_add(jiff::Span::new().days(days_between(opened.start, opened.end)))
                .ok()
                .and_then(midnight)
                .ok_or_else(unread)?,
            Some(opened) => start + (opened.end - opened.start),
            None if all_day => postio_search::date::parse_days_end(ends, day_of(start), now)
                .and_then(midnight)
                .ok_or_else(unread)?,
            None => postio_search::date::parse_end(
                ends,
                start.to_zoned_datetime(jiff::tz::TimeZone::system()),
            )
            .map(|at| at.timestamp())
            .ok_or_else(unread)?,
        };
        Ok(Span {
            start,
            end,
            all_day,
        })
    }

    fn when_said(&self, span: Span) -> String {
        if span.all_day {
            let last = day_of(span.end).yesterday().unwrap_or(day_of(span.start));
            return words::days_line(day_of(span.start), last.max(day_of(span.start)));
        }
        let line = words::when_line(span.start, span.end, &jiff::tz::TimeZone::system());
        let there = self
            .opened
            .as_ref()
            .and_then(|opened| opened.far_zone.as_deref())
            .and_then(|zone| words::zone_said(span.start, zone));
        match there {
            Some(there) => format!("{line} \u{b7} {there}"),
            None => line,
        }
    }

    fn fields(
        &self,
        now: jiff::ZonedDateTime,
        choices: &[Choice],
    ) -> Result<(EventFields, Option<CalendarId>), String> {
        let title = self.text(EditorField::Title).trim();
        if title.is_empty() {
            return Err(words::NO_TITLE.to_owned());
        }
        let span = self.when(now.clone())?;
        let repeat = if self.untouched(EditorField::Repeat) {
            Change::Keep
        } else {
            Change::To(words::read_repeat(self.text(EditorField::Repeat), now)?)
        };
        if self.recurs && self.scope == EditScope::This && repeat != Change::Keep {
            return Err(words::ONE_KEEPS_ITS_RULE.to_owned());
        }
        let reminders = if self.untouched(EditorField::Remind) {
            Change::Keep
        } else {
            Change::To(words::read_reminders(self.text(EditorField::Remind))?)
        };
        let calendar = if self.untouched(EditorField::Calendar) {
            None
        } else {
            Some(words::read_calendar(
                self.text(EditorField::Calendar),
                choices,
            )?)
        };
        Ok((
            EventFields {
                title: title.to_owned(),
                start: span.start,
                end: span.end,
                all_day: span.all_day,
                location: self.text(EditorField::Location).trim().to_owned(),
                notes: self.text(EditorField::Notes).to_owned(),
                attendees: postio_model::address::parse_list(self.text(EditorField::People)),
                reminders,
                repeat,
            },
            calendar,
        ))
    }

    fn inviting(&self) -> bool {
        !postio_model::address::parse_list(self.text(EditorField::People)).is_empty()
    }
}

impl FocusController {
    fn editor_kept_on(&self) -> Option<CalendarId> {
        self.calendar
            .as_ref()
            .and_then(|calendar| calendar.editor.as_ref())
            .and_then(|editor| editor.kept_on)
    }

    fn server_tells(&self, calendar: Option<CalendarId>) -> bool {
        self.grids
            .calendars
            .list
            .iter()
            .any(|known| Some(known.id) == calendar && known.schedules)
    }

    /// A card that names the guests has to know whether their calendar's server emails them.
    pub(crate) fn calendars_known(&mut self) -> Vec<Step> {
        if self.grids.calendars.list.is_empty() {
            self.read_calendars()
        } else {
            Vec::new()
        }
    }

    pub(crate) fn scope_asked(&self) -> bool {
        self.calendar
            .as_ref()
            .and_then(|calendar| calendar.editor.as_ref())
            .is_some_and(Editor::is_asking)
    }

    /// Every calendar an event can be written to, hidden ones too.
    fn kept_on(&self) -> Vec<Choice> {
        self.grids
            .calendars
            .list
            .iter()
            .filter(|calendar| calendar.writable)
            .map(|calendar| Choice {
                id: calendar.id,
                name: calendar.name.clone(),
                address: None,
            })
            .collect()
    }

    pub(crate) fn editor_view(&self) -> Option<EditorView> {
        let editor = self.calendar.as_ref()?.editor.as_ref()?;
        let now = self.now();
        let keymap = self.bar.keymap();
        let asks = self.policy.caps.scope_step && editor.recurs && editor.proposing.is_none();
        let (heading, fields, keys): (String, Vec<EditorField>, _) = match editor.mode {
            _ if editor.asking.is_some() => {
                let (doing, verb) = match (editor.mode, editor.asking) {
                    (Mode::Move { .. }, _) => ("Move", "move"),
                    (Mode::Delete, _) => ("Delete", "delete"),
                    (Mode::Edit, Some(Asking { send: true })) => ("Change", "save and invite"),
                    (Mode::Edit | Mode::Note, _) => ("Change", "save"),
                };
                (
                    words::asking_heading(doing),
                    Vec::new(),
                    words::verb_keys(keymap, CommandId::ScopeApply, verb),
                )
            }
            Mode::Edit => (
                words::heading(editor.target.is_some()).to_owned(),
                EditorField::ALL.to_vec(),
                words::keys(keymap, editor.inviting()),
            ),
            Mode::Move { .. } if editor.proposing.is_some() => (
                editor.proposing.clone().unwrap_or_default(),
                vec![EditorField::Starts],
                offer_keys(
                    words::verb_keys(keymap, CommandId::OpenMessage, "send by email"),
                    &editor.offered,
                ),
            ),
            Mode::Move { .. } => (
                postio_core::registry::get(CommandId::MoveEvent)
                    .title
                    .to_owned(),
                vec![EditorField::Starts],
                offer_keys(
                    words::verb_keys(keymap, CommandId::OpenMessage, "move"),
                    &editor.offered,
                ),
            ),
            Mode::Delete => (
                postio_core::registry::title_in(CommandId::Delete, postio_core::Context::Calendar)
                    .to_owned(),
                Vec::new(),
                words::verb_keys(keymap, CommandId::Delete, "delete"),
            ),
            Mode::Note => (
                words::NOTE_HEADING.to_owned(),
                vec![EditorField::Remind, EditorField::Notes],
                words::keys(keymap, false),
            ),
        };
        Some(EditorView {
            heading,
            fields: fields
                .iter()
                .map(|field| (*field, editor.text(*field).to_owned()))
                .collect(),
            when: match (&editor.mode, &editor.target) {
                (Mode::Move { length, .. }, Some(target))
                    if editor.text(EditorField::Starts).trim().is_empty() =>
                {
                    let start = target.occurrence.start;
                    Ok(words::where_now(
                        start,
                        start + *length,
                        &jiff::tz::TimeZone::system(),
                    ))
                }
                (Mode::Note, _) => Ok(words::NOTE_SAID.to_owned()),
                (Mode::Edit, _) => editor.when(now.clone()).map(|span| editor.when_said(span)),
                (Mode::Delete, Some(target)) => Ok(target
                    .occurrence
                    .start
                    .to_zoned_datetime(jiff::tz::TimeZone::system())
                    .strftime("%A %-d %B")
                    .to_string()),
                _ => editor.moved_to(now.clone()).map(|(start, end)| {
                    words::when_line(start, end, &jiff::tz::TimeZone::system())
                }),
            },
            scope: (editor.recurs && (!asks || editor.asking.is_some())).then_some(editor.scope),
            scope_sentences: if editor.recurs && (!asks || editor.asking.is_some()) {
                editor.scope_sentences(now)
            } else {
                Vec::new()
            },
            scope_keys: if editor.asking.is_some() {
                words::scope_keys(keymap)
            } else {
                Vec::new()
            },
            guests: editor
                .guests
                .filter(|_| editor.mode != Mode::Edit)
                .map(|guests| {
                    let deleting = editor.mode == Mode::Delete;
                    let fixed = self.server_tells(editor.kept_on);
                    words::GuestSwitch {
                        said: if fixed {
                            words::server_tells_sentence(guests.count, deleting)
                        } else {
                            words::guests_sentence(guests.count, deleting)
                        },
                        on: guests.tell || fixed,
                        fixed,
                    }
                }),
            suggestions: editor
                .offered
                .iter()
                .map(|(label, _)| label.clone())
                .collect(),
            error: editor.error.clone(),
            keys,
        })
    }

    pub(crate) fn editor_next_offer(&mut self) -> Vec<Step> {
        let Some(editor) = self
            .calendar
            .as_mut()
            .and_then(|calendar| calendar.editor.as_mut())
            .filter(|editor| !editor.offered.is_empty())
        else {
            return Vec::new();
        };
        let at = editor
            .offered
            .iter()
            .position(|(label, _)| label == editor.text(EditorField::Starts))
            .map_or(0, |at| (at + 1) % editor.offered.len());
        let next = editor.offered[at].0.clone();
        editor.texts.insert(EditorField::Starts, next);
        editor.error = None;
        self.draw_calendar()
    }

    pub(crate) fn editor_typed(&mut self, field: EditorField, text: String) -> Vec<Step> {
        let Some(editor) = self
            .calendar
            .as_mut()
            .and_then(|calendar| calendar.editor.as_mut())
        else {
            return Vec::new();
        };
        editor.texts.insert(field, text);
        editor.error = None;
        self.draw_calendar()
    }

    pub(crate) fn editor_scope(&mut self, scope: EditScope) -> Vec<Step> {
        let Some(editor) = self
            .calendar
            .as_mut()
            .and_then(|calendar| calendar.editor.as_mut())
        else {
            return Vec::new();
        };
        editor.scope = scope;
        self.draw_calendar()
    }

    pub(crate) fn editor_tell_guests(&mut self, on: bool) -> Vec<Step> {
        if self.server_tells(self.editor_kept_on()) {
            return self.draw_calendar();
        }
        let Some(guests) = self
            .calendar
            .as_mut()
            .and_then(|calendar| calendar.editor.as_mut())
            .and_then(|editor| editor.guests.as_mut())
        else {
            return Vec::new();
        };
        guests.tell = on;
        self.draw_calendar()
    }

    pub(crate) fn editor_command(&mut self, id: CommandId) -> Option<Vec<Step>> {
        let now = self.now();
        let choices = self.kept_on();
        let served = self.server_tells(self.editor_kept_on());
        let asks = self.policy.caps.scope_step;
        let calendar = self.calendar.as_mut()?;
        let editor = calendar.editor.as_mut()?;
        let asks = asks && editor.recurs && editor.proposing.is_none();
        let id = match (editor.asking, id) {
            (Some(_), CommandId::Back) if editor.mode != Mode::Delete => {
                editor.asking = None;
                editor.error = None;
                return Some(self.draw_calendar());
            }
            (Some(_), id) => {
                if let Some((scope, _)) = words::SCOPES.iter().find(|(_, key)| *key == id) {
                    editor.scope = *scope;
                    editor.error = None;
                    return Some(self.draw_calendar());
                }
                match (id, editor.mode, editor.asking) {
                    (CommandId::ScopeApply, Mode::Delete, _) => CommandId::Delete,
                    (CommandId::ScopeApply, Mode::Move { .. }, _) => CommandId::OpenMessage,
                    (CommandId::ScopeApply, Mode::Edit, Some(Asking { send: true })) => {
                        CommandId::SaveAndSendEvent
                    }
                    (CommandId::ScopeApply, Mode::Edit, _) => CommandId::SaveEvent,
                    (id, ..) => id,
                }
            }
            (None, id) => id,
        };
        let confirming = matches!(
            id,
            CommandId::SaveEvent
                | CommandId::SaveAndSendEvent
                | CommandId::OpenMessage
                | CommandId::Delete
        );
        if asks && editor.asking.is_none() && confirming {
            let ready = match editor.mode {
                Mode::Edit if id == CommandId::OpenMessage => return Some(Vec::new()),
                Mode::Edit if id == CommandId::SaveAndSendEvent && !editor.inviting() => {
                    return Some(Vec::new());
                }
                Mode::Edit => editor.fields(now.clone(), &choices).map(|_| ()),
                Mode::Move { .. } => editor.moved_to(now.clone()).map(|_| ()),
                Mode::Delete | Mode::Note => Ok(()),
            };
            // One occurrence cannot take a rule; that is the picker's to say once it is chosen.
            let ready = ready.or_else(|error| {
                if error == words::ONE_KEEPS_ITS_RULE {
                    Ok(())
                } else {
                    Err(error)
                }
            });
            match ready {
                Ok(()) => {
                    editor.asking = Some(Asking {
                        send: id == CommandId::SaveAndSendEvent,
                    });
                    editor.error = None;
                }
                Err(error) => editor.error = Some(error),
            }
            return Some(self.draw_calendar());
        }
        if editor.mode == Mode::Note {
            let reminders = match id {
                CommandId::Back => {
                    calendar.editor = None;
                    return Some(self.draw_calendar());
                }
                CommandId::CheatSheet => return None,
                CommandId::SaveEvent if editor.untouched(EditorField::Remind) => Change::Keep,
                CommandId::SaveEvent => {
                    match words::read_reminders(editor.text(EditorField::Remind)) {
                        Ok(minutes) => Change::To(minutes),
                        Err(error) => {
                            editor.error = Some(error);
                            return Some(self.draw_calendar());
                        }
                    }
                }
                _ => return Some(Vec::new()),
            };
            let command = Command::NoteEvent {
                event: editor.target.clone()?,
                note: editor.text(EditorField::Notes).to_owned(),
                reminders,
            };
            calendar.editor = None;
            let mut steps = self.verbs.post(command);
            steps.extend(self.draw_calendar());
            return Some(steps);
        }
        if editor.mode != Mode::Edit {
            let confirm = matches!(
                id,
                CommandId::SaveEvent | CommandId::OpenMessage | CommandId::Delete
            );
            if id == CommandId::Back {
                calendar.editor = None;
                return Some(self.draw_calendar());
            }
            if !confirm {
                return (id != CommandId::CheatSheet).then(Vec::new);
            }
            let event = editor.target.clone()?;
            let scope = editor.recurs.then_some(editor.scope);
            let tell_guests = editor.tell_guests() || (served && editor.guests.is_some());
            let command = match editor.mode {
                Mode::Move { .. } if editor.proposing.is_some() => match editor.moved_to(now) {
                    Ok((start, _)) => Command::ProposeTime {
                        event: Some(event),
                        start: Some(start),
                    },
                    Err(error) => {
                        editor.error = Some(error);
                        return Some(self.draw_calendar());
                    }
                },
                Mode::Move { .. } => match editor.moved_to(now) {
                    Ok((start, _)) => {
                        calendar.follow = Some(start);
                        Command::MoveEventTo {
                            event,
                            start,
                            scope,
                            tell_guests,
                        }
                    }
                    Err(error) => {
                        editor.error = Some(error);
                        return Some(self.draw_calendar());
                    }
                },
                _ => {
                    calendar.undo_follows = Some(event.occurrence.start);
                    Command::DeleteEvent {
                        event,
                        scope,
                        tell_guests,
                    }
                }
            };
            calendar.editor = None;
            calendar.open = None;
            let mut steps = self.verbs.post(command);
            steps.extend(self.draw_calendar());
            return Some(steps);
        }
        let send = match id {
            CommandId::Back => {
                calendar.editor = None;
                return Some(self.draw_calendar());
            }
            CommandId::SaveEvent => false,
            CommandId::SaveAndSendEvent if editor.inviting() => true,
            CommandId::CheatSheet => return None,
            _ => return Some(Vec::new()),
        };
        let (fields, kept_on) = match editor.fields(now, &choices) {
            Ok(fields) => fields,
            Err(error) => {
                editor.error = Some(error);
                return Some(self.draw_calendar());
            }
        };
        let event = editor.target.clone();
        let scope = editor.recurs.then_some(editor.scope);
        calendar.editor = None;
        calendar.open = None;
        calendar.follow = Some(fields.start);
        let command = if send {
            Command::SaveAndSendEvent {
                event,
                calendar: kept_on,
                fields: Some(fields),
                scope,
            }
        } else {
            Command::SaveEvent {
                event,
                calendar: kept_on,
                fields: Some(fields),
                scope,
            }
        };
        let mut steps = self.verbs.post(command);
        steps.extend(self.draw_calendar());
        Some(steps)
    }
}

fn offer_keys(
    mut keys: Vec<postio_ui::hints::Hint>,
    offered: &[(String, jiff::Timestamp)],
) -> Vec<postio_ui::hints::Hint> {
    if !offered.is_empty() {
        keys.insert(
            0,
            postio_ui::hints::Hint {
                key: "Tab".to_owned(),
                label: "next free time".to_owned(),
                command: None,
            },
        );
    }
    keys
}
