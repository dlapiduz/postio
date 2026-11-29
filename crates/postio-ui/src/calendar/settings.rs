use postio_model::calendar::{CalendarAccount, CalendarChoice, CalendarSettings};
use postio_model::ids::{AccountId, CalendarId};

pub const TITLE: &str = "Calendars";

pub const DESCRIPTION: &str =
    "Which accounts' calendars sync, which calendars show, and when they remind you.";

pub const REMINDERS_NEED_POSTIO: &str = "Reminders show only while Postio is running. One missed \
     while it was closed shows once when Postio starts, if it is less than 12 hours old.";

pub const ENTER_ADDRESS: &str = "Enter a calendar address";

pub const HTTPS_ONLY: &str = "A calendar address starts with https://";

pub const REMINDERS: [Option<u32>; 8] = [
    None,
    Some(0),
    Some(5),
    Some(10),
    Some(15),
    Some(30),
    Some(60),
    Some(1440),
];

pub fn reminder_label(minutes: Option<u32>) -> String {
    match minutes {
        None => "No reminder".to_owned(),
        Some(0) => "At the start".to_owned(),
        Some(1440) => "1 day before".to_owned(),
        Some(60) => "1 hour before".to_owned(),
        Some(minutes) => format!("{minutes} minutes before"),
    }
}

pub fn next_reminder(minutes: Option<u32>) -> Option<u32> {
    let at = REMINDERS.iter().position(|offered| *offered == minutes);
    REMINDERS[at.map_or(0, |at| (at + 1) % REMINDERS.len())]
}

pub fn address(typed: &str) -> Result<String, &'static str> {
    let typed = typed.trim();
    match typed.strip_prefix("https://") {
        Some(rest) if !rest.is_empty() && !rest.contains(char::is_whitespace) => {
            Ok(typed.to_owned())
        }
        _ => Err(HTTPS_ONLY),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Control {
    Account(AccountId),
    Address {
        account: AccountId,
        text: String,
    },
    Shown(CalendarId),
    Reminder {
        calendar: CalendarId,
        minutes: Option<u32>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarsView {
    pub groups: Vec<GroupView>,
    pub reminders_note: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupView {
    pub title: String,
    pub account: Option<AccountId>,
    pub switch: Option<SwitchView>,
    pub status: String,
    pub address: Option<AddressView>,
    pub calendars: Vec<CalendarRow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitchView {
    pub label: String,
    pub on: bool,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddressView {
    pub label: String,
    pub value: String,
    pub placeholder: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarRow {
    pub id: CalendarId,
    pub name: String,
    pub shown: bool,
    pub reminder: String,
    pub minutes_before: Option<u32>,
    pub error: Option<String>,
}

fn row(choice: &CalendarChoice) -> CalendarRow {
    CalendarRow {
        id: choice.id,
        name: choice.name.clone(),
        shown: choice.shown,
        reminder: reminder_label(choice.minutes_before),
        minutes_before: choice.minutes_before,
        error: choice.error.as_deref().map(|error| {
            match error {
                "forbidden" => "The server refused this calendar's password",
                _ => "This calendar did not sync",
            }
            .to_owned()
        }),
    }
}

fn status(account: &CalendarAccount) -> &'static str {
    if account.waits_for_browser_sign_in {
        return "Not yet for an account that signs in through the browser";
    }
    let addressed = account.preset_address || account.typed.is_some();
    match (account.on, addressed, account.calendars.len()) {
        (false, true, _) => "Off",
        (false, false, _) => "Off. Enter this account's calendar address to sync it",
        (true, false, _) => "On, but Postio needs this account's calendar address",
        (true, true, 0) => "On. Looking for calendars",
        (true, true, _) => "On",
    }
}

fn group(account: &CalendarAccount) -> GroupView {
    let address =
        (!account.preset_address && !account.waits_for_browser_sign_in).then(|| AddressView {
            label: ENTER_ADDRESS.to_owned(),
            value: account.typed.clone().unwrap_or_default(),
            placeholder: "https://".to_owned(),
        });
    GroupView {
        title: account.address.clone(),
        account: Some(account.account),
        switch: Some(SwitchView {
            label: "Sync this account's calendars".to_owned(),
            on: account.on,
            enabled: !account.waits_for_browser_sign_in,
        }),
        status: status(account).to_owned(),
        address,
        calendars: account.calendars.iter().map(row).collect(),
    }
}

pub fn calendars(settings: &CalendarSettings, error: Option<&str>) -> CalendarsView {
    let local = GroupView {
        title: settings.local.name.clone(),
        account: None,
        switch: None,
        status: "Never leaves this computer".to_owned(),
        address: None,
        calendars: vec![row(&settings.local)],
    };
    CalendarsView {
        groups: std::iter::once(local)
            .chain(settings.accounts.iter().map(group))
            .collect(),
        reminders_note: REMINDERS_NEED_POSTIO.to_owned(),
        error: error.map(str::to_owned),
    }
}
