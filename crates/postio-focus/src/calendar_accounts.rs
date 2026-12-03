use postio_model::calendar::{CalendarOffer, TurnOn, TurnOnRefusal};
use postio_model::ids::AccountId;
use postio_ui::calendar::accounts::{AddAccountView, OfferField, RowAction, Typed, add_account};

use crate::feed::Step;
use crate::{FocusController, Intent, Request};

#[derive(Debug, Default)]
pub(crate) struct Adding {
    wanted: Option<AccountId>,
    selected: usize,
    typed: Typed,
    error: Option<String>,
    busy: bool,
}

impl FocusController {
    pub(crate) fn calendar_accounts_opened(&mut self, wanted: Option<AccountId>) -> Vec<Step> {
        let calendars = &mut self.grids.calendars;
        calendars.adding = Some(Adding {
            wanted,
            ..Adding::default()
        });
        if let Some(at) = wanted.and_then(|wanted| offer_at(&calendars.offers, wanted))
            && let Some(adding) = calendars.adding.as_mut()
        {
            adding.selected = at;
        }
        let mut steps = vec![Step::Ask(Request::CalendarOffers)];
        steps.extend(self.draw_adding());
        steps
    }

    pub(crate) fn calendar_offers_read(
        &mut self,
        answer: Result<Vec<CalendarOffer>, String>,
    ) -> Vec<Step> {
        let offers = match answer {
            Ok(offers) => offers,
            Err(error) => {
                tracing::warn!(%error, "the accounts' calendars were not read");
                return Vec::new();
            }
        };
        let calendars = &mut self.grids.calendars;
        calendars.offers = offers;
        if let Some(adding) = calendars.adding.as_mut()
            && let Some(at) = adding
                .wanted
                .take()
                .and_then(|wanted| offer_at(&calendars.offers, wanted))
        {
            adding.selected = at;
        }
        let mut steps = self.draw_adding();
        if self.grids.calendars.settings_open {
            steps.push(Step::Show(Intent::CalendarsSettings(Box::new(
                self.calendars_settings_view(),
            ))));
        }
        steps
    }

    pub(crate) fn calendar_account_picked(&mut self, at: usize) -> Vec<Step> {
        let Some(adding) = self.grids.calendars.adding.as_mut() else {
            return Vec::new();
        };
        if adding.busy || adding.selected == at {
            return Vec::new();
        }
        *adding = Adding {
            selected: at,
            ..Adding::default()
        };
        self.draw_adding()
    }

    pub(crate) fn calendar_account_typed(&mut self, field: OfferField, text: String) -> Vec<Step> {
        if let Some(adding) = self.grids.calendars.adding.as_mut() {
            adding.typed.set(field, text);
        }
        Vec::new()
    }

    pub(crate) fn calendar_account_connect(&mut self) -> Vec<Step> {
        let view = self.adding_view();
        let calendars = &mut self.grids.calendars;
        let (Some(adding), Some(view)) = (calendars.adding.as_mut(), view) else {
            return Vec::new();
        };
        if adding.busy || view.connect.is_none() {
            return Vec::new();
        }
        let Some(offer) = calendars.offers.get(adding.selected) else {
            return self.calendar_account_action(RowAction::AddMailAccount);
        };
        let typed = |text: &str| Some(text.to_owned()).filter(|text| !text.trim().is_empty());
        let asked = TurnOn {
            account: offer.account,
            address: typed(&adding.typed.address),
            username: adding.typed.username.as_deref().and_then(typed),
            password: typed(&adding.typed.password),
        };
        adding.busy = true;
        adding.error = None;
        let mut steps = vec![Step::Ask(Request::TurnOnCalendars(asked))];
        steps.extend(self.draw_adding());
        steps
    }

    pub(crate) fn calendar_account_action(&mut self, action: RowAction) -> Vec<Step> {
        self.grids.calendars.adding = None;
        vec![
            Step::Show(Intent::CalendarAccounts(None)),
            Step::Show(match action {
                RowAction::Manage => Intent::OpenSettings(postio_ui::settings::Section::Calendars),
                RowAction::AddMailAccount => Intent::AddMailAccount,
            }),
        ]
    }

    pub(crate) fn adding_command(&mut self, id: postio_core::CommandId) -> Option<Vec<Step>> {
        use postio_core::CommandId as C;
        let adding = self.grids.calendars.adding.as_ref()?;
        let rows = self.grids.calendars.offers.len() + 1;
        let selected = adding.selected;
        Some(match id {
            C::Back => {
                self.grids.calendars.adding = None;
                vec![Step::Show(Intent::CalendarAccounts(None))]
            }
            C::OpenMessage | C::SaveEvent => self.calendar_account_connect(),
            C::NextMessage => self.calendar_account_picked((selected + 1).min(rows - 1)),
            C::PrevMessage => self.calendar_account_picked(selected.saturating_sub(1)),
            C::CheatSheet => return None,
            _ => Vec::new(),
        })
    }

    pub(crate) fn calendars_turned_off(&mut self, answer: Result<(), String>) -> Vec<Step> {
        if let Err(error) = answer {
            return vec![Step::Show(Intent::Toast {
                text: format!("The calendars stayed on: {error}"),
                kind: crate::ToastKind::Notice,
            })];
        }
        let mut steps = vec![Step::Ask(Request::CalendarOffers)];
        steps.extend(self.read_calendars());
        steps
    }

    pub(crate) fn calendar_accounts_closed(&mut self) -> Vec<Step> {
        self.grids.calendars.adding = None;
        Vec::new()
    }

    pub(crate) fn calendars_turned_on(
        &mut self,
        answer: Result<Result<usize, TurnOnRefusal>, String>,
    ) -> Vec<Step> {
        let calendars = &mut self.grids.calendars;
        let Some(adding) = calendars.adding.as_mut() else {
            return Vec::new();
        };
        adding.busy = false;
        let address = calendars
            .offers
            .get(adding.selected)
            .map(|offer| offer.address.clone())
            .unwrap_or_default();
        match answer {
            Ok(Ok(found)) => {
                tracing::info!(found, "an account's calendars are on");
                calendars.adding = None;
                let mut steps = vec![
                    Step::Show(Intent::CalendarAccounts(None)),
                    Step::Ask(Request::CalendarOffers),
                ];
                steps.extend(self.read_calendars());
                steps
            }
            Ok(Err(refused)) => {
                adding.error = Some(postio_ui::calendar::accounts::refusal(&refused, &address));
                self.draw_adding()
            }
            Err(error) => {
                adding.error = Some(error);
                self.draw_adding()
            }
        }
    }

    fn adding_view(&self) -> Option<AddAccountView> {
        let calendars = &self.grids.calendars;
        let adding = calendars.adding.as_ref()?;
        Some(add_account(
            &calendars.offers,
            adding.selected,
            &adding.typed,
            adding.error.clone(),
            adding.busy,
            self.keymap(),
        ))
    }

    fn draw_adding(&self) -> Vec<Step> {
        self.adding_view()
            .map(|view| Step::Show(Intent::CalendarAccounts(Some(Box::new(view)))))
            .into_iter()
            .collect()
    }
}

fn offer_at(offers: &[CalendarOffer], wanted: AccountId) -> Option<usize> {
    offers.iter().position(|offer| offer.account == wanted)
}
