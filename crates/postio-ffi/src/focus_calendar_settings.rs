//! Settings ▸ Calendars: GTK calls `postio_ui::calendar::settings` directly; this is the Mac's wrapper.

use postio_model::calendar::CalendarDefault;
use postio_model::ids::{AccountId, CalendarId};
use postio_ui::calendar::settings::{
    self, CalendarsSettings, SettingsRow, SyncAction, SyncRow, SyncState,
};

use crate::Session;

ffi_enum! {
    pub enum SyncStateFfi from SyncState {
        Healthy,
        Unreached,
        Broken,
        Waiting,
    }
}

ffi_enum! {
    pub enum SyncActionFfi from SyncAction {
        SyncNow,
        Show,
        UpdatePassword,
    }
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

ffi_record! {
    pub struct CalendarSyncRowFfi from SyncRow {
        pub account: i64 => id,
        pub title: String,
        pub detail: String,
        pub said: String,
        pub state: SyncStateFfi => into,
        pub action: Option<SyncActionFfi> => opt,
        pub changes: Vec<String>,
    }
}

ffi_record! {
    pub struct CalendarOffRowFfi from settings::OffRow {
        pub account: i64 => id,
        pub title: String,
        pub detail: String,
    }
}

ffi_enum! {
    pub enum CalendarDefaultFfi <-> CalendarDefault {
        WorkHours,
        OutsideWorkHours,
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

ffi_record! {
    pub struct CalendarSettingsRowFfi from (row: SettingsRow) {
        pub id: i64 => id,
        pub name: String,
        pub colour: String,
        pub shown: bool,
        pub note: String,
        pub default_for: Option<CalendarDefaultFfi> => opt,
        pub choices: Vec<CalendarDefaultChoiceFfi> = row
            .choices
            .into_iter()
            .map(|(value, label)| CalendarDefaultChoiceFfi {
                value: value.map(Into::into),
                label,
            })
            .collect(),
        pub reminder: Option<u32>,
        pub reminders: Vec<CalendarReminderChoiceFfi> = row
            .reminders
            .into_iter()
            .map(|(minutes, label)| CalendarReminderChoiceFfi { minutes, label })
            .collect(),
    }
}

ffi_record! {
    pub struct CalendarSettingsGroupFfi from settings::SettingsGroup {
        pub heading: String,
        pub rows: Vec<CalendarSettingsRowFfi> => vec,
    }
}

ffi_record! {
    pub struct WorkHoursRowFfi from postio_ui::calendar::settings::WorkHoursRow {
        pub label: String,
        pub text: String,
        pub placeholder: String,
        pub note: String,
        pub error: Option<String>,
    }
}

ffi_record! {
    pub struct CalendarsSettingsFfi from CalendarsSettings {
        pub accounts: Vec<CalendarSyncRowFfi> => vec,
        pub off: Vec<CalendarOffRowFfi> => vec,
        pub groups: Vec<CalendarSettingsGroupFfi> => vec,
        pub work_hours: WorkHoursRowFfi => into,
        pub footer: String,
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
pub fn calendars_off_heading() -> String {
    settings::OFF_HEADING.to_owned()
}

#[uniffi::export]
pub fn calendars_turn_on_label() -> String {
    settings::TURN_ON.to_owned()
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

    /// The work hours as typed, handed over when the field is confirmed or left.
    pub fn focus_calendar_set_work_hours(&self, typed: String) {
        self.focus_driver()
            .input(postio_focus::Input::CalendarWorkHoursSet(typed));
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
