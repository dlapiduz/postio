pub mod accounts;
pub mod card;
pub mod conflict;
pub mod detail;
pub mod editor;
pub mod grid;
pub mod load;
pub mod month;
pub mod popover;
pub mod quick_add;
pub mod screen;
pub mod settings;

use jiff::civil::Weekday;
use postio_model::calendar::{
    AgendaCursor, AgendaEntry, EventDetail, EventStatus, Frequency, Participation, Repeat,
};
use postio_model::ids::EventId;

use crate::contacts_view::thousands;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgendaRow {
    Day {
        date: jiff::civil::Date,
        label: String,
    },
    Occurrence(OccurrenceRow),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OccurrenceRow {
    pub event: EventId,
    pub cursor: AgendaCursor,
    pub time: String,
    pub title: String,
    pub location: String,
    pub calendar_name: String,
    pub colour: Option<String>,
    pub chip: Option<Chip>,
    pub queued: bool,
    pub past: bool,
    pub accessible: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Chip {
    Invite,
    Tentative,
    Declined,
    Clashes(String),
    Moved(String),
    Cancelled,
}

impl Chip {
    pub fn label(&self) -> String {
        match self {
            Chip::Invite => "Invite".to_owned(),
            Chip::Tentative => "Tentative".to_owned(),
            Chip::Declined => "Declined".to_owned(),
            Chip::Clashes(other) => format!("Clashes with {other}"),
            Chip::Moved(to) => format!("Moved to {to}"),
            Chip::Cancelled => "Cancelled".to_owned(),
        }
    }

    fn of(entry: &AgendaEntry) -> Option<Chip> {
        if entry.status == EventStatus::Cancelled {
            return Some(Chip::Cancelled);
        }
        match entry.my_partstat.as_deref() {
            Some("NEEDS-ACTION") => Some(Chip::Invite),
            Some("TENTATIVE") => Some(Chip::Tentative),
            Some("DECLINED") => Some(Chip::Declined),
            _ => None,
        }
    }
}

pub fn day_label(day: jiff::civil::Date, today: jiff::civil::Date) -> String {
    let date = if day.year() == today.year() {
        day.strftime("%A %-d %B").to_string()
    } else {
        day.strftime("%A %-d %B %Y").to_string()
    };
    match i64::from((day - today).get_days()) {
        0 => format!("Today \u{b7} {date}"),
        1 => format!("Tomorrow \u{b7} {date}"),
        _ => date,
    }
}

fn time_label(entry: &AgendaEntry, zone: &jiff::tz::TimeZone) -> String {
    if entry.all_day {
        return "All day".to_owned();
    }
    crate::times::time(entry.start.to_zoned_datetime(zone.clone()).time())
}

fn local_day(at: jiff::Timestamp, zone: &jiff::tz::TimeZone) -> jiff::civil::Date {
    at.to_zoned_datetime(zone.clone()).date()
}

pub fn agenda_rows(
    entries: &[AgendaEntry],
    now: jiff::Timestamp,
    zone: &jiff::tz::TimeZone,
) -> Vec<AgendaRow> {
    let today = local_day(now, zone);
    let mut rows = Vec::with_capacity(entries.len() + 4);
    let mut day = None;
    for entry in entries {
        let date = local_day(entry.start, zone);
        if day != Some(date) {
            day = Some(date);
            rows.push(AgendaRow::Day {
                date,
                label: day_label(date, today),
            });
        }
        let time = time_label(entry, zone);
        let mut accessible = vec![time.clone(), entry.title.clone()];
        if !entry.location.is_empty() {
            accessible.push(entry.location.clone());
        }
        accessible.push(calendar_words(&entry.calendar_name));
        rows.push(AgendaRow::Occurrence(OccurrenceRow {
            event: entry.event,
            cursor: entry.cursor(),
            time,
            title: entry.title.clone(),
            location: entry.location.clone(),
            calendar_name: entry.calendar_name.clone(),
            colour: entry.colour.clone(),
            chip: Chip::of(entry),
            queued: entry.queued,
            past: entry.end <= now,
            accessible: accessible.join(", "),
        }));
    }
    rows
}

pub(crate) fn calendar_words(name: &str) -> String {
    if name.to_lowercase().ends_with("calendar") || name == "On this computer" {
        name.to_owned()
    } else {
        format!("{name} calendar")
    }
}

pub fn empty_line(range: &str) -> String {
    format!("Nothing on {range}.")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundEvent {
    pub when: String,
    pub title: String,
    pub location: String,
    pub calendar_name: String,
    pub colour: Option<String>,
    pub accessible: String,
}

pub fn found_event(
    entry: &AgendaEntry,
    today: jiff::civil::Date,
    zone: &jiff::tz::TimeZone,
) -> FoundEvent {
    let day = local_day(entry.start, zone);
    let date = match i64::from((day - today).get_days()) {
        0 => "Today".to_owned(),
        1 => "Tomorrow".to_owned(),
        _ if day.year() == today.year() => day.strftime("%a %-d %b").to_string(),
        _ => day.strftime("%a %-d %b %Y").to_string(),
    };
    let when = format!("{date} \u{b7} {}", time_label(entry, zone));
    let mut accessible = vec![entry.title.clone(), when.clone()];
    if !entry.location.is_empty() {
        accessible.push(entry.location.clone());
    }
    accessible.push(calendar_words(&entry.calendar_name));
    FoundEvent {
        accessible: accessible.join(", "),
        when,
        title: entry.title.clone(),
        location: entry.location.clone(),
        calendar_name: entry.calendar_name.clone(),
        colour: entry.colour.clone(),
    }
}

pub fn ignored_hint(keywords: &[String]) -> Option<String> {
    let named: Vec<String> = keywords
        .iter()
        .map(|keyword| format!("{keyword}:"))
        .collect();
    match named.as_slice() {
        [] => None,
        [one] => Some(format!(
            "{one} means nothing for an event, so it narrows nothing"
        )),
        many => Some(format!(
            "{} mean nothing for an event, so they narrow nothing",
            many.join(" and ")
        )),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CalendarStrip {
    Synced,
    Syncing {
        calendar: String,
        done: u32,
        total: u32,
    },
    Offline {
        waiting: u32,
    },
    Failing {
        calendar: String,
        error: String,
    },
}

impl CalendarStrip {
    pub fn text(&self) -> String {
        match self {
            CalendarStrip::Synced => String::new(),
            CalendarStrip::Syncing {
                calendar,
                done,
                total,
            } => format!(
                "Syncing {} \u{b7} {} of {}",
                calendar_words(calendar),
                thousands(*done),
                thousands(*total)
            ),
            CalendarStrip::Offline { waiting } => format!(
                "Offline \u{b7} {waiting} {} waiting",
                if *waiting == 1 { "change" } else { "changes" }
            ),
            CalendarStrip::Failing { calendar, error } => {
                format!("{}: {error}", calendar_words(calendar))
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventView {
    pub title: String,
    pub when: String,
    pub zone: Option<String>,
    pub repeat: Option<String>,
    pub location: String,
    pub people: Vec<String>,
    pub notes: String,
    pub calendar: String,
    pub reminders: Vec<String>,
    pub banner: Option<String>,
}

pub fn event_view(
    detail: &EventDetail,
    zone: &jiff::tz::TimeZone,
    today: jiff::civil::Date,
) -> EventView {
    let entry = &detail.entry;
    let day = local_day(entry.start, zone);
    let day_words = match i64::from((day - today).get_days()) {
        0 => "Today".to_owned(),
        1 => "Tomorrow".to_owned(),
        _ => day.strftime("%a %-d %b").to_string(),
    };
    let when = if entry.all_day {
        format!("{day_words} \u{b7} All day")
    } else {
        format!(
            "{day_words} \u{b7} {}",
            crate::times::span(
                entry.start.to_zoned_datetime(zone.clone()).time(),
                entry.end.to_zoned_datetime(zone.clone()).time()
            )
        )
    };
    let mut people = Vec::new();
    if let Some(organiser) = &detail.organiser {
        people.push(format!("{}, organiser", person(organiser)));
    }
    for (attendee, answer) in &detail.attendees {
        if detail
            .organiser
            .as_ref()
            .is_some_and(|organiser| organiser.address == attendee.address)
        {
            continue;
        }
        people.push(format!("{}, {}", person(attendee), answer_words(*answer)));
    }
    EventView {
        title: entry.title.clone(),
        when,
        zone: detail.zone.clone(),
        repeat: detail.repeat.as_ref().map(repeat_words),
        location: entry.location.clone(),
        people,
        notes: detail.notes.clone(),
        calendar: calendar_words(&entry.calendar_name),
        reminders: detail
            .minutes_before
            .iter()
            .map(|minutes| reminder_words(*minutes))
            .collect(),
        banner: match &detail.role {
            postio_model::calendar::EventRole::Guest { organiser } => Some(guest_banner(organiser)),
            _ => None,
        },
    }
}

pub fn guest_banner(organiser: &postio_model::EmailAddress) -> String {
    let full = person(organiser);
    let first = full.split_whitespace().next().unwrap_or(&full).to_owned();
    format!(
        "You\u{2019}re a guest; {full} organises this. Your reply, reminders and private note \
         are yours to change. A new time or new guests go to {first} as a proposal."
    )
}

fn person(address: &postio_model::EmailAddress) -> String {
    address
        .name
        .clone()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| address.address.clone())
}

fn answer_words(answer: Participation) -> &'static str {
    match answer {
        Participation::NeedsAction => "not answered",
        Participation::Accepted => "accepted",
        Participation::Declined => "declined",
        Participation::Tentative => "tentative",
        Participation::Delegated => "delegated",
    }
}

pub(crate) fn reminder_words(minutes: i64) -> String {
    match minutes {
        0 => "At the start".to_owned(),
        1 => "1 minute before".to_owned(),
        m if m % (24 * 60) == 0 => plural(m / (24 * 60), "day"),
        m if m % 60 == 0 => plural(m / 60, "hour"),
        m => format!("{m} minutes before"),
    }
}

fn plural(n: i64, unit: &str) -> String {
    format!("{n} {unit}{} before", if n == 1 { "" } else { "s" })
}

const WEEKDAYS: [Weekday; 5] = [
    jiff::civil::Weekday::Monday,
    jiff::civil::Weekday::Tuesday,
    jiff::civil::Weekday::Wednesday,
    jiff::civil::Weekday::Thursday,
    jiff::civil::Weekday::Friday,
];

pub fn repeat_words(repeat: &Repeat) -> String {
    let unit = match repeat.frequency {
        Frequency::Daily => "day",
        Frequency::Weekly => "week",
        Frequency::Monthly => "month",
        Frequency::Yearly => "year",
    };
    let mut words = if repeat.frequency == Frequency::Weekly
        && repeat.interval <= 1
        && !repeat.weekdays.is_empty()
    {
        let mut days: Vec<Weekday> = repeat.weekdays.to_vec();
        days.sort_by_key(|day| day.to_monday_zero_offset());
        if days == WEEKDAYS {
            "Every weekday".to_owned()
        } else {
            let names: Vec<String> = days.iter().map(weekday_name).collect();
            format!("Every {}", join_and(&names))
        }
    } else if repeat.interval <= 1 {
        format!("Every {unit}")
    } else {
        format!("Every {} {unit}s", repeat.interval)
    };
    if let Some(until) = repeat.until {
        words.push_str(&format!(" until {}", until.strftime("%-d %b")));
    } else if let Some(count) = repeat.count {
        words.push_str(&format!(", {count} times"));
    }
    words
}

fn weekday_name(day: &Weekday) -> String {
    match day {
        jiff::civil::Weekday::Monday => "Monday",
        jiff::civil::Weekday::Tuesday => "Tuesday",
        jiff::civil::Weekday::Wednesday => "Wednesday",
        jiff::civil::Weekday::Thursday => "Thursday",
        jiff::civil::Weekday::Friday => "Friday",
        jiff::civil::Weekday::Saturday => "Saturday",
        jiff::civil::Weekday::Sunday => "Sunday",
    }
    .to_owned()
}

fn join_and(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

pub fn footer(keymap: &postio_core::Keymap) -> Vec<crate::hints::Hint> {
    use crate::hints::{hint, pair};
    use postio_core::CommandId;
    [
        pair(
            keymap,
            CommandId::NextMessage,
            CommandId::PrevMessage,
            "move",
        ),
        hint(keymap, CommandId::OpenMessage, "open"),
        hint(keymap, CommandId::NewEvent, "new event"),
        hint(keymap, CommandId::MoveEvent, "move to"),
        hint(keymap, CommandId::Delete, "delete"),
        hint(keymap, CommandId::Search, "search"),
        pair(
            keymap,
            CommandId::CalendarPrevious,
            CommandId::CalendarNext,
            "week",
        ),
        hint(keymap, CommandId::CalendarToday, "today"),
        hint(keymap, CommandId::PopOut, "own window"),
        hint(keymap, CommandId::Back, "back"),
    ]
    .into_iter()
    .flatten()
    .collect()
}

pub fn open_keys(keymap: &postio_core::Keymap, writable: bool) -> Vec<crate::hints::Hint> {
    use postio_core::CommandId;
    let verbs = [
        (CommandId::EditEvent, "edit"),
        (CommandId::MoveEvent, "move to"),
        (CommandId::Delete, "delete"),
        (CommandId::DuplicateEvent, "duplicate"),
    ];
    verbs
        .into_iter()
        .filter(|_| writable)
        .filter_map(|(id, label)| crate::hints::hint(keymap, id, label))
        .chain(crate::hints::hint(keymap, CommandId::Back, "close"))
        .collect()
}

/// The place a person goes, without the links that share a location with it: a call is shown
/// as a call (`detail::where_rows`), never as a place.
pub fn place_of(location: &str) -> String {
    location
        .split('\u{b7}')
        .map(str::trim)
        .filter(|part| {
            !part.is_empty() && !part.starts_with("https://") && !part.starts_with("http://")
        })
        .collect::<Vec<_>>()
        .join(" \u{b7} ")
}

#[cfg(test)]
mod place_tests {
    #[test]
    fn a_location_s_links_are_not_its_place() {
        assert_eq!(
            super::place_of("https://meet.google.com/abc-defg-hij \u{b7} Room 3B"),
            "Room 3B"
        );
        assert_eq!(super::place_of("https://zoom.us/j/1"), "");
        assert_eq!(super::place_of("Harbor Caf\u{e9}"), "Harbor Caf\u{e9}");
    }
}
