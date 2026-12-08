use postio_core::CommandId;
use postio_focus::{Input as Told, Intent, SurfaceKind};
use postio_ui::keymap::{KeyContext, Outcome};
use postio_ui::today::TodayScreen;

use super::{App, Effect, Focus};

impl App {
    pub fn today(&self) -> Option<&TodayScreen> {
        self.surfaces.today.as_deref()
    }

    pub(super) fn show_today_intent(&mut self, intent: Intent) -> Result<Vec<Effect>, Box<Intent>> {
        match intent {
            Intent::Today(screen) => {
                self.surfaces.today = Some(screen);
                self.focus = Focus::Today;
            }
            Intent::CloseSurface(SurfaceKind::Today) => {
                self.surfaces.today = None;
                if self.focus == Focus::Today {
                    self.focus = Focus::List;
                }
            }
            other => return Err(Box::new(other)),
        }
        Ok(vec![Effect::Redraw])
    }

    pub(super) fn today_key(&mut self, key: &crossterm::event::KeyEvent) -> Vec<Effect> {
        match self.keys.press(key, KeyContext::List, false) {
            Outcome::Command(id) => match id.parse::<CommandId>() {
                Ok(command) => self.tell(Told::Command(command)),
                Err(_) => Vec::new(),
            },
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use postio_focus::{Reply, Request};
    use postio_model::ids::{AccountId, MessageId};
    use postio_model::listing::MarkerKind;
    use postio_model::today::NeedsYou;

    use crate::app::{Focus, update};
    use crate::test_support::{app, press, screen, serve_focus};

    fn waiting() -> NeedsYou {
        NeedsYou {
            message: MessageId::new(1),
            thread: None,
            account: AccountId::new(1),
            kind: MarkerKind::Question,
            due_at: None,
            excerpt: None,
            subject: Some("Slides for Thursday".to_owned()),
            received_at: jiff::Timestamp::from_second(1_780_000_000).unwrap(),
            sender: Some("Quinn".to_owned()),
            sender_address: Some("quinn@example.com".to_owned()),
            sender_sent_count: 0,
        }
    }

    #[test]
    fn g_y_shows_what_needs_the_person_and_escape_goes_back_to_the_list() {
        let mut app = app((100, 30));
        update(&mut app, press('g'));
        let effects = update(&mut app, press('y'));
        serve_focus(&mut app, effects, |request| match request {
            Request::Today { stamp, .. } => Some(Reply::Today {
                stamp: *stamp,
                needs: Ok(vec![waiting()]),
                events: Ok(Vec::new()),
                orders: Ok(Vec::new()),
                bills: Ok(Vec::new()),
            }),
            Request::TodayWhy { stamp, messages } => Some(Reply::TodayWhy {
                stamp: *stamp,
                lines: Ok(vec![(
                    messages[0],
                    postio_model::today::WhyLine {
                        why: "Asks for the slides".to_owned(),
                        quote: "Send the slides.".to_owned(),
                    },
                )]),
            }),
            _ => None,
        });
        assert_eq!(app.focus(), Focus::Today);
        let shown = screen(100, 30, &app);
        assert!(shown.contains("Needs you"), "{shown}");
        assert!(shown.contains("Slides for Thursday"), "{shown}");
        assert!(shown.contains("Nothing else today."), "{shown}");
        assert!(shown.contains("Asks for the slides"), "{shown}");

        update(
            &mut app,
            crate::test_support::key(
                crossterm::event::KeyCode::Esc,
                crossterm::event::KeyModifiers::NONE,
            ),
        );
        assert_ne!(app.focus(), Focus::Today);
        assert!(app.today().is_none());
    }

    #[test]
    fn an_unpaid_bill_is_drawn_in_its_own_part_with_when_it_is_due() {
        let mut app = app((100, 30));
        update(&mut app, press('g'));
        let effects = update(&mut app, press('y'));
        serve_focus(&mut app, effects, |request| match request {
            Request::Today { stamp, .. } => Some(Reply::Today {
                stamp: *stamp,
                needs: Ok(Vec::new()),
                events: Ok(Vec::new()),
                orders: Ok(Vec::new()),
                bills: Ok(vec![postio_model::Bill {
                    account: AccountId::new(1),
                    message: MessageId::new(77),
                    domain: "power.example.test".to_owned(),
                    sent_at: jiff::Timestamp::from_second(1_780_000_000).unwrap(),
                    due: jiff::civil::date(2099, 1, 5),
                }]),
            }),
            _ => None,
        });
        let shown = screen(100, 30, &app);
        assert!(shown.contains("Bills due"), "{shown}");
        assert!(shown.contains("power.example.test"), "{shown}");
        assert!(shown.contains("Due "), "{shown}");
    }

    #[test]
    fn an_order_shows_its_status_arrival_and_items_once_the_model_has_read_the_mail() {
        let mut app = app((100, 30));
        update(&mut app, press('g'));
        let effects = update(&mut app, press('y'));
        serve_focus(&mut app, effects, |request| match request {
            Request::Today { stamp, .. } => Some(Reply::Today {
                stamp: *stamp,
                needs: Ok(Vec::new()),
                events: Ok(Vec::new()),
                orders: Ok(vec![postio_model::Order {
                    id: postio_model::OrderId::new(1),
                    account: AccountId::new(1),
                    domain: "lamp-shop.example.test".to_owned(),
                    number: Some("4821".to_owned()),
                    status: postio_model::OrderStatus::Shipped,
                    status_at: jiff::Timestamp::from_second(1_780_000_000).unwrap(),
                    latest: MessageId::new(55),
                    dismissed_at: None,
                }]),
                bills: Ok(Vec::new()),
            }),
            Request::OrderReading { stamp, .. } => Some(Reply::OrderReading {
                stamp: *stamp,
                lines: Ok(vec![(
                    postio_model::OrderId::new(1),
                    postio_model::OrderWords {
                        arrival: "arrive on Friday 12 June".to_owned(),
                        items: "a desk lamp".to_owned(),
                    },
                )]),
            }),
            _ => None,
        });
        let shown = screen(120, 30, &app);
        assert!(shown.contains("lamp-shop.example.test"), "{shown}");
        assert!(
            shown.contains("Shipped \u{b7} arrive on Friday 12 June \u{b7} a desk lamp"),
            "{shown}"
        );
    }
}
