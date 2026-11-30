use postio_model::calendar::{Calendar, CalendarDefault, CalendarSync, QueuedKind, TroubleKind};
use postio_model::ids::{AccountId, CalendarId};

use super::popover::{grouped, note};
use super::quick_add::Marks;

pub const TITLE: &str = "Calendars";
pub const DESCRIPTION: &str = "Which calendars show, and where a new event goes.";
pub const STORED_IN: &str = "Stored in Postio's database, not config.toml";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarsSettings {
    pub accounts: Vec<SyncRow>,
    pub groups: Vec<SettingsGroup>,
    pub footer: String,
}

pub const SYNC_HEADING: &str = "Sync";
pub const SYNC_NOTE: &str = "Postio keeps working from what's on this computer. Changes wait here \
                             until an account is reachable. Calendars are checked every minute \
                             while Postio is open.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncRow {
    pub account: AccountId,
    pub title: String,
    pub detail: String,
    pub said: String,
    pub state: SyncState,
    pub action: Option<SyncAction>,
    pub changes: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncState {
    Healthy,
    Unreached,
    Broken,
    Waiting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncAction {
    SyncNow,
    Show,
    UpdatePassword,
}

impl SyncAction {
    pub fn label(self) -> &'static str {
        match self {
            SyncAction::SyncNow => "Sync now",
            SyncAction::Show => "Show",
            SyncAction::UpdatePassword => "Update password",
        }
    }
}

fn address_of(account: AccountId, addresses: &[(AccountId, String)]) -> String {
    addresses
        .iter()
        .find(|(id, _)| *id == account)
        .map_or_else(|| "An account".to_owned(), |(_, address)| address.clone())
}

fn clock(at: jiff::Timestamp, now: &jiff::ZonedDateTime) -> String {
    let at = at.to_zoned_datetime(now.time_zone().clone());
    if at.date() == now.date() {
        at.strftime("%H:%M").to_string()
    } else {
        at.strftime("%-d %b %H:%M").to_string()
    }
}

pub fn sync_rows(
    accounts: &[CalendarSync],
    addresses: &[(AccountId, String)],
    now: &jiff::ZonedDateTime,
) -> Vec<SyncRow> {
    let mut rows = Vec::new();
    for sync in accounts {
        let address = address_of(sync.account, addresses);
        let synced = sync.synced_at.map_or_else(
            || "not synced yet".to_owned(),
            |at| format!("synced {}", clock(at, now)),
        );
        let (state, detail, said, action) = match sync.trouble {
            None => (
                SyncState::Healthy,
                String::new(),
                synced,
                SyncAction::SyncNow,
            ),
            Some(trouble) => {
                let since = format!("since {}", clock(trouble.since, now));
                match trouble.kind {
                    TroubleKind::Unreachable => (
                        SyncState::Unreached,
                        "Postio can't reach the server. Changes wait here until it can.".to_owned(),
                        synced,
                        SyncAction::SyncNow,
                    ),
                    TroubleKind::Password => (
                        SyncState::Broken,
                        "The password stopped working. This happens when it is changed or an app \
                         password is revoked. Nothing is lost."
                            .to_owned(),
                        since,
                        SyncAction::UpdatePassword,
                    ),
                    TroubleKind::Refused => (
                        SyncState::Broken,
                        "The server refused Postio's requests. Nothing is lost.".to_owned(),
                        since,
                        SyncAction::SyncNow,
                    ),
                }
            }
        };
        rows.push(SyncRow {
            account: sync.account,
            title: address.clone(),
            detail,
            said,
            state,
            action: Some(action),
            changes: Vec::new(),
        });
        if sync.queued.is_empty() {
            continue;
        }
        let changes: Vec<String> = sync
            .queued
            .iter()
            .map(|change| {
                let title = change.title.as_deref().unwrap_or("an event");
                let kind = match change.kind {
                    QueuedKind::New => "new",
                    QueuedKind::Changed => "changed",
                    QueuedKind::Removed => "removed",
                };
                format!("{title} ({kind})")
            })
            .collect();
        let count = changes.len();
        rows.push(SyncRow {
            account: sync.account,
            title: format!(
                "Waiting to sync: {count} {}",
                if count == 1 { "change" } else { "changes" }
            ),
            detail: changes
                .iter()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .join(" \u{b7} "),
            said: address,
            state: SyncState::Waiting,
            action: Some(SyncAction::Show),
            changes,
        });
    }
    rows
}

pub fn trouble_line(
    accounts: &[CalendarSync],
    addresses: &[(AccountId, String)],
) -> Option<String> {
    accounts.iter().find_map(|sync| {
        let address = address_of(sync.account, addresses);
        match sync.trouble?.kind {
            TroubleKind::Password => Some(format!("{address} needs a new password")),
            TroubleKind::Refused => Some(format!("{address} can't sync its calendars")),
            TroubleKind::Unreachable => None,
        }
    })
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
    pub choices: Vec<(Option<CalendarDefault>, String)>,
}

pub fn settings(
    calendars: &[Calendar],
    addresses: &[(AccountId, String)],
    accounts: Vec<SyncRow>,
) -> CalendarsSettings {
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
        accounts,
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
