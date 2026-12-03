//! Settings ▸ Calendars: GTK calls `postio_ui::calendar::settings` directly; this is the Mac's wrapper.

use postio_model::calendar::CalendarDefault;
use postio_model::ids::{AccountId, CalendarId};
use postio_ui::calendar::settings::{
    self, CalendarsSettings, SettingsRow, SyncAction, SyncRow, SyncState,
};

use crate::Session;

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SyncStateFfi {
    Healthy,
    Unreached,
    Broken,
    Waiting,
}

impl From<SyncState> for SyncStateFfi {
    fn from(state: SyncState) -> Self {
        match state {
            SyncState::Healthy => SyncStateFfi::Healthy,
            SyncState::Unreached => SyncStateFfi::Unreached,
            SyncState::Broken => SyncStateFfi::Broken,
            SyncState::Waiting => SyncStateFfi::Waiting,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SyncActionFfi {
    SyncNow,
    Show,
    UpdatePassword,
}

impl SyncActionFfi {
    pub fn label(self) -> &'static str {
        match self {
            SyncActionFfi::SyncNow => SyncAction::SyncNow.label(),
            SyncActionFfi::Show => SyncAction::Show.label(),
            SyncActionFfi::UpdatePassword => SyncAction::UpdatePassword.label(),
        }
    }
}

impl From<SyncAction> for SyncActionFfi {
    fn from(action: SyncAction) -> Self {
        match action {
            SyncAction::SyncNow => SyncActionFfi::SyncNow,
            SyncAction::Show => SyncActionFfi::Show,
            SyncAction::UpdatePassword => SyncActionFfi::UpdatePassword,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CalendarSyncRowFfi {
    pub account: i64,
    pub title: String,
    pub detail: String,
    pub said: String,
    pub state: SyncStateFfi,
    pub action: Option<SyncActionFfi>,
    pub changes: Vec<String>,
}

impl From<SyncRow> for CalendarSyncRowFfi {
    fn from(row: SyncRow) -> Self {
        CalendarSyncRowFfi {
            account: row.account.get(),
            title: row.title,
            detail: row.detail,
            said: row.said,
            state: row.state.into(),
            action: row.action.map(Into::into),
            changes: row.changes,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CalendarOffRowFfi {
    pub account: i64,
    pub title: String,
    pub detail: String,
}

impl From<settings::OffRow> for CalendarOffRowFfi {
    fn from(row: settings::OffRow) -> Self {
        CalendarOffRowFfi {
            account: row.account.get(),
            title: row.title,
            detail: row.detail,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CalendarDefaultFfi {
    WorkHours,
    OutsideWorkHours,
}

impl From<CalendarDefault> for CalendarDefaultFfi {
    fn from(value: CalendarDefault) -> Self {
        match value {
            CalendarDefault::WorkHours => CalendarDefaultFfi::WorkHours,
            CalendarDefault::OutsideWorkHours => CalendarDefaultFfi::OutsideWorkHours,
        }
    }
}

impl From<CalendarDefaultFfi> for CalendarDefault {
    fn from(value: CalendarDefaultFfi) -> Self {
        match value {
            CalendarDefaultFfi::WorkHours => CalendarDefault::WorkHours,
            CalendarDefaultFfi::OutsideWorkHours => CalendarDefault::OutsideWorkHours,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CalendarDefaultChoiceFfi {
    pub value: Option<CalendarDefaultFfi>,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CalendarReminderChoiceFfi {
    pub minutes: Option<u32>,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CalendarSettingsRowFfi {
    pub id: i64,
    pub name: String,
    pub colour: String,
    pub shown: bool,
    pub note: String,
    pub default_for: Option<CalendarDefaultFfi>,
    pub choices: Vec<CalendarDefaultChoiceFfi>,
    pub reminder: Option<u32>,
    pub reminders: Vec<CalendarReminderChoiceFfi>,
}

impl From<SettingsRow> for CalendarSettingsRowFfi {
    fn from(row: SettingsRow) -> Self {
        CalendarSettingsRowFfi {
            id: row.id.get(),
            name: row.name,
            colour: row.colour,
            shown: row.shown,
            note: row.note,
            default_for: row.default_for.map(Into::into),
            choices: row
                .choices
                .into_iter()
                .map(|(value, label)| CalendarDefaultChoiceFfi {
                    value: value.map(Into::into),
                    label,
                })
                .collect(),
            reminder: row.reminder,
            reminders: row
                .reminders
                .into_iter()
                .map(|(minutes, label)| CalendarReminderChoiceFfi { minutes, label })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CalendarSettingsGroupFfi {
    pub heading: String,
    pub rows: Vec<CalendarSettingsRowFfi>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CalendarsSettingsFfi {
    pub accounts: Vec<CalendarSyncRowFfi>,
    pub off: Vec<CalendarOffRowFfi>,
    pub groups: Vec<CalendarSettingsGroupFfi>,
    pub footer: String,
}

impl From<CalendarsSettings> for CalendarsSettingsFfi {
    fn from(view: CalendarsSettings) -> Self {
        CalendarsSettingsFfi {
            accounts: view.accounts.into_iter().map(Into::into).collect(),
            off: view.off.into_iter().map(Into::into).collect(),
            groups: view
                .groups
                .into_iter()
                .map(|group| CalendarSettingsGroupFfi {
                    heading: group.heading,
                    rows: group.rows.into_iter().map(Into::into).collect(),
                })
                .collect(),
            footer: view.footer,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CalendarsTurnOffQuestionFfi {
    pub heading: String,
    pub body: String,
}

/// `turn_off_question` is pure: converting back keeps the words from drifting off GTK's dialog.
#[uniffi::export]
pub fn calendars_turn_off_question(
    accounts: Vec<CalendarSyncRowFfi>,
    account: i64,
) -> Option<CalendarsTurnOffQuestionFfi> {
    let rows: Vec<SyncRow> = accounts
        .into_iter()
        .map(|row| SyncRow {
            account: AccountId::from(row.account),
            title: row.title,
            detail: row.detail,
            said: row.said,
            state: match row.state {
                SyncStateFfi::Healthy => SyncState::Healthy,
                SyncStateFfi::Unreached => SyncState::Unreached,
                SyncStateFfi::Broken => SyncState::Broken,
                SyncStateFfi::Waiting => SyncState::Waiting,
            },
            action: None,
            changes: row.changes,
        })
        .collect();
    let (heading, body) = settings::turn_off_question(&rows, AccountId::from(account))?;
    Some(CalendarsTurnOffQuestionFfi { heading, body })
}

#[uniffi::export]
pub fn calendars_sync_action_label(action: SyncActionFfi) -> String {
    action.label().to_owned()
}

#[uniffi::export]
pub fn calendars_turn_off_label() -> String {
    settings::TURN_OFF.to_owned()
}

#[uniffi::export]
pub fn calendars_sync_note() -> String {
    settings::SYNC_NOTE.to_owned()
}

#[uniffi::export]
pub fn calendars_reminders_note() -> String {
    settings::REMINDERS_NOTE.to_owned()
}

#[uniffi::export]
pub fn calendars_sync_heading() -> String {
    settings::SYNC_HEADING.to_owned()
}

#[uniffi::export]
pub fn calendars_settings_title() -> String {
    settings::TITLE.to_owned()
}

#[uniffi::export]
pub fn calendars_settings_description() -> String {
    settings::DESCRIPTION.to_owned()
}

#[uniffi::export]
pub fn calendars_settings_stored_in() -> String {
    settings::STORED_IN.to_owned()
}

#[uniffi::export]
impl Session {
    /// Reads what is known now and asks for a fresher copy, answered by `FocusCalendarsSettings`.
    pub fn focus_calendars_settings_opened(&self) {
        self.focus_driver()
            .input(postio_focus::Input::CalendarsSettingsOpened);
    }

    pub fn focus_calendars_settings_closed(&self) {
        self.focus_driver()
            .input(postio_focus::Input::CalendarsSettingsClosed);
    }

    pub fn focus_calendars_settings(&self) -> CalendarsSettingsFfi {
        self.focus_driver().calendars_settings().into()
    }

    pub fn focus_calendars_sync_now(&self) {
        self.focus_driver()
            .input(postio_focus::Input::CalendarsSyncNow);
    }

    pub fn focus_calendar_set_shown(&self, calendar: i64, shown: bool) {
        self.focus_driver()
            .input(postio_focus::Input::CalendarShownSet {
                calendar: calendar_id(calendar),
                shown,
            });
    }

    pub fn focus_calendar_set_reminder(&self, calendar: i64, minutes: Option<u32>) {
        self.focus_driver()
            .input(postio_focus::Input::CalendarReminderSet {
                calendar: calendar_id(calendar),
                minutes,
            });
    }

    pub fn focus_calendar_set_default_for(
        &self,
        calendar: i64,
        default_for: Option<CalendarDefaultFfi>,
    ) {
        self.focus_driver()
            .input(postio_focus::Input::CalendarDefaultSet {
                calendar: calendar_id(calendar),
                default_for: default_for.map(Into::into),
            });
    }
}

fn calendar_id(id: i64) -> CalendarId {
    CalendarId::from(id)
}
