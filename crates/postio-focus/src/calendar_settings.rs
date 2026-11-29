use postio_model::calendar::{CalendarSetting, CalendarSettings};
use postio_model::ids::{AccountId, CalendarId};
use postio_ui::calendar::settings::{CalendarsView, Control, address, calendars};

use crate::feed::Step;
use crate::{FocusController, Intent, Request};

#[derive(Debug, Clone, Default)]
pub(crate) struct Settings {
    read: Option<CalendarSettings>,
    error: Option<String>,
}

impl FocusController {
    fn calendar_settings_view(&self) -> Option<CalendarsView> {
        let settings = self.calendar_settings.as_ref()?;
        Some(calendars(
            settings.read.as_ref()?,
            settings.error.as_deref(),
        ))
    }

    fn calendar_settings_shown(&self) -> Vec<Step> {
        self.calendar_settings_view()
            .map(|view| vec![Step::Show(Intent::CalendarSettings(Box::new(view)))])
            .unwrap_or_default()
    }

    pub(crate) fn calendar_settings_opened(&mut self) -> Vec<Step> {
        self.calendar_settings.get_or_insert_with(Settings::default);
        vec![Step::Ask(Request::CalendarSettings)]
    }

    pub(crate) fn calendar_control(&mut self, control: Control) -> Vec<Step> {
        match control {
            Control::Account(account) => self.calendar_account_switched(account),
            Control::Address { account, text } => self.calendar_address_entered(account, &text),
            Control::Shown(calendar) => self.calendar_shown_switched(calendar),
            Control::Reminder { calendar, minutes } => {
                self.calendar_reminder_chosen(calendar, minutes)
            }
        }
    }

    fn calendar_account_switched(&mut self, account: AccountId) -> Vec<Step> {
        let Some(found) = self
            .calendar_settings
            .as_ref()
            .and_then(|settings| settings.read.as_ref())
            .and_then(|read| read.accounts.iter().find(|row| row.account == account))
        else {
            return Vec::new();
        };
        if found.waits_for_browser_sign_in {
            return Vec::new();
        }
        let setting = if found.on {
            CalendarSetting::TurnOff(account)
        } else {
            CalendarSetting::TurnOn {
                account,
                typed: found.typed.clone(),
            }
        };
        vec![Step::Ask(Request::SetCalendar(setting))]
    }

    fn calendar_address_entered(&mut self, account: AccountId, text: &str) -> Vec<Step> {
        let Some(settings) = self.calendar_settings.as_mut() else {
            return Vec::new();
        };
        match address(text) {
            Ok(typed) => vec![Step::Ask(Request::SetCalendar(CalendarSetting::TurnOn {
                account,
                typed: Some(typed),
            }))],
            Err(why) => {
                settings.error = Some(why.to_owned());
                self.calendar_settings_shown()
            }
        }
    }

    fn calendar_shown_switched(&mut self, calendar: CalendarId) -> Vec<Step> {
        let Some(read) = self
            .calendar_settings
            .as_ref()
            .and_then(|settings| settings.read.as_ref())
        else {
            return Vec::new();
        };
        let Some(found) = std::iter::once(&read.local)
            .chain(read.accounts.iter().flat_map(|account| &account.calendars))
            .find(|choice| choice.id == calendar)
        else {
            return Vec::new();
        };
        vec![Step::Ask(Request::SetCalendar(CalendarSetting::Show {
            calendar,
            shown: !found.shown,
        }))]
    }

    fn calendar_reminder_chosen(
        &mut self,
        calendar: CalendarId,
        minutes: Option<u32>,
    ) -> Vec<Step> {
        if self.calendar_settings.is_none() {
            return Vec::new();
        }
        vec![Step::Ask(Request::SetCalendar(CalendarSetting::Remind {
            calendar,
            minutes,
        }))]
    }

    pub(crate) fn calendar_settings_read(
        &mut self,
        answer: Result<CalendarSettings, String>,
    ) -> Vec<Step> {
        let Some(settings) = self.calendar_settings.as_mut() else {
            return Vec::new();
        };
        match answer {
            Ok(read) => {
                settings.read = Some(read);
                settings.error = None;
            }
            Err(reason) => settings.error = Some(reason),
        }
        self.calendar_settings_shown()
    }
}
