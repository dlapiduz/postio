use postio_core::CommandId;
use postio_model::ids::CalendarId;
use postio_ui::calendar::quick_add::{self as words, Choice, Marks, Nearby, QuickAddView};

use crate::feed::Step;
use crate::{FocusController, Reply, Request};

#[derive(Debug, Default)]
pub(crate) struct Quick {
    text: String,
    chosen: Option<CalendarId>,
    choices: Vec<Choice>,
    stamp: u64,
}

impl FocusController {
    pub(crate) fn quick_open(&mut self) -> Vec<Step> {
        let Some(calendar) = self.calendar.as_mut() else {
            return Vec::new();
        };
        let stamp = calendar.quick.as_ref().map_or(0, |quick| quick.stamp) + 1;
        calendar.quick = Some(Quick {
            stamp,
            ..Quick::default()
        });
        let mut steps = vec![Step::Ask(Request::Calendars { stamp })];
        steps.extend(self.draw_calendar());
        steps
    }

    pub(crate) fn quick_calendars(&mut self, reply: Reply) -> Vec<Step> {
        let Reply::Calendars { stamp, answer } = reply else {
            return Vec::new();
        };
        let Some(quick) = self
            .calendar
            .as_mut()
            .and_then(|calendar| calendar.quick.as_mut())
            .filter(|quick| quick.stamp == stamp)
        else {
            return Vec::new();
        };
        match answer {
            Ok((calendars, accounts)) => {
                quick.choices = calendars
                    .into_iter()
                    .filter(|calendar| calendar.writable && calendar.shown)
                    .map(|calendar| Choice {
                        id: calendar.id,
                        address: calendar.account.and_then(|id| {
                            accounts
                                .iter()
                                .find(|account| account.id == id)
                                .map(|account| account.address.to_string())
                        }),
                        name: calendar.name,
                    })
                    .collect();
            }
            Err(error) => tracing::warn!(%error, "the calendars were not read for quick add"),
        }
        self.draw_calendar()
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
        self.draw_calendar()
    }

    pub(crate) fn quick_next_calendar(&mut self) -> Vec<Step> {
        let now = self.now();
        let Some((_, made)) = self.quick_words(&now) else {
            return Vec::new();
        };
        let Some(quick) = self
            .calendar
            .as_mut()
            .and_then(|calendar| calendar.quick.as_mut())
        else {
            return Vec::new();
        };
        let current = made
            .map(|(_, calendar)| calendar)
            .or_else(|| quick.choices.first().map(|choice| choice.id));
        let at = quick
            .choices
            .iter()
            .position(|choice| Some(choice.id) == current)
            .map_or(0, |at| (at + 1) % quick.choices.len().max(1));
        quick.chosen = quick.choices.get(at).map(|choice| choice.id);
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
            CommandId::SaveEvent => {
                let now = self.now();
                let Some((_, Some((fields, calendar_id)))) = self.quick_words(&now) else {
                    return Some(self.draw_calendar());
                };
                if let Some(calendar) = self.calendar.as_mut() {
                    calendar.quick = None;
                    calendar.follow = Some(fields.start);
                }
                let mut steps = self.verbs.post(postio_core::Command::SaveEvent {
                    event: None,
                    calendar: Some(calendar_id),
                    fields: Some(fields),
                    scope: None,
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
            &quick.choices,
            &Marks::default(),
            quick.chosen,
            self.bar.keymap(),
        ))
    }

    pub(crate) fn quick_view(&self) -> Option<QuickAddView> {
        let now = self.now();
        self.quick_words(&now).map(|(view, _)| view)
    }
}
