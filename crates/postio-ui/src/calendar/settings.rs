use postio_model::calendar::{
    Calendar, CalendarDefault, CalendarOffer, CalendarSync, OfferKind, QueuedKind, TroubleKind,
};
use postio_model::ids::{AccountId, CalendarId};

use super::popover::{grouped, note};
use super::quick_add::Marks;

pub const TITLE: &str = "Calendars";
pub const DESCRIPTION: &str = "Which calendars show, and where a new event goes.";
pub const STORED_IN: &str = "Stored in Postio's database, not config.toml";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarsSettings {
    pub accounts: Vec<SyncRow>,
    pub off: Vec<OffRow>,
    pub groups: Vec<SettingsGroup>,
    pub work_hours: WorkHoursRow,
    pub footer: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkHoursRow {
    pub label: String,
    pub text: String,
    pub placeholder: String,
    pub note: String,
    pub error: Option<String>,
}

pub fn work_hours_text((from, to): (i8, i8)) -> String {
    format!("{from}-{to}")
}

/// Two whole hours of one day, the first before the second: `9-18`, `8 to 17`, `7:00–15:00`.
pub fn read_work_hours(typed: &str) -> Result<(i8, i8), String> {
    let unread = || {
        format!(
            "Postio reads work hours as two whole hours, like 9-18, not \u{201c}{typed}\u{201d}"
        )
    };
    let hour = |word: &str| {
        let word = word.trim();
        word.strip_suffix(":00")
            .unwrap_or(word)
            .parse::<i8>()
            .ok()
            .filter(|hour| (0..=24).contains(hour))
    };
    let (from, to) = ["\u{2013}", "-", " to "]
        .iter()
        .find_map(|joint| typed.split_once(joint))
        .ok_or_else(unread)?;
    match (hour(from), hour(to)) {
        (Some(from), Some(to)) if from < to => Ok((from, to)),
        _ => Err(unread()),
    }
}

pub const SYNC_HEADING: &str = "Sync";
pub const OFF_HEADING: &str = "Mail accounts without calendars";
pub const TURN_ON: &str = "Turn on";
pub const REMINDERS_NOTE: &str = "Reminders need Postio running. One missed while it was closed \
                                  shows when Postio opens, up to 12 hours late.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OffRow {
    pub account: AccountId,
    pub title: String,
    pub detail: String,
}

pub fn off_rows(offers: &[CalendarOffer]) -> Vec<OffRow> {
    offers
        .iter()
        .filter(|offer| !offer.on && offer.kind != OfferKind::Google)
        .map(|offer| OffRow {
            account: offer.account,
            title: offer.address.clone(),
            detail: match &offer.provider {
                Some(provider) => format!("{provider}'s calendars, synced with this account"),
                None => "Any calendar server that speaks CalDAV".to_owned(),
            },
        })
        .collect()
}

pub const REMINDERS: [Option<u32>; 7] = [
    None,
    Some(0),
    Some(5),
    Some(10),
    Some(30),
    Some(60),
    Some(1440),
];

pub fn reminder_label(minutes: Option<u32>) -> String {
    match minutes {
        None => "No reminder".to_owned(),
        Some(0) => "At the start".to_owned(),
        Some(1440) => "A day before".to_owned(),
        Some(60) => "An hour before".to_owned(),
        Some(minutes) => format!("{minutes} minutes before"),
    }
}
pub const SYNC_NOTE: &str = "Postio keeps working offline. Changes wait here \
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
        crate::times::time(at.time())
    } else {
        format!(
            "{} {}",
            at.strftime("%-d %b"),
            crate::times::time(at.time())
        )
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

pub const TURN_OFF: &str = "Turn off";

pub fn turn_off_question(rows: &[SyncRow], account: AccountId) -> Option<(String, String)> {
    let mine = || rows.iter().filter(move |row| row.account == account);
    let address = &mine().find(|row| row.state != SyncState::Waiting)?.title;
    let losing: usize = mine()
        .filter(|row| row.state == SyncState::Waiting)
        .map(|row| row.changes.len())
        .sum();
    let mut body =
        "Its calendars leave this computer. They stay on the server, and Turn on brings \
                    them back."
            .to_owned();
    match losing {
        0 => {}
        1 => body.push_str(" 1 change not yet synced is lost."),
        n => body.push_str(&format!(" {n} changes not yet synced are lost.")),
    }
    Some((format!("Turn off calendars for {address}?"), body))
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
    pub reminder: Option<u32>,
    pub reminders: Vec<(Option<u32>, String)>,
}

pub fn settings(
    calendars: &[Calendar],
    addresses: &[(AccountId, String)],
    accounts: Vec<SyncRow>,
    off: Vec<OffRow>,
    work_hours: (i8, i8),
) -> CalendarsSettings {
    let marks = Marks::of(calendars, work_hours);
    let choices: Vec<(Option<CalendarDefault>, String)> = [
        None,
        Some(CalendarDefault::WorkHours),
        Some(CalendarDefault::OutsideWorkHours),
    ]
    .into_iter()
    .map(|default_for| {
        let label = match default_for {
            None => "Not chosen for a time".to_owned(),
            Some(default_for) => format!("New events {}", marks.said(default_for)),
        };
        (default_for, label)
    })
    .collect();
    let reminders: Vec<(Option<u32>, String)> = REMINDERS
        .into_iter()
        .map(|minutes| (minutes, reminder_label(minutes)))
        .collect();
    CalendarsSettings {
        accounts,
        off,
        groups: grouped(calendars, addresses)
            .into_iter()
            .map(|(heading, rows)| SettingsGroup {
                heading: if rows.iter().all(|calendar| calendar.account.is_none()) {
                    String::new()
                } else {
                    heading
                },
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
                        reminder: calendar.default_alarm_minutes,
                        reminders: reminders.clone(),
                    })
                    .collect(),
            })
            .collect(),
        work_hours: WorkHoursRow {
            label: "Work hours".to_owned(),
            text: work_hours_text(work_hours),
            placeholder: "9-18".to_owned(),
            note: "On weekdays. They decide which calendar a new event is offered and when \
                   Reschedule looks for a free time."
                .to_owned(),
            error: None,
        },
        footer: "A new event goes on the calendar chosen for its time, or On this computer when \
                 none is, unless someone you invite shares a domain with one of your accounts. \
                 Quick add says which, and why."
            .to_owned(),
    }
}
