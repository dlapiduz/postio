use postio_core::CommandId;
use postio_model::calendar::{Calendar, CalendarSync};
use postio_model::ids::{AccountId, CalendarId};
use postio_ui::calendar::quick_add::{self as words, Choice, Marks, Nearby, QuickAddView};
use postio_ui::calendar::settings::{
    CalendarsSettings, off_rows, settings, sync_rows, trouble_line,
};

use crate::feed::Step;
use crate::{FocusController, Intent, Reply, Request};

#[derive(Debug, Default)]
pub(crate) struct Quick {
    text: String,
    chosen: Option<CalendarId>,
    people: Vec<words::Invited>,
    asked: Vec<String>,
}

#[derive(Debug, Default)]
pub(crate) struct Calendars {
    pub(crate) list: Vec<Calendar>,
    pub(crate) addresses: Vec<(AccountId, String)>,
    pub(crate) read: bool,
    pub(crate) settings_open: bool,
    sync: Vec<CalendarSync>,
    pub(crate) offers: Vec<postio_model::calendar::CalendarOffer>,
    pub(crate) adding: Option<crate::calendar_accounts::Adding>,
    sync_read_once: bool,
    sync_stamp: u64,
    trouble: Option<String>,
    stamp: u64,
    work_hours: Option<(i8, i8)>,
    hours_unread: Option<(String, String)>,
}

impl Calendars {
    /// 9 to 18 until the store has answered.
    pub(crate) fn hours(&self) -> (i8, i8) {
        self.work_hours.unwrap_or((9, 18))
    }
}

impl FocusController {
    pub(crate) fn read_calendars(&mut self) -> Vec<Step> {
        let calendars = &mut self.grids.calendars;
        calendars.stamp += 1;
        vec![
            Step::Ask(Request::Calendars {
                stamp: calendars.stamp,
            }),
            Step::Ask(Request::CalendarSync {
                stamp: self.next_sync_stamp(),
            }),
            Step::Ask(Request::WorkHours),
        ]
    }

    fn settings_redrawn(&self) -> Vec<Step> {
        if !self.grids.calendars.settings_open {
            return Vec::new();
        }
        vec![Step::Show(Intent::CalendarsSettings(Box::new(
            self.calendars_settings_view(),
        )))]
    }

    pub(crate) fn work_hours_typed(&mut self, typed: String) -> Vec<Step> {
        let calendars = &mut self.grids.calendars;
        match postio_ui::calendar::settings::read_work_hours(&typed) {
            Ok(hours) => {
                calendars.hours_unread = None;
                if hours == calendars.hours() {
                    return self.settings_redrawn();
                }
                vec![Step::Ask(Request::SetWorkHours {
                    from: hours.0,
                    to: hours.1,
                })]
            }
            Err(why) => {
                calendars.hours_unread = Some((typed, why));
                self.settings_redrawn()
            }
        }
    }

    pub(crate) fn work_hours_read(&mut self, answer: Result<(i8, i8), String>) -> Vec<Step> {
        match answer {
            Ok(hours) => self.grids.calendars.work_hours = Some(hours),
            Err(error) => {
                tracing::warn!(%error, "the work hours were not read");
                return Vec::new();
            }
        }
        let mut steps = self.draw_calendar();
        steps.extend(self.settings_redrawn());
        steps
    }

    pub(crate) fn next_sync_stamp(&mut self) -> u64 {
        self.grids.calendars.sync_stamp += 1;
        self.grids.calendars.sync_stamp
    }

    pub(crate) fn calendar_sync_first_read(&mut self) -> Vec<Step> {
        if std::mem::replace(&mut self.grids.calendars.sync_read_once, true) {
            return Vec::new();
        }
        vec![Step::Ask(Request::CalendarSync {
            stamp: self.next_sync_stamp(),
        })]
    }

    pub(crate) fn calendar_sync_heard(&mut self, event: &postio_core::Event) -> Vec<Step> {
        if !matches!(event, postio_core::Event::CalendarChanged) {
            return Vec::new();
        }
        if self.grids.calendars.read {
            return self.read_calendars();
        }
        vec![Step::Ask(Request::CalendarSync {
            stamp: self.next_sync_stamp(),
        })]
    }

    pub(crate) fn calendar_sync_read(
        &mut self,
        stamp: u64,
        answer: Result<Vec<CalendarSync>, String>,
    ) -> Vec<Step> {
        if stamp < self.grids.calendars.sync_stamp {
            return Vec::new();
        }
        let sync = match answer {
            Ok(sync) => sync,
            Err(error) => {
                tracing::warn!(%error, "the calendars' sync was not read");
                return Vec::new();
            }
        };
        self.grids.calendars.sync = sync;
        let mut steps = self.trouble_told();
        if self.grids.calendars.settings_open {
            steps.push(Step::Show(Intent::CalendarsSettings(Box::new(
                self.calendars_settings_view(),
            ))));
        }
        steps
    }

    fn trouble_told(&mut self) -> Vec<Step> {
        let calendars = &mut self.grids.calendars;
        if !calendars.read {
            calendars.stamp += 1;
            return vec![Step::Ask(Request::Calendars {
                stamp: calendars.stamp,
            })];
        }
        let trouble = trouble_line(&calendars.sync, &calendars.addresses);
        if trouble == calendars.trouble {
            return Vec::new();
        }
        calendars.trouble.clone_from(&trouble);
        vec![Step::Show(Intent::CalendarTrouble(trouble))]
    }

    pub(crate) fn calendars_read(&mut self, reply: Reply) -> Vec<Step> {
        let Reply::Calendars { answer, .. } = reply else {
            return Vec::new();
        };
        let (list, accounts) = match answer {
            Ok(found) => found,
            Err(error) => {
                tracing::warn!(%error, "the calendars were not read");
                return Vec::new();
            }
        };
        let shown = |list: &[Calendar]| -> Vec<CalendarId> {
            list.iter()
                .filter(|calendar| calendar.shown)
                .map(|calendar| calendar.id)
                .collect()
        };
        let calendars = &mut self.grids.calendars;
        let moved = calendars.read && shown(&calendars.list) != shown(&list);
        calendars.list = list;
        calendars.addresses = accounts
            .into_iter()
            .map(|account| (account.id, account.address.address.clone()))
            .collect();
        calendars.read = true;
        let mut steps = if moved {
            self.grid_reread()
        } else {
            Vec::new()
        };
        steps.extend(self.draw_calendar());
        steps.extend(self.trouble_told());
        if self.grids.calendars.settings_open {
            steps.push(Step::Show(Intent::CalendarsSettings(Box::new(
                self.calendars_settings_view(),
            ))));
        }
        steps
    }

    pub fn calendars_settings_view(&self) -> CalendarsSettings {
        let calendars = &self.grids.calendars;
        let mut view = settings(
            &calendars.list,
            &calendars.addresses,
            sync_rows(&calendars.sync, &calendars.addresses, &self.now()),
            off_rows(&calendars.offers),
            calendars.hours(),
        );
        if let Some((typed, why)) = &calendars.hours_unread {
            view.work_hours.text.clone_from(typed);
            view.work_hours.error = Some(why.clone());
        }
        view
    }

    fn choices(&self) -> Vec<Choice> {
        let calendars = &self.grids.calendars;
        calendars
            .list
            .iter()
            .filter(|calendar| calendar.writable && calendar.shown)
            .map(|calendar| Choice {
                id: calendar.id,
                name: calendar.name.clone(),
                address: calendar.account.and_then(|id| {
                    calendars
                        .addresses
                        .iter()
                        .find(|(account, _)| *account == id)
                        .map(|(_, address)| address.clone())
                }),
            })
            .collect()
    }

    pub(crate) fn quick_open(&mut self) -> Vec<Step> {
        let Some(calendar) = self.calendar.as_mut() else {
            return Vec::new();
        };
        calendar.quick = Some(Quick::default());
        let mut steps = self.read_calendars();
        steps.extend(self.draw_calendar());
        steps
    }

    /// The card opens with the slot written out, so it is read by the one parser and can be typed
    /// over.
    pub(crate) fn quick_open_at(&mut self, day: i32, minute: u16) -> Vec<Step> {
        if !self.grid_shown() {
            return Vec::new();
        }
        let steps = self.quick_open();
        let day = postio_ui::calendar::screen::from_day_number(day);
        let minute = minute.min(23 * 60 + 59);
        if let Some(quick) = self
            .calendar
            .as_mut()
            .and_then(|calendar| calendar.quick.as_mut())
        {
            let at = jiff::civil::time((minute / 60) as i8, (minute % 60) as i8, 0, 0);
            quick.text = format!(
                "{} {} ",
                day.strftime("%-d %b %Y"),
                postio_ui::times::time(at)
            );
        }
        steps
    }

    pub(crate) fn quick_typed(&mut self, text: String) -> Vec<Step> {
        let Some(quick) = self
            .calendar
            .as_mut()
            .and_then(|calendar| calendar.quick.as_mut())
        else {
            return Vec::new();
        };
        quick.text = text;
        let mut steps = self.invitees_asked();
        steps.extend(self.draw_calendar());
        steps
    }

    fn invitees_asked(&mut self) -> Vec<Step> {
        let now = self.now();
        let choices = self.choices();
        let Some(quick) = self
            .calendar
            .as_mut()
            .and_then(|calendar| calendar.quick.as_mut())
        else {
            return Vec::new();
        };
        let names: Vec<String> = words::names_to_find(&quick.text, &now, &choices)
            .into_iter()
            .filter(|name| !quick.asked.contains(name))
            .collect();
        if names.is_empty() {
            return Vec::new();
        }
        quick.asked.extend(names.iter().cloned());
        self.grids.calendars.stamp += 1;
        vec![Step::Ask(Request::Invitees {
            names,
            stamp: self.grids.calendars.stamp,
        })]
    }

    pub(crate) fn invitees_read(
        &mut self,
        _stamp: u64,
        answer: Result<Vec<words::Invited>, String>,
    ) -> Vec<Step> {
        let Some(quick) = self
            .calendar
            .as_mut()
            .and_then(|calendar| calendar.quick.as_mut())
        else {
            return Vec::new();
        };
        match answer {
            Ok(found) => {
                for who in found {
                    if quick.asked.contains(&who.typed)
                        && !quick.people.iter().any(|known| known.typed == who.typed)
                    {
                        quick.people.push(who);
                    }
                }
            }
            Err(error) => tracing::warn!(%error, "Contacts did not answer who is invited"),
        }
        self.draw_calendar()
    }

    pub(crate) fn quick_next_calendar(&mut self) -> Vec<Step> {
        let now = self.now();
        let Some((_, made)) = self.quick_words(&now) else {
            return Vec::new();
        };
        let choices = self.choices();
        let Some(quick) = self
            .calendar
            .as_mut()
            .and_then(|calendar| calendar.quick.as_mut())
        else {
            return Vec::new();
        };
        let current = made
            .map(|(_, calendar)| calendar)
            .or_else(|| choices.first().map(|choice| choice.id));
        let at = choices
            .iter()
            .position(|choice| Some(choice.id) == current)
            .map_or(0, |at| (at + 1) % choices.len().max(1));
        quick.chosen = choices.get(at).map(|choice| choice.id);
        self.draw_calendar()
    }

    pub(crate) fn quick_command(&mut self, id: CommandId) -> Option<Vec<Step>> {
        self.calendar.as_ref()?.quick.as_ref()?;
        Some(match id {
            CommandId::Back => {
                if let Some(calendar) = self.calendar.as_mut() {
                    calendar.quick = None;
                }
                self.draw_calendar()
            }
            CommandId::SaveEvent | CommandId::SaveAndSendEvent => {
                let now = self.now();
                let Some((_, Some((fields, calendar_id)))) = self.quick_words(&now) else {
                    return Some(self.draw_calendar());
                };
                let send = id == CommandId::SaveAndSendEvent;
                if send && fields.attendees.is_empty() {
                    return Some(self.draw_calendar());
                }
                if let Some(calendar) = self.calendar.as_mut() {
                    calendar.quick = None;
                    calendar.follow = Some(fields.start);
                }
                let (event, calendar, fields, scope) =
                    (None, Some(calendar_id), Some(fields), None);
                let mut steps = self.verbs.post(if send {
                    postio_core::Command::SaveAndSendEvent {
                        event,
                        calendar,
                        fields,
                        scope,
                    }
                } else {
                    postio_core::Command::SaveEvent {
                        event,
                        calendar,
                        fields,
                        scope,
                    }
                });
                steps.extend(self.draw_calendar());
                steps
            }
            CommandId::CheatSheet => return None,
            _ => Vec::new(),
        })
    }

    fn quick_words(
        &self,
        now: &jiff::ZonedDateTime,
    ) -> Option<(
        QuickAddView,
        Option<(postio_model::calendar::EventFields, CalendarId)>,
    )> {
        let quick = self.calendar.as_ref()?.quick.as_ref()?;
        let (entries, loaded, viewing) = self.grid_nearby();
        Some(words::quick_add(
            &quick.text,
            now,
            Nearby {
                entries: &entries,
                loaded,
                viewing,
            },
            &self.choices(),
            &Marks::of(&self.grids.calendars.list, self.grids.calendars.hours()),
            quick.chosen,
            &quick.people,
            self.bar.keymap(),
        ))
    }

    pub(crate) fn quick_view(&self) -> Option<QuickAddView> {
        let now = self.now();
        self.quick_words(&now).map(|(view, _)| view)
    }
}
