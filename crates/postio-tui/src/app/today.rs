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
                follow_ups: Ok(Vec::new()),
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
                    biller: None,
                    amount: None,
                    sent_at: jiff::Timestamp::from_second(1_780_000_000).unwrap(),
                    due: jiff::civil::date(2099, 1, 5),
                }]),
                follow_ups: Ok(Vec::new()),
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
                    merchant: None,
                    number: Some("4821".to_owned()),
                    status: postio_model::OrderStatus::Shipped,
                    status_at: jiff::Timestamp::from_second(1_780_000_000).unwrap(),
                    latest: MessageId::new(55),
                    arrival: None,
                    dismissed_at: None,
                    subject: None,
                }]),
                bills: Ok(Vec::new()),
                follow_ups: Ok(Vec::new()),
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

    #[test]
    fn a_brief_for_someone_away_sits_at_the_top_with_its_heading_and_lines() {
        let mut app = app((100, 30));
        let config = postio_config::Config::from_toml_str(
            "[focus.model]\nendpoint = \"http://127.0.0.1:11434/v1\"\nmodel = \"a-small-model\"\n",
        )
        .expect("a config")
        .focus;
        let _ = app.tell(postio_focus::Input::Config(config));
        update(&mut app, press('g'));
        let effects = update(&mut app, press('y'));
        serve_focus(&mut app, effects, |request| match request {
            Request::Today { stamp, .. } => Some(Reply::Today {
                stamp: *stamp,
                needs: Ok(vec![waiting()]),
                events: Ok(Vec::new()),
                orders: Ok(Vec::new()),
                bills: Ok(Vec::new()),
                follow_ups: Ok(Vec::new()),
            }),
            Request::CatchUp { stamp, away } => {
                assert!(*away, "Today only asks when the person was away");
                Some(Reply::CaughtUp {
                    stamp: *stamp,
                    answer: Ok(postio_client::protocol::CatchUpReply::Written {
                        synopsis: postio_model::summary::ThreadSynopsis {
                            statements: vec![postio_model::summary::ThreadStatement {
                                kind: postio_model::summary::ThreadKind::Decided,
                                text: "Launch \u{b7} Grace: It moves to May.".to_owned(),
                                reference: postio_model::summary::SummaryReference {
                                    number: 1,
                                    message: MessageId::new(9),
                                    excerpt: "May works".to_owned(),
                                },
                            }],
                            newest: MessageId::new(9),
                            used: 1,
                            messages: 1,
                        },
                        model: "a-small-model".to_owned(),
                        sources: Vec::new(),
                        threads: Vec::new(),
                        since: jiff::Timestamp::from_second(1_780_000_000).unwrap(),
                        covered: 1,
                        total: 1,
                    }),
                })
            }
            _ => None,
        });
        let shown = screen(120, 30, &app);
        let lines: Vec<&str> = shown.lines().collect();
        let at = |needle: &str| lines.iter().position(|line| line.contains(needle));
        assert!(at("Catch me up") < at("Needs you"), "{shown}");
        assert!(shown.contains("1 decided"), "{shown}");
        assert!(
            shown.contains("Launch \u{b7} Grace: It moves to May."),
            "{shown}"
        );
    }

    #[test]
    fn a_reply_still_awaited_is_listed_under_follow_ups() {
        let mut app = app((100, 30));
        update(&mut app, press('g'));
        let effects = update(&mut app, press('y'));
        serve_focus(&mut app, effects, |request| match request {
            Request::Today { stamp, .. } => Some(Reply::Today {
                stamp: *stamp,
                needs: Ok(Vec::new()),
                events: Ok(Vec::new()),
                orders: Ok(Vec::new()),
                bills: Ok(Vec::new()),
                follow_ups: Ok(vec![postio_model::today::FollowUp {
                    message: MessageId::new(7),
                    thread: postio_model::ids::ThreadId::new(7),
                    subject: Some("Venue for the launch".to_owned()),
                    to: "Grace".to_owned(),
                    sent_at: jiff::Timestamp::from_second(1_780_000_000).unwrap(),
                }]),
            }),
            _ => None,
        });
        let shown = screen(100, 30, &app);
        assert!(shown.contains("Follow-ups"), "{shown}");
        assert!(shown.contains("Venue for the launch"), "{shown}");
    }

    #[test]
    fn needs_you_and_coming_up_rows_show_their_marks_in_detail() {
        let mut app = app((120, 30));
        update(&mut app, press('g'));
        let effects = update(&mut app, press('y'));
        serve_focus(&mut app, effects, |request| match request {
            Request::Today { stamp, .. } => Some(Reply::Today {
                stamp: *stamp,
                needs: Ok(vec![waiting()]),
                events: Ok(Vec::new()),
                orders: Ok(Vec::new()),
                bills: Ok(Vec::new()),
                follow_ups: Ok(Vec::new()),
            }),
            Request::ComingUp { stamp, now } => Some(Reply::Coming {
                stamp: *stamp,
                answer: Ok(vec![postio_model::today::ComingUp {
                    message: MessageId::new(9),
                    kind: postio_model::today::ComingKind::Flight,
                    title: "Flight to Lisbon".to_owned(),
                    start: *now + jiff::SignedDuration::from_hours(48),
                    place: "Gate 4".to_owned(),
                    detail: String::new(),
                }]),
            }),
            _ => None,
        });
        let shown = screen(120, 30, &app);
        assert!(shown.contains("Question \u{b7} Quinn"), "{shown}");
        assert!(shown.contains("Add to calendar \u{b7}"), "{shown}");
    }
}
