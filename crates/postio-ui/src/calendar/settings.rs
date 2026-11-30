//! Settings > Calendars: each calendar shown or hidden, and the two it puts new events on (spec 017
//! D14).

use postio_model::calendar::{Calendar, CalendarDefault};
use postio_model::ids::{AccountId, CalendarId};

use super::popover::{grouped, note};
use super::quick_add::Marks;

pub const TITLE: &str = "Calendars";
pub const DESCRIPTION: &str = "Which calendars show, and where a new event goes.";
pub const STORED_IN: &str = "Stored in Postio's database, not config.toml";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarsSettings {
    pub groups: Vec<SettingsGroup>,
    pub footer: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsGroup {
    pub heading: String,
    pub rows: Vec<SettingsRow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsRow {
    pub id: CalendarId,
    pub name: String,
    pub colour: String,
    pub shown: bool,
    pub note: String,
    pub default_for: Option<CalendarDefault>,
    /// Empty for a calendar Postio cannot write to.
    pub choices: Vec<(Option<CalendarDefault>, String)>,
}

pub fn settings(calendars: &[Calendar], addresses: &[(AccountId, String)]) -> CalendarsSettings {
    let marks = Marks::of(calendars);
    let choices: Vec<(Option<CalendarDefault>, String)> = [
        None,
        Some(CalendarDefault::WorkHours),
        Some(CalendarDefault::OutsideWorkHours),
    ]
    .into_iter()
    .map(|default_for| {
        let label = match default_for {
            None => "Not a default".to_owned(),
            Some(default_for) => format!("Default {}", marks.said(default_for)),
        };
        (default_for, label)
    })
    .collect();
    CalendarsSettings {
        groups: grouped(calendars, addresses)
            .into_iter()
            .map(|(heading, rows)| SettingsGroup {
                heading,
                rows: rows
                    .into_iter()
                    .map(|calendar| SettingsRow {
                        id: calendar.id,
                        name: calendar.name.clone(),
                        colour: calendar.colour.clone().unwrap_or_default(),
                        shown: calendar.shown,
                        note: note(calendar, &marks),
                        default_for: calendar.default_for,
                        choices: if calendar.writable {
                            choices.clone()
                        } else {
                            Vec::new()
                        },
                    })
                    .collect(),
            })
            .collect(),
        footer: "A new event goes on the calendar for its time, unless someone you invite shares \
                 a domain with one of your accounts. Quick add says which, and why."
            .to_owned(),
    }
}
