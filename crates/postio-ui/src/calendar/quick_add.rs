use jiff::civil::{Date, Time};
use jiff::{SignedDuration, Timestamp, ZonedDateTime};
use postio_core::{CommandId, Keymap};
use postio_model::EmailAddress;
use postio_model::calendar::{AgendaEntry, Calendar, CalendarDefault, Change, EventFields};
use postio_model::ids::CalendarId;
use postio_search::quick_add::{Defaults, Length, When, parse};

use crate::hints::Hint;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickRow {
    pub label: String,
    pub value: String,
    pub from: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickAddView {
    pub text: String,
    pub rows: Vec<QuickRow>,
    pub strip: Option<String>,
    pub keys: Vec<Hint>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub id: CalendarId,
    pub name: String,
    pub address: Option<String>,
}

/// A name typed after "with", as Contacts answered it; `typed` is lowercased.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invited {
    pub typed: String,
    pub name: String,
    pub address: String,
}

/// The names after "with" that are not addresses, lowercased: what Contacts is asked for.
pub fn names_to_find(text: &str, now: &ZonedDateTime, choices: &[Choice]) -> Vec<String> {
    parse(text, now.clone(), &defaults(choices))
        .invitees
        .into_iter()
        .map(|found| found.value.to_lowercase())
        .filter(|name| !name.contains('@'))
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Marks {
    pub work: Option<CalendarId>,
    pub outside: Option<CalendarId>,
    pub work_hours: (i8, i8),
}

impl Marks {
    pub fn of(calendars: &[Calendar], work_hours: (i8, i8)) -> Marks {
        let marked = |wanted| {
            calendars
                .iter()
                .find(|calendar| calendar.default_for == Some(wanted))
                .map(|calendar| calendar.id)
        };
        Marks {
            work: marked(CalendarDefault::WorkHours),
            outside: marked(CalendarDefault::OutsideWorkHours),
            work_hours,
        }
    }

    pub fn said(&self, default_for: CalendarDefault) -> String {
        let (from, to) = self.work_hours;
        match default_for {
            CalendarDefault::WorkHours => format!("{from}:00\u{2013}{to}:00 on weekdays"),
            CalendarDefault::OutsideWorkHours => "outside work hours".to_owned(),
        }
    }
}

impl Default for Marks {
    fn default() -> Self {
        Marks {
            work: None,
            outside: None,
            work_hours: (9, 18),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Nearby<'a> {
    pub entries: &'a [AgendaEntry],
    pub loaded: (Date, Date),
    pub viewing: Date,
}

fn domain(address: &str) -> Option<&str> {
    address.rsplit_once('@').map(|(_, domain)| domain)
}

pub fn default_calendar(
    choices: &[Choice],
    marks: &Marks,
    invitees: &[String],
    at: &ZonedDateTime,
) -> Option<(CalendarId, String)> {
    let present = |id: Option<CalendarId>| id.filter(|id| choices.iter().any(|c| c.id == *id));
    if !invitees.is_empty() {
        let shared = choices.iter().find_map(|choice| {
            let mine = domain(choice.address.as_deref()?)?;
            invitees
                .iter()
                .any(|invitee| {
                    domain(invitee).is_some_and(|theirs| theirs.eq_ignore_ascii_case(mine))
                })
                .then(|| (choice.id, format!("shares {mine} with who you invite")))
        });
        if shared.is_some() {
            return shared;
        }
        if let Some(outside) = present(marks.outside) {
            return Some((
                outside,
                "someone invited is outside your work domains".to_owned(),
            ));
        }
    } else {
        let weekday = at.weekday().to_monday_one_offset() <= 5;
        let (from, to) = marks.work_hours;
        let working = weekday && (from..to).contains(&at.hour());
        let (marked, why) = if working {
            (
                marks.work,
                format!("work hours, {from}:00\u{2013}{to}:00 on weekdays"),
            )
        } else {
            (marks.outside, "outside work hours".to_owned())
        };
        if let Some(marked) = present(marked) {
            return Some((marked, why));
        }
    }
    choices
        .iter()
        .find(|choice| choice.address.is_none())
        .or(choices.first())
        .map(|choice| (choice.id, "no calendar is marked for new events".to_owned()))
}

fn defaults(calendars: &[Choice]) -> Defaults {
    Defaults {
        length: SignedDuration::from_hours(1),
        lengths: vec![
            ("lunch".to_owned(), SignedDuration::from_hours(1)),
            ("coffee".to_owned(), SignedDuration::from_mins(30)),
            ("call".to_owned(), SignedDuration::from_mins(30)),
        ],
        calendars: calendars.iter().map(|choice| choice.name.clone()).collect(),
    }
}

fn quoted(words: &str) -> String {
    format!("from \u{201c}{words}\u{201d}")
}

fn clock(at: &ZonedDateTime) -> String {
    crate::times::time(at.time())
}

fn strip(start: &ZonedDateTime, end: &ZonedDateTime, nearby: Nearby<'_>) -> String {
    let mut said = format!("{} around {}", start.strftime("%A %-d %B"), clock(start));
    let (first, past) = nearby.loaded;
    if !(first..past).contains(&start.date()) {
        said.push('.');
        return said;
    }
    let zone = start.time_zone().clone();
    let (from, to) = (start.timestamp(), end.timestamp());
    let same_day: Vec<&AgendaEntry> = nearby
        .entries
        .iter()
        .filter(|entry| {
            !entry.all_day && entry.start.to_zoned_datetime(zone.clone()).date() == start.date()
        })
        .collect();
    let clashes: Vec<&str> = same_day
        .iter()
        .filter(|entry| entry.start < to && entry.end > from)
        .map(|entry| entry.title.as_str())
        .collect();
    if !clashes.is_empty() {
        said.push_str(&format!(". Clashes with {}.", clashes.join(", ")));
        return said;
    }
    let local = |at: Timestamp| clock(&at.to_zoned_datetime(zone.clone()));
    let before = same_day
        .iter()
        .map(|entry| entry.end)
        .filter(|end| *end <= from)
        .max();
    let after = same_day
        .iter()
        .map(|entry| entry.start)
        .filter(|start| *start >= to)
        .min();
    said.push_str(&match (before, after) {
        (Some(before), Some(after)) => {
            format!(". Free from {} to {}.", local(before), local(after))
        }
        (None, Some(after)) => format!(". Free until {}.", local(after)),
        (Some(before), None) => format!(". Free from {} on.", local(before)),
        (None, None) => ". Nothing else that day.".to_owned(),
    });
    said
}

fn keys(keymap: &Keymap, inviting: &[EmailAddress]) -> Vec<Hint> {
    let fixed = |key: &str, label: &str, command| Hint {
        key: key.to_owned(),
        label: label.to_owned(),
        command,
    };
    let who = match inviting {
        [one] => one.name.clone().unwrap_or_else(|| one.address.clone()),
        many => format!("{} people", many.len()),
    };
    let invite = (!inviting.is_empty())
        .then(|| {
            crate::hints::hint(
                keymap,
                CommandId::SaveAndSendEvent,
                &format!("create and invite {who}"),
            )
        })
        .flatten();
    [
        Some(fixed("Return", "create", Some(CommandId::SaveEvent))),
        invite,
        Some(fixed("Tab", "calendar", None)),
        Some(
            crate::hints::hint(keymap, CommandId::Back, "cancel")
                .unwrap_or_else(|| fixed("Escape", "cancel", Some(CommandId::Back))),
        ),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn next_hour(now: &ZonedDateTime, viewing: Date) -> ZonedDateTime {
    let hour = now.hour().saturating_add(1).min(23);
    let day = if viewing > now.date() {
        viewing
    } else {
        now.date()
    };
    day.to_datetime(Time::new(hour, 0, 0, 0).unwrap_or(Time::MIN))
        .to_zoned_datetime(now.time_zone().clone())
        .unwrap_or_else(|_| now.clone())
}

#[allow(clippy::too_many_arguments)]
pub fn quick_add(
    text: &str,
    now: &ZonedDateTime,
    nearby: Nearby<'_>,
    choices: &[Choice],
    marks: &Marks,
    chosen: Option<CalendarId>,
    people: &[Invited],
    keymap: &Keymap,
) -> (QuickAddView, Option<(EventFields, CalendarId)>) {
    let parsed = parse(text, now.clone(), &defaults(choices));
    let title = parsed.what.value.trim().to_owned();
    let mut rows = vec![QuickRow {
        label: "What".to_owned(),
        value: title.clone(),
        from: String::new(),
    }];
    let (start, end, all_day, from) = match parsed.when.as_ref() {
        Some(found) => match &found.value {
            When::At { start, end, length } => {
                let mut from = quoted(&found.words(text));
                match length {
                    Length::Keyword(word) => {
                        from.push_str(&format!(" \u{b7} your usual length for {word}"))
                    }
                    Length::Default => from.push_str(" \u{b7} 1 hour, your default"),
                    Length::Typed => {}
                }
                (start.clone(), end.clone(), false, from)
            }
            When::AllDay(day) => {
                let start = day
                    .to_zoned_datetime(now.time_zone().clone())
                    .unwrap_or_else(|_| now.clone());
                let end = start
                    .checked_add(SignedDuration::from_hours(24))
                    .unwrap_or_else(|_| start.clone());
                (start, end, true, quoted(&found.words(text)))
            }
        },
        None => {
            let start = next_hour(now, nearby.viewing);
            let end = start
                .checked_add(SignedDuration::from_hours(1))
                .unwrap_or_else(|_| start.clone());
            let from = if nearby.viewing > now.date() {
                "the day in view, at the next hour from now"
            } else {
                "the next hour"
            };
            (start, end, false, from.to_owned())
        }
    };
    rows.push(QuickRow {
        label: "When".to_owned(),
        value: if all_day {
            format!("{} \u{b7} All day", start.strftime("%a %-d %b"))
        } else {
            format!(
                "{}, {}\u{2013}{}",
                start.strftime("%a %-d %b"),
                clock(&start),
                clock(&end)
            )
        },
        from,
    });
    if let Some(found) = &parsed.place {
        rows.push(QuickRow {
            label: "Where".to_owned(),
            value: found.value.clone(),
            from: quoted(&found.words(text)),
        });
    }
    let mut attendees: Vec<EmailAddress> = Vec::new();
    for found in &parsed.invitees {
        let typed = found.value.to_lowercase();
        let (value, from) = if typed.contains('@') {
            attendees.push(EmailAddress::new(None::<String>, found.value.clone()));
            (found.value.clone(), quoted(&found.words(text)))
        } else if let Some(known) = people.iter().find(|known| known.typed == typed) {
            attendees.push(EmailAddress::new(
                Some(known.name.clone()),
                known.address.clone(),
            ));
            (
                format!("{} \u{b7} {}", known.name, known.address),
                "from Contacts".to_owned(),
            )
        } else {
            (
                found.value.clone(),
                "not in Contacts: type an address to invite".to_owned(),
            )
        };
        rows.push(QuickRow {
            label: "Invite".to_owned(),
            value,
            from,
        });
    }
    if let Some(found) = &parsed.reminder {
        rows.push(QuickRow {
            label: "Reminder".to_owned(),
            value: format!("{} minutes before", found.value.as_mins()),
            from: quoted(&found.words(text)),
        });
    }
    let typed_calendar = parsed.calendar.as_ref().and_then(|found| {
        choices
            .iter()
            .find(|choice| choice.name == found.value)
            .map(|choice| (choice.id, quoted(&found.words(text))))
    });
    let calendar = chosen
        .filter(|id| choices.iter().any(|choice| choice.id == *id))
        .map(|id| (id, "chosen with Tab".to_owned()))
        .or(typed_calendar)
        .or_else(|| {
            let invitees: Vec<String> = if attendees.is_empty() {
                parsed.invitees.iter().map(|f| f.value.clone()).collect()
            } else {
                attendees.iter().map(|who| who.address.clone()).collect()
            };
            default_calendar(choices, marks, &invitees, &start)
        });
    if let Some((id, why)) = &calendar {
        let name = choices
            .iter()
            .find(|choice| choice.id == *id)
            .map(|choice| choice.name.clone())
            .unwrap_or_default();
        rows.push(QuickRow {
            label: "Calendar".to_owned(),
            value: name,
            from: why.clone(),
        });
    }
    let strip = (!all_day).then(|| strip(&start, &end, nearby));
    let made = calendar.filter(|_| !title.is_empty()).map(|(id, _)| {
        (
            EventFields {
                title,
                start: start.timestamp(),
                end: end.timestamp(),
                all_day,
                location: parsed.place.map(|found| found.value).unwrap_or_default(),
                notes: String::new(),
                attendees: attendees.clone(),
                reminders: parsed.reminder.map_or(Change::Keep, |found| {
                    Change::To(vec![found.value.as_mins()])
                }),
                repeat: Change::Keep,
            },
            id,
        )
    });
    (
        QuickAddView {
            text: text.to_owned(),
            rows,
            strip,
            keys: keys(keymap, &attendees),
        },
        made,
    )
}
