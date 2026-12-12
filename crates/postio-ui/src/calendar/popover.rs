use postio_core::{CommandId, Keymap};
use postio_model::calendar::Calendar;
use postio_model::ids::{AccountId, CalendarId};

use crate::calendar::quick_add::Marks;
use crate::hints::Hint;

pub const TOGGLES: [CommandId; 9] = [
    CommandId::ToggleCalendar1,
    CommandId::ToggleCalendar2,
    CommandId::ToggleCalendar3,
    CommandId::ToggleCalendar4,
    CommandId::ToggleCalendar5,
    CommandId::ToggleCalendar6,
    CommandId::ToggleCalendar7,
    CommandId::ToggleCalendar8,
    CommandId::ToggleCalendar9,
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PopoverRow {
    pub id: CalendarId,
    pub key: Option<String>,
    pub name: String,
    pub colour: String,
    pub shown: bool,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PopoverGroup {
    pub heading: String,
    pub rows: Vec<PopoverRow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarsPopover {
    pub title: String,
    pub groups: Vec<PopoverGroup>,
    pub keys: Vec<Hint>,
}

pub fn label(calendars: &[Calendar]) -> String {
    let shown = calendars.iter().filter(|calendar| calendar.shown).count();
    format!("Calendars {shown} of {}", calendars.len())
}

pub(crate) fn grouped<'a>(
    calendars: &'a [Calendar],
    addresses: &[(AccountId, String)],
) -> Vec<(String, Vec<&'a Calendar>)> {
    let mut groups: Vec<(Option<AccountId>, String, Vec<&Calendar>)> = Vec::new();
    let mut sorted: Vec<&Calendar> = calendars.iter().collect();
    sorted.sort_by_key(|calendar| (calendar.account.map(|id| id.get()), calendar.id.get()));
    for calendar in sorted {
        match groups.iter_mut().find(|group| group.0 == calendar.account) {
            Some(group) => group.2.push(calendar),
            None => {
                let heading = match calendar.account {
                    None => "On this computer".to_owned(),
                    Some(account) => addresses
                        .iter()
                        .find(|(id, _)| *id == account)
                        .map_or_else(|| "Account".to_owned(), |(_, address)| address.clone()),
                };
                groups.push((calendar.account, heading, vec![calendar]));
            }
        }
    }
    groups
        .into_iter()
        .map(|(_, heading, rows)| (heading, rows))
        .collect()
}

pub(crate) fn note(calendar: &Calendar, marks: &Marks) -> String {
    match (calendar.writable, calendar.default_for) {
        (false, _) => "read-only".to_owned(),
        (true, Some(default_for)) => format!("default {}", marks.said(default_for)),
        (true, None) => String::new(),
    }
}

pub fn order(calendars: &[Calendar], addresses: &[(AccountId, String)]) -> Vec<CalendarId> {
    grouped(calendars, addresses)
        .into_iter()
        .flat_map(|(_, rows)| rows.into_iter().map(|calendar| calendar.id))
        .collect()
}

pub fn popover(
    calendars: &[Calendar],
    addresses: &[(AccountId, String)],
    work_hours: (i8, i8),
    keymap: &Keymap,
) -> CalendarsPopover {
    let marks = Marks::of(calendars, work_hours);
    let mut at = 0;
    let groups = grouped(calendars, addresses)
        .into_iter()
        .map(|(heading, rows)| PopoverGroup {
            heading,
            rows: rows
                .into_iter()
                .map(|calendar| {
                    let key = TOGGLES
                        .get(at)
                        .and_then(|command| crate::hints::key(keymap, *command));
                    at += 1;
                    PopoverRow {
                        id: calendar.id,
                        key,
                        name: calendar.name.clone(),
                        colour: calendar.colour.clone().unwrap_or_default(),
                        shown: calendar.shown,
                        note: note(calendar, &marks),
                    }
                })
                .collect(),
        })
        .collect();
    let fixed = |key: &str, label: &str| Hint {
        key: key.to_owned(),
        label: label.to_owned(),
        command: None,
    };
    let first = crate::hints::key(keymap, CommandId::ToggleCalendar1);
    let last = crate::hints::key(keymap, CommandId::ToggleCalendar9);
    let keys = [
        first
            .zip(last)
            .map(|(first, last)| fixed(&format!("{first}-{last}"), "show or hide")),
        crate::hints::hint(keymap, CommandId::ShowAllCalendars, "show all"),
        crate::hints::hint(keymap, CommandId::Back, "close"),
    ]
    .into_iter()
    .flatten()
    .collect();
    CalendarsPopover {
        title: label(calendars),
        groups,
        keys,
    }
}
