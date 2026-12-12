use adw::prelude::*;
use postio_storage::repository::{CalendarRepository, StoredEvent, StoredOccurrence};

use crate::support::{self, Fixture};

pub async fn with_events(fixture: &Fixture) {
    with_events_where(fixture, "").await;
}

async fn with_events_where(fixture: &Fixture, next_up_people: &str) {
    let connection = fixture.database.connect().await.expect("a connection");
    let calendars = CalendarRepository::new(&connection);
    let local = calendars.local().await.expect("local").id;
    postio_model::clock::freeze(
        jiff::civil::datetime(2026, 6, 2, 12, 0, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .expect("noon"),
    );
    let now: jiff::Timestamp = (postio_model::clock::now()).clone().timestamp();
    for (n, (title, from_now)) in [
        ("Earlier", -120),
        ("Next up", 60),
        ("After that", 180),
        ("Tomorrow's", 26 * 60),
    ]
    .into_iter()
    .enumerate()
    {
        let start = now + jiff::SignedDuration::from_mins(from_now);
        let people = if title == "Next up" {
            next_up_people
        } else {
            ""
        };
        let event = calendars
            .put_event(&StoredEvent {
                calendar: local,
                uid: format!("case-{n}@example.test"),
                href: None,
                etag: None,
                object: format!(
                    "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//t//EN\r\nBEGIN:VEVENT\r\nUID:case-{n}@example.test\r\n\
                     DTSTAMP:20260101T000000Z\r\nDTSTART:{}\r\nDURATION:PT30M\r\nSUMMARY:{title}\r\n\
                     DESCRIPTION:Notes for {title}\r\n{people}END:VEVENT\r\nEND:VCALENDAR\r\n",
                    start.strftime("%Y%m%dT%H%M%SZ")
                )
                .into_bytes(),
                title: title.to_owned(),
                location: String::new(),
                starts_at: start,
                recurs: false,
                status: postio_model::calendar::EventStatus::Confirmed,
                my_partstat: None,
                source_message: None,
            })
            .await
            .expect("an event");
        calendars
            .set_occurrences(
                event,
                &[StoredOccurrence {
                    start,
                    end: start + jiff::SignedDuration::from_mins(30),
                    all_day: false,
                    floating: false,
                    recurrence_id: None,
                }],
            )
            .await
            .expect("its occurrence");
    }
}

fn ringed(window: &postio_gtk::window::FocusWindow) -> Option<String> {
    window.calendar()?.grid().ringed_said()
}

fn rings(window: &postio_gtk::window::FocusWindow, title: &str) -> bool {
    ringed(window).is_some_and(|said| said.ends_with(title))
}

async fn plan_on(
    window: &postio_gtk::window::FocusWindow,
) -> std::rc::Rc<postio_gtk::calendar::AgendaView> {
    support::keys(window, &["g", "e"]);
    assert!(
        crate::settle_until(async || rings(window, "Next up")).await,
        "Calendar opens on Plan with the ring on the next event that has not ended: {:?}",
        ringed(window)
    );
    window.calendar().expect("Calendar")
}

pub fn g_e_opens_plan_on_the_next_event_and_return_and_escape_walk_back_home() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events(&fixture).await;
        let (window, _client) = fixture.open().await;
        let view = plan_on(&window).await;
        assert_eq!(
            view.grid().view_said(),
            Some(postio_ui::calendar::screen::GridView::Plan)
        );
        assert!(
            crate::settle_until(async || window.chrome_section() == "Calendar").await,
            "the top bar's switcher says Calendar"
        );

        support::keys(&window, &["j"]);
        assert!(
            crate::settle_until(async || rings(&window, "After that")).await,
            "j moves the ring to the next event: {:?}",
            ringed(&window)
        );

        support::keys(&window, &["Return"]);
        assert!(
            crate::settle_until(async || view.grid().view_said()
                == Some(postio_ui::calendar::screen::GridView::Day)
                && rings(&window, "After that"))
            .await,
            "Return opens the ringed event's day"
        );

        support::keys(&window, &["Escape"]);
        assert!(
            crate::settle_until(async || view.grid().view_said()
                == Some(postio_ui::calendar::screen::GridView::Plan))
            .await,
            "Escape climbs back to Plan"
        );
        assert!(rings(&window, "After that"), "{:?}", ringed(&window));

        support::keys(&window, &["Escape"]);
        assert!(
            crate::settle_until(async || window.calendar().is_none()).await,
            "a second Escape leaves Calendar"
        );
        assert!(
            !support::subjects(&window).is_empty(),
            "the inbox is back with its rows"
        );
        assert_eq!(window.chrome_section(), "Mail");
    });
}

pub fn the_view_keys_draw_day_week_and_month_and_the_month_s_day_opens_its_popover() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events(&fixture).await;
        let (window, _client) = fixture.open().await;
        let view = plan_on(&window).await;
        use postio_ui::calendar::screen::GridView;
        for (key, drawn) in [
            ("1", GridView::Day),
            ("3", GridView::Week),
            ("4", GridView::Month),
            ("2", GridView::Plan),
        ] {
            support::keys(&window, &[key]);
            assert!(
                crate::settle_until(async || view.grid().view_said() == Some(drawn)).await,
                "{key} draws {drawn:?}"
            );
        }
        support::keys(&window, &["4"]);
        assert!(
            crate::settle_until(async || view.grid().view_said() == Some(GridView::Month)).await
        );
        support::keys(&window, &["Return"]);
        assert!(
            crate::settle_until(async || view.grid().popover_said().is_some()).await,
            "Return on a month's day opens its popover"
        );
        support::keys(&window, &["Escape"]);
        assert!(crate::settle_until(async || view.grid().popover_said().is_none()).await);
    });
}

pub fn slash_in_calendar_finds_an_event_and_return_opens_its_day() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events(&fixture).await;
        {
            let connection = fixture.database.connect().await.expect("a connection");
            postio_index::events::ensure(&connection)
                .await
                .expect("index");
            let calendars = CalendarRepository::new(&connection);
            for (n, title, location) in [
                (0, "Earlier", ""),
                (1, "Next up", ""),
                (2, "After that", "Harbour room"),
                (3, "Tomorrow's", ""),
            ] {
                let found = calendars
                    .agenda(
                        postio_model::calendar::AgendaAnchor::From(jiff::Timestamp::UNIX_EPOCH),
                        10,
                    )
                    .await
                    .expect("rows");
                let event = found[n].event;
                postio_index::events::index_event(
                    &connection,
                    event,
                    &postio_index::events::EventDocument {
                        title: title.to_owned(),
                        location: location.to_owned(),
                        ..Default::default()
                    },
                )
                .await
                .expect("indexed");
            }
        }
        let (window, _client) = fixture.open().await;
        let _ = plan_on(&window).await;

        support::press(&window, "slash", gtk::gdk::ModifierType::empty());
        let bar = window.bar().expect("/ opens the command bar over Calendar");
        assert!(bar.is_open());
        for typed in ["h", "ha", "har", "harb", "harbour"] {
            bar.set_text(typed);
            crate::settle();
        }
        support::press(&window, "Return", gtk::gdk::ModifierType::CONTROL_MASK);
        assert!(
            crate::settle_until(async || window.results().is_some_and(|results| {
                results.showing_events() && results.events().titles() == ["After that"]
            }))
            .await,
            "the results show the matching event: {:?}",
            window
                .results()
                .map(|results| (results.showing_events(), results.events().titles()))
        );

        support::keys(&window, &["Return"]);
        assert!(
            crate::settle_until(async || window
                .calendar()
                .is_some_and(|view| view.grid().view_said()
                    == Some(postio_ui::calendar::screen::GridView::Day))
                && rings(&window, "After that"))
            .await,
            "Return opens the event's day in Calendar, ringed: {:?}",
            ringed(&window)
        );

        support::keys(&window, &["Escape"]);
        assert!(
            crate::settle_until(async || window.results().is_some()).await,
            "Escape climbs back to the results it was found in"
        );
    });
}

pub fn c_types_a_line_into_quick_add_and_return_puts_it_on_the_grid() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events(&fixture).await;
        let (window, _client) = fixture.open().await;
        let view = plan_on(&window).await;

        support::keys(&window, &["c"]);
        let entry = view.quick().entry().clone();
        assert!(
            crate::settle_until(async || view.quick().is_open()
                && (entry.has_focus() || entry.focus_child().is_some()))
            .await,
            "c opens quick add with the keyboard in its line"
        );
        entry.set_text("Dentist tomorrow 3pm");
        assert!(
            crate::settle_until(async || view
                .quick()
                .rows_said()
                .contains(&("What".to_owned(), "Dentist".to_owned())))
            .await,
            "the card reads the line as it is typed: {:?}",
            view.quick().rows_said()
        );
        entry.emit_activate();
        assert!(
            crate::settle_until(async || !view.quick().is_open() && rings(&window, "Dentist"))
                .await,
            "Return creates it, closes the card and rings it: {:?}",
            ringed(&window)
        );
        assert!(crate::settle_until(async || view.grid().has_keyboard()).await);
    });
}

pub fn mod_return_in_quick_add_creates_the_event_and_invites_who_contacts_found() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events(&fixture).await;
        let (window, _client) = fixture.open().await;
        let view = plan_on(&window).await;

        support::keys(&window, &["c"]);
        assert!(crate::settle_until(async || view.quick().is_open()).await);
        view.quick()
            .entry()
            .set_text("Review with Ada tomorrow 3pm");
        let invited = || {
            view.quick()
                .rows_said()
                .into_iter()
                .find(|(label, _)| label == "Invite")
                .map(|(_, value)| value)
        };
        assert!(
            crate::settle_until(
                async || invited().is_some_and(|who| who.contains("ada@example.test"))
            )
            .await,
            "Contacts says who Ada is: {:?}",
            invited()
        );

        support::press(&window, "Return", gtk::gdk::ModifierType::CONTROL_MASK);
        assert!(
            crate::settle_until(async || !view.quick().is_open()).await,
            "mod+Return creates it and closes the card"
        );
        assert!(
            crate::settle_until(async || window
                .toast_showing()
                .is_some_and(|said| said.contains("to send invitations from")))
            .await,
            "it is the sending verb: this store has no account to send from, and says so: {:?}",
            window.toast_showing()
        );
    });
}

pub fn tab_in_quick_add_changes_its_calendar() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events(&fixture).await;
        {
            let connection = fixture.database.connect().await.expect("a connection");
            CalendarRepository::new(&connection)
                .create(&postio_model::calendar::NewCalendar {
                    account: None,
                    href: None,
                    name: "Family".to_owned(),
                    colour: None,
                    writable: true,
                    schedules: false,
                })
                .await
                .expect("a second calendar");
        }
        let (window, _client) = fixture.open().await;
        let view = plan_on(&window).await;
        support::keys(&window, &["c"]);
        assert!(crate::settle_until(async || view.quick().is_open()).await);
        let calendar = || {
            view.quick()
                .rows_said()
                .into_iter()
                .find(|(label, _)| label == "Calendar")
                .map(|(_, value)| value)
        };
        assert!(
            crate::settle_until(async || calendar().is_some()).await,
            "the card always shows its calendar"
        );
        let before = calendar();
        support::keys(&window, &["Tab"]);
        assert!(
            crate::settle_until(async || calendar().is_some() && calendar() != before).await,
            "Tab moves to another calendar: {:?}",
            calendar()
        );
        assert!(view.quick().is_open(), "Tab stays in the card");
    });
}

pub fn escape_leaves_quick_add_without_saving() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events(&fixture).await;
        let (window, _client) = fixture.open().await;
        let view = plan_on(&window).await;
        support::keys(&window, &["c"]);
        assert!(crate::settle_until(async || view.quick().is_open()).await);
        view.quick().entry().set_text("Not kept");

        support::keys(&window, &["Escape"]);
        assert!(
            crate::settle_until(async || !view.quick().is_open()
                && rings(&window, "Next up")
                && view.grid().has_keyboard())
            .await,
            "Escape closes the card and gives the keyboard back to the grid's ring"
        );
        assert!(!view.grid().titles_said().contains(&"Not kept".to_owned()));
    });
}

pub fn mod_e_opens_the_editor_on_the_ringed_event() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events(&fixture).await;
        let (window, _client) = fixture.open().await;
        let view = plan_on(&window).await;
        support::deliver_with(&window, "e", gtk::gdk::ModifierType::CONTROL_MASK);
        assert!(
            crate::settle_until(async || view.editor().is_open()).await,
            "mod+e edits the ringed event in the editor"
        );
        assert_eq!(
            view.editor()
                .entry(postio_ui::calendar::editor::EditorField::Title)
                .map(|entry| entry.text().to_string())
                .as_deref(),
            Some("Next up")
        );
    });
}

pub fn v_moves_the_ringed_event_to_next_week_and_the_grid_follows_it() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events(&fixture).await;
        let (window, _client) = fixture.open().await;
        let view = plan_on(&window).await;
        let before = ringed(&window).expect("ringed");

        support::keys(&window, &["v"]);
        let starts = view
            .editor()
            .entry(postio_ui::calendar::editor::EditorField::Starts)
            .expect("the time field")
            .clone();
        assert!(
            crate::settle_until(async || starts.has_focus() || starts.focus_child().is_some())
                .await,
            "v asks where to, with the keyboard in the one field"
        );
        let title_before = view.grid().title_said();
        starts.set_text("next week");
        starts.emit_activate();

        assert!(
            crate::settle_until(async || !view.editor().is_open()
                && ringed(&window).as_deref() == Some(before.as_str())
                && view.grid().title_said() != title_before)
            .await,
            "Return moves it a week on at its own time, and the grid goes there: {:?} {}",
            ringed(&window),
            view.grid().title_said()
        );
    });
}

pub fn hash_deletes_the_ringed_event_and_undo_brings_it_back() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events(&fixture).await;
        let (window, _client) = fixture.open().await;
        let view = plan_on(&window).await;

        support::keys(&window, &["numbersign"]);
        assert!(
            crate::settle_until(async || !view
                .grid()
                .titles_said()
                .contains(&"Next up".to_owned()))
            .await,
            "# deletes it at once: {:?}",
            view.grid().titles_said()
        );

        support::keys(&window, &["z"]);
        assert!(
            crate::settle_until(async || view.grid().titles_said().contains(&"Next up".to_owned()))
                .await,
            "undo brings it back: {:?}",
            view.grid().titles_said()
        );
    });
}

pub fn a_due_reminder_becomes_a_notification_that_says_what_and_when() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        let (host, sink) = fixture.host_telling();
        let window = postio_gtk::window::FocusWindow::new(None);
        gtk::prelude::GtkWindowExt::present(&window);
        support::keep(postio_gtk::startup::adopt(
            &window,
            host,
            &postio_config::Config::default(),
        ));
        support::rows_shown(&window, 1).await;
        let told: std::rc::Rc<std::cell::RefCell<Vec<String>>> = std::rc::Rc::default();
        window.set_reminder_sink({
            let told = std::rc::Rc::clone(&told);
            move |notice| told.borrow_mut().push(notice.body.clone())
        });
        let starts =
            (postio_model::clock::now()).clone().timestamp() - jiff::SignedDuration::from_hours(2);

        assert!(sink.emit(postio_core::Event::ReminderDue {
            event: postio_model::ids::EventId::new(7),
            title: "Standup".to_owned(),
            starts,
            due: starts - jiff::SignedDuration::from_mins(10),
            missed: true,
        }));

        assert!(
            crate::settle_until(async || !told.borrow().is_empty()).await,
            "no notification for a due reminder"
        );
        assert!(
            told.borrow()[0].starts_with("While Postio was closed: Standup at "),
            "{:?}",
            told.borrow()
        );
    });
}

pub fn shift_c_opens_the_calendars_popover_and_a_digit_hides_that_calendar() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events(&fixture).await;
        {
            let connection = fixture.database.connect().await.expect("a connection");
            CalendarRepository::new(&connection)
                .create(&postio_model::calendar::NewCalendar {
                    account: None,
                    href: None,
                    name: "Family".to_owned(),
                    colour: None,
                    writable: true,
                    schedules: false,
                })
                .await
                .expect("a second calendar");
        }
        let (window, _client) = fixture.open().await;
        let view = plan_on(&window).await;
        assert!(
            crate::settle_until(
                async || view.grid().calendars_said().as_deref() == Some("Calendars 2 of 2")
            )
            .await,
            "the bar says how many calendars are shown: {:?}",
            view.grid().calendars_said()
        );
        assert!(
            crate::settle_until(async || view.grid().titles_said().contains(&"Next up".to_owned()))
                .await,
            "the grid has its events before a calendar is hidden: {:?}",
            view.grid().titles_said()
        );

        support::press(&window, "C", gtk::gdk::ModifierType::SHIFT_MASK);
        assert!(
            crate::settle_until(async || view.grid().calendars_popover_said().is_some()).await,
            "C opens the popover"
        );

        support::keys(&window, &["1"]);
        assert!(
            crate::settle_until(async || view.grid().calendars_said().as_deref()
                == Some("Calendars 1 of 2")
                && !view.grid().titles_said().contains(&"Next up".to_owned()))
            .await,
            "1 hides the first calendar and its events leave the grid: {:?} {:?}",
            view.grid().calendars_said(),
            view.grid().titles_said()
        );
        assert_eq!(
            view.grid().view_said(),
            Some(postio_ui::calendar::screen::GridView::Plan),
            "the digit went to the popover, not to the view keys"
        );

        support::keys(&window, &["Escape"]);
        assert!(crate::settle_until(async || view.grid().calendars_popover_said().is_none()).await);
        assert!(
            window.calendar().is_some(),
            "Escape closes only the popover"
        );

        assert_eq!(
            view.grid().calendars_key_said(),
            "C",
            "the button teaches its key"
        );
        view.grid().click_calendars();
        assert!(
            crate::settle_until(async || view.grid().calendars_popover_said().is_some()).await,
            "clicking the button opens the popover"
        );
    });
}

pub fn deleting_one_of_a_series_says_what_each_choice_does() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events(&fixture).await;
        {
            let connection = fixture.database.connect().await.expect("a connection");
            let calendars = CalendarRepository::new(&connection);
            let local = calendars.local().await.expect("local").id;
            let start = (postio_model::clock::now()).clone().timestamp()
                + jiff::SignedDuration::from_mins(120);
            let event = calendars
                .put_event(&StoredEvent {
                    calendar: local,
                    uid: "weekly@example.test".to_owned(),
                    href: None,
                    etag: None,
                    object: format!(
                        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//t//EN\r\nBEGIN:VEVENT\r\n\
                         UID:weekly@example.test\r\nDTSTAMP:20260101T000000Z\r\nDTSTART:{}\r\n\
                         DURATION:PT30M\r\nRRULE:FREQ=WEEKLY\r\nSUMMARY:Weekly sync\r\n\
                         END:VEVENT\r\nEND:VCALENDAR\r\n",
                        start.strftime("%Y%m%dT%H%M%SZ")
                    )
                    .into_bytes(),
                    title: "Weekly sync".to_owned(),
                    location: String::new(),
                    starts_at: start,
                    recurs: true,
                    status: postio_model::calendar::EventStatus::Confirmed,
                    my_partstat: None,
                    source_message: None,
                })
                .await
                .expect("a series");
            calendars
                .set_occurrences(
                    event,
                    &[StoredOccurrence {
                        start,
                        end: start + jiff::SignedDuration::from_mins(30),
                        all_day: false,
                        floating: false,
                        recurrence_id: Some(start.strftime("%Y%m%dT%H%M%SZ").to_string()),
                    }],
                )
                .await
                .expect("its occurrence");
        }
        let (window, _client) = fixture.open().await;
        let view = plan_on(&window).await;
        support::keys(&window, &["j"]);
        assert!(crate::settle_until(async || rings(&window, "Weekly sync")).await);

        support::keys(&window, &["numbersign"]);
        assert!(
            crate::settle_until(async || view
                .editor()
                .scope_said()
                .is_some_and(|said| said.starts_with("Only ")
                    && said.ends_with(" is deleted. The others stay.")))
            .await,
            "the picker says what This event does: {:?}",
            view.editor().scope_said()
        );
    });
}

pub fn capital_e_writes_to_the_ringed_event_s_people() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events(&fixture).await;
        let (window, _client) = fixture.open().await;
        let _ = plan_on(&window).await;
        support::press(&window, "E", gtk::gdk::ModifierType::SHIFT_MASK);
        assert!(
            crate::settle_until(async || window.compose_dialog().is_some()).await,
            "E opens a message to the event's people"
        );
        let dialog = window.compose_dialog().expect("the compose dialog");
        assert!(
            crate::settle_until(
                async || crate::compose::field(&dialog, "Subject").as_deref() == Some("Next up")
            )
            .await,
            "its subject is the event's title: {:?}",
            crate::compose::field(&dialog, "Subject")
        );
    });
}

pub fn settings_calendars_marks_the_calendar_new_events_go_to() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        let (window, _client) = fixture.open().await;
        support::deliver_with(&window, "comma", gtk::gdk::ModifierType::CONTROL_MASK);
        let settings = crate::settings::settings_shown(&window).await;
        assert!(settings.is_some(), "mod+, opens Settings");
        let panel = window.settings().expect("settings").panel().clone();
        panel.show_section(postio_ui::settings::Section::Calendars);
        assert!(
            crate::settle_until(async || panel.calendars_shown().is_some()).await,
            "the Calendars pane draws the calendars"
        );
        assert!(
            panel
                .calendars_texts()
                .contains(&"On this computer".to_owned()),
            "{:?}",
            panel.calendars_texts()
        );

        assert!(
            panel
                .calendars_texts()
                .contains(&postio_ui::calendar::settings::REMINDERS_NOTE.to_owned()),
            "the pane says reminders need Postio running: {:?}",
            panel.calendars_texts()
        );

        panel.test_choose_calendar(
            "default",
            "On this computer",
            "New events outside work hours",
        );
        assert!(
            crate::settle_until(async || panel
                .calendars_texts()
                .contains(&"New events outside work hours".to_owned()))
            .await,
            "the row says which default it is: {:?}",
            panel.calendars_texts()
        );
        panel.test_choose_calendar("reminder", "On this computer", "10 minutes before");
        let connection = fixture.database.connect().await.expect("a connection");
        assert!(
            crate::settle_until(async || CalendarRepository::new(&connection)
                .local()
                .await
                .is_ok_and(|local| local.default_for
                    == Some(postio_model::calendar::CalendarDefault::OutsideWorkHours)))
            .await,
            "the choice is kept in the store"
        );
        assert!(
            crate::settle_until(async || CalendarRepository::new(&connection)
                .local()
                .await
                .is_ok_and(|local| local.default_alarm_minutes == Some(10)))
            .await,
            "so is the default reminder"
        );
    });
}

async fn conflicted(fixture: &Fixture) {
    let connection = fixture.database.connect().await.expect("a connection");
    let calendars = CalendarRepository::new(&connection);
    let local = calendars.local().await.expect("local").id;
    let held = calendars
        .held_uid(local, "case-1@example.test")
        .await
        .expect("a read")
        .expect("Next up");
    let ours = String::from_utf8(held.object.clone()).expect("utf-8");
    let base = ours.replace("SUMMARY:Next up", "SUMMARY:Next");
    let theirs = base.replace("SUMMARY:Next", "SUMMARY:Next one").replace(
        "DESCRIPTION:Notes for Next up",
        "DESCRIPTION:Bring the slides",
    );
    let change = calendars
        .record_change(
            Some(held.id),
            local,
            postio_storage::repository::ChangeKind::Update,
            Some((base.as_bytes(), Some("\"1\""))),
            None,
            postio_model::clock::now().clone().timestamp(),
        )
        .await
        .expect("a change");
    calendars
        .settle(change, postio_storage::repository::ChangeState::Conflict)
        .await
        .expect("a conflict");
    calendars
        .hold_theirs(change, theirs.as_bytes(), "\"2\"")
        .await
        .expect("their version");
}

fn conflict_said(window: &postio_gtk::window::FocusWindow) -> Option<Vec<String>> {
    window.calendar()?.grid().conflict_said()
}

fn says(window: &postio_gtk::window::FocusWindow, words: &str) -> bool {
    conflict_said(window).is_some_and(|said| said.iter().any(|line| line == words))
}

pub fn return_on_a_conflicted_event_opens_the_table_and_2_keeps_theirs() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events(&fixture).await;
        conflicted(&fixture).await;
        let (window, _client) = fixture.open().await;
        let _ = plan_on(&window).await;

        support::keys(&window, &["Return"]);
        assert!(
            crate::settle_until(async || says(&window, "Next up changed in two places")).await,
            "Return on an event changed on both sides opens the table: {:?}",
            conflict_said(&window)
        );
        assert!(
            says(&window, "[Next up]") && says(&window, "*Next one*"),
            "the title differs and mine is chosen: {:?}",
            conflict_said(&window)
        );
        assert!(
            says(&window, "[Bring the slides]"),
            "the notes only they changed are theirs: {:?}",
            conflict_said(&window)
        );

        support::keys(&window, &["l"]);
        assert!(
            crate::settle_until(async || says(&window, "[Next one]")).await,
            "l chooses their title: {:?}",
            conflict_said(&window)
        );

        support::keys(&window, &["Escape"]);
        assert!(
            crate::settle_until(async || conflict_said(&window).is_none()).await,
            "Escape closes the table"
        );
        assert!(rings(&window, "Next up"), "the conflict still stands");

        support::keys(&window, &["Return"]);
        assert!(crate::settle_until(async || conflict_said(&window).is_some()).await);
        support::keys(&window, &["2"]);
        assert!(
            crate::settle_until(async || conflict_said(&window).is_none()
                && ringed(&window).is_some_and(|said| said.contains("Next one")))
            .await,
            "2 keeps their version: {:?}",
            ringed(&window)
        );
    });
}

pub fn v_on_an_event_the_person_organises_asks_whether_to_tell_the_guests() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events_where(
            &fixture,
            "ORGANIZER;CN=Test User:mailto:test@example.com\r\n\
             ATTENDEE;CN=Lena Park:mailto:lena@example.org\r\n\
             ATTENDEE;CN=Ben:mailto:ben@example.net\r\n",
        )
        .await;
        let (window, _client) = fixture.open().await;
        let view = plan_on(&window).await;

        support::keys(&window, &["v"]);
        assert!(
            crate::settle_until(async || view.editor().guests_switch().is_some()).await,
            "the move card offers the guests switch once it knows who is on it"
        );
        let switch = view.editor().guests_switch().expect("shown").clone();
        assert!(switch.is_active(), "on unless turned off (screen 09)");
        assert!(
            view.editor()
                .shown()
                .and_then(|editor| editor.guests)
                .is_some_and(|guests| guests.said.contains("the 2 guests get an update by email")),
            "{:?}",
            view.editor().shown().and_then(|editor| editor.guests)
        );
        switch.set_active(false);
        assert!(
            crate::settle_until(async || view
                .editor()
                .shown()
                .and_then(|editor| editor.guests)
                .is_some_and(|guests| !guests.on))
            .await,
            "the switch reaches the controller"
        );
    });
}

pub fn mod_e_on_a_guest_s_event_says_what_a_guest_may_change() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events_where(
            &fixture,
            "ORGANIZER;CN=Lena Park:mailto:lena@example.org\r\n\
             ATTENDEE;CN=Test User:mailto:test@example.com\r\n",
        )
        .await;
        let (window, _client) = fixture.open().await;
        let view = plan_on(&window).await;

        support::deliver_with(&window, "e", gtk::gdk::ModifierType::CONTROL_MASK);
        assert!(
            crate::settle_until(async || view.editor().is_open()).await,
            "mod+e on a guest's event opens what a guest may change"
        );
        let card = view.editor().shown().expect("the note");
        assert_eq!(card.heading, "Private note");
        assert_eq!(
            card.fields
                .iter()
                .map(|(field, _)| *field)
                .collect::<Vec<_>>(),
            [
                postio_ui::calendar::editor::EditorField::Remind,
                postio_ui::calendar::editor::EditorField::Notes
            ],
            "the time and the guests are the organiser's"
        );
        let banner = view.open_event().and_then(|open| open.banner);
        assert!(
            banner
                .as_deref()
                .is_some_and(|said| said.contains("Lena Park organises this")),
            "{banner:?}"
        );
    });
}

pub fn day_s_panel_on_a_guest_s_event_carries_the_guest_banner() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events_where(
            &fixture,
            "ORGANIZER;CN=Lena Park:mailto:lena@example.org\r\n\
             ATTENDEE;CN=Test User:mailto:test@example.com\r\n",
        )
        .await;
        let (window, _client) = fixture.open().await;
        let view = plan_on(&window).await;
        support::keys(&window, &["1"]);
        assert!(
            crate::settle_until(async || view
                .grid()
                .panel_banner_said()
                .is_some_and(|said| said.contains("Lena Park organises this")))
            .await,
            "Day's panel says what a guest may change: {:?}",
            view.grid().panel_banner_said()
        );
    });
}

async fn with_invitation(fixture: &Fixture) {
    let connection = fixture.database.connect().await.expect("a connection");
    let calendars = CalendarRepository::new(&connection);
    let local = calendars.local().await.expect("local").id;
    let now: jiff::Timestamp = (postio_model::clock::now()).clone().timestamp();
    let start = now + jiff::SignedDuration::from_mins(70);
    let event = calendars
        .put_event(&StoredEvent {
            calendar: local,
            uid: "invited@example.test".to_owned(),
            href: None,
            etag: None,
            object: format!(
                "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//t//EN\r\nBEGIN:VEVENT\r\nUID:invited@example.test\r\n\
                 DTSTAMP:20260101T000000Z\r\nDTSTART:{}\r\nDURATION:PT30M\r\nSUMMARY:Design sync\r\n\
                 ORGANIZER;CN=Hollis Varga:mailto:hollis@example.com\r\n\
                 ATTENDEE;CN=Ben Adeyemi;PARTSTAT=ACCEPTED:mailto:ben@example.com\r\n\
                 END:VEVENT\r\nEND:VCALENDAR\r\n",
                start.strftime("%Y%m%dT%H%M%SZ")
            )
            .into_bytes(),
            title: "Design sync".to_owned(),
            location: String::new(),
            starts_at: start,
            recurs: false,
            status: postio_model::calendar::EventStatus::Confirmed,
            my_partstat: Some("NEEDS-ACTION".to_owned()),
            source_message: None,
        })
        .await
        .expect("an invitation");
    calendars
        .set_occurrences(
            event,
            &[StoredOccurrence {
                start,
                end: start + jiff::SignedDuration::from_mins(30),
                all_day: false,
                floating: false,
                recurrence_id: None,
            }],
        )
        .await
        .expect("its occurrence");
}

pub fn day_s_panel_describes_the_ringed_event_and_follows_j() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events(&fixture).await;
        let (window, _client) = fixture.open().await;
        let view = plan_on(&window).await;
        support::keys(&window, &["1"]);
        assert!(
            crate::settle_until(async || view.grid().panel_said().as_deref() == Some("Next up"))
                .await,
            "Day's panel describes the ringed event: {:?}",
            view.grid().panel_said()
        );
        support::keys(&window, &["j"]);
        assert!(
            crate::settle_until(async || view.grid().panel_said().as_deref() == Some("After that"))
                .await,
            "the panel follows the ring: {:?}",
            view.grid().panel_said()
        );
    });
}

pub fn return_on_an_invitation_opens_its_popover_and_escape_closes_it() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events(&fixture).await;
        with_invitation(&fixture).await;
        let (window, _client) = fixture.open().await;
        let view = plan_on(&window).await;
        support::keys(&window, &["j"]);
        assert!(
            crate::settle_until(async || rings(&window, "Design sync ?")).await,
            "{:?}",
            ringed(&window)
        );
        support::keys(&window, &["Return"]);
        assert!(
            crate::settle_until(
                async || view.grid().invitation_said().as_deref() == Some("Design sync")
            )
            .await,
            "Return on an invitation opens its popover"
        );
        assert_eq!(
            view.grid().view_said(),
            Some(postio_ui::calendar::screen::GridView::Plan),
            "not Day"
        );
        support::keys(&window, &["Escape"]);
        assert!(crate::settle_until(async || view.grid().invitation_said().is_none()).await);
        assert!(
            window.calendar().is_some(),
            "Escape closes only the popover"
        );
    });
}

pub fn a_broken_calendar_account_is_in_the_toolbar_and_settings_names_its_fix() {
    use postio_dav::{CalendarBackend, FakeCalendars, Fault};
    use std::sync::Arc;
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        let fake = Arc::new(FakeCalendars::new());
        fake.calendar("work", "Work", true);
        fake.fail_next(Fault::Unauthorized);
        let backend: Arc<dyn CalendarBackend> = fake;
        let account = fixture.account.id;
        let (window, _client) = fixture
            .open_wired(move |wiring| {
                wiring.calendars.hold(account, backend);
                wiring
            })
            .await;
        let line = format!(
            "\u{25cf} {} needs a new password",
            fixture.account.address.address
        );
        let trouble = || window.chrome().and_then(|chrome| chrome.calendar_trouble());
        assert!(
            crate::settle_until(async || trouble().as_deref() == Some(line.as_str())).await,
            "the toolbar names the account: {:?}",
            trouble()
        );

        window.chrome().expect("chrome").press_calendar_trouble();
        let settings = crate::settings::settings_shown(&window).await;
        assert!(settings.is_some(), "the line opens Settings");
        let panel = window.settings().expect("settings").panel().clone();
        assert!(
            crate::settle_until(async || panel
                .calendars_texts()
                .contains(&"Update password".to_owned()))
            .await,
            "at Calendars, with the fix: {:?}",
            panel.calendars_texts()
        );
        assert!(
            panel
                .calendars_texts()
                .iter()
                .any(|text| text.starts_with("The password stopped working")),
            "{:?}",
            panel.calendars_texts()
        );

        let form = || {
            support::descendants(&window)
                .into_iter()
                .find_map(|widget| {
                    widget
                        .downcast::<postio_widgets::onboarding::Onboarding>()
                        .ok()
                })
                .filter(|form| form.is_mapped())
        };
        panel.test_press_calendar_sync("Update password");
        assert!(
            crate::settle_until(async || form().is_some()).await,
            "Update password opens the account's credential form"
        );
    });
}

pub fn add_account_in_calendar_turns_on_a_mail_account_s_calendars() {
    use postio_dav::{CalendarBackend, FakeCalendars};
    use postio_session::calendar_servers::CalendarServers;
    use postio_ui::calendar::accounts::OfferField;
    use std::sync::Arc;
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events(&fixture).await;
        let fake = Arc::new(FakeCalendars::new());
        fake.calendar("work", "Work", true);
        let secrets = Arc::new(postio_account::secret::MemorySecretStore::new());
        let kept = Arc::clone(&secrets);
        let (window, _client) = fixture
            .open_wired(move |mut wiring| {
                wiring.secrets = kept;
                wiring.calendars = Arc::new(CalendarServers::new(Arc::new(move |_, _| {
                    Ok(Arc::clone(&fake) as Arc<dyn CalendarBackend>)
                })));
                wiring
            })
            .await;
        let view = plan_on(&window).await;

        support::press(
            &window,
            "n",
            gtk::gdk::ModifierType::CONTROL_MASK | gtk::gdk::ModifierType::SHIFT_MASK,
        );
        let card = view.accounts();
        let address = fixture.account.address.address.clone();
        assert!(
            crate::settle_until(async || card
                .texts()
                .iter()
                .any(|text| text.ends_with(address.as_str())))
            .await,
            "Add account in Calendar lists the mail account: {:?}",
            card.texts()
        );
        assert!(
            card.texts().contains(&"Add a mail account".to_owned()),
            "{:?}",
            card.texts()
        );

        card.type_into(OfferField::Address, "https://dav.example.test/");
        card.type_into(OfferField::Password, "app-secret");
        support::deliver_with(&window, "Return", gtk::gdk::ModifierType::empty());
        assert!(
            crate::settle_until(async || !card.is_open()).await,
            "Return connects and the dialog closes: {:?}",
            card.texts()
        );
        assert!(
            crate::settle_until(
                async || view.grid().calendars_said().as_deref() == Some("Calendars 2 of 2")
            )
            .await,
            "the account's calendar arrives: {:?}",
            view.grid().calendars_said()
        );
        assert_eq!(secrets.len(), 1, "the password went to the keyring");
    });
}

pub fn a_reminder_s_open_shows_its_event_on_its_day() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events(&fixture).await;
        let tomorrow = {
            let connection = fixture.database.connect().await.expect("a connection");
            let now = (postio_model::clock::now()).clone().timestamp();
            CalendarRepository::new(&connection)
                .agenda(postio_model::calendar::AgendaAnchor::From(now), 10)
                .await
                .expect("the agenda")
                .into_iter()
                .find(|entry| entry.title == "Tomorrow's")
                .expect("tomorrow's event")
        };
        let (window, _client) = fixture.open().await;
        assert!(window.calendar().is_none(), "the window opens on mail");

        window.reminder_pressed(
            postio_ui::notify::ReminderAction::Open,
            tomorrow.event,
            tomorrow.start,
            tomorrow.start - jiff::SignedDuration::from_mins(10),
        );

        assert!(
            crate::settle_until(async || rings(&window, "Tomorrow's")).await,
            "Open rings the reminder's event: {:?}",
            ringed(&window)
        );
        assert_eq!(
            window.calendar().expect("Calendar").grid().view_said(),
            Some(postio_ui::calendar::screen::GridView::Day)
        );
    });
}

pub fn the_invitation_popover_names_the_mail_it_came_in() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        let (message, _) = fixture
            .file(
                ("Hollis Varga", "hollis@example.com"),
                "Invitation: Design sync",
                "Join us.",
                30,
            )
            .await;
        with_events(&fixture).await;
        with_invitation(&fixture).await;
        {
            let connection = fixture.database.connect().await.expect("a connection");
            postio_storage::sql::execute(
                &connection,
                "UPDATE events SET source_message_id = ?1 WHERE uid = 'invited@example.test'",
                [message.get()],
            )
            .await
            .expect("the invitation's mail");
        }
        let (window, _client) = fixture.open().await;
        let view = plan_on(&window).await;
        support::keys(&window, &["j"]);
        assert!(crate::settle_until(async || rings(&window, "Design sync ?")).await);
        support::keys(&window, &["Return"]);
        let texts = || view.grid().invitation_texts();
        assert!(
            crate::settle_until(async || texts().contains(&"Invitation: Design sync".to_owned()))
                .await,
            "In your mail names the invitation's message: {:?}",
            texts()
        );
        assert!(texts().contains(&"In your mail".to_owned()));
    });
}

pub fn return_twice_on_an_invitation_opens_its_mail() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        let (message, _) = fixture
            .file(
                ("Hollis Varga", "hollis@example.com"),
                "Invitation: Design sync",
                "Join us.",
                30,
            )
            .await;
        with_events(&fixture).await;
        with_invitation(&fixture).await;
        {
            let connection = fixture.database.connect().await.expect("a connection");
            postio_storage::sql::execute(
                &connection,
                "UPDATE events SET source_message_id = ?1 WHERE uid = 'invited@example.test'",
                [message.get()],
            )
            .await
            .expect("the invitation's mail");
        }
        let (window, _client) = fixture.open().await;
        let view = plan_on(&window).await;
        support::keys(&window, &["j"]);
        assert!(crate::settle_until(async || rings(&window, "Design sync ?")).await);
        support::keys(&window, &["Return"]);
        assert!(
            crate::settle_until(async || view.grid().invitation_said().is_some()).await,
            "the popover first"
        );

        support::keys(&window, &["Return"]);

        assert!(
            crate::settle_until(async || window.reading().is_some_and(|reading| reading.is_open()))
                .await,
            "Return in the popover opens the invitation's message"
        );
        assert!(window.calendar().is_none(), "in Mail");
    });
}

pub fn settings_turns_an_account_s_calendars_off_after_asking() {
    use postio_dav::{CalendarBackend, FakeCalendars};
    use postio_session::calendar_servers::CalendarServers;
    use std::sync::Arc;
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        let fake = Arc::new(FakeCalendars::new());
        fake.calendar("work", "Work", true);
        let account = fixture.account.id;
        {
            let connection = fixture.database.connect().await.expect("a connection");
            CalendarRepository::new(&connection)
                .set_server(&postio_model::calendar::CalendarServer {
                    account,
                    url: "https://dav.example.test/".to_owned(),
                    username: "ada".to_owned(),
                })
                .await
                .expect("a server");
        }
        let (window, _client) = fixture
            .open_wired(move |mut wiring| {
                let calendars = CalendarServers::new(Arc::new(move |_, _| {
                    Ok(Arc::clone(&fake) as Arc<dyn CalendarBackend>)
                }));
                calendars.hold(account, Arc::new(FakeCalendars::new()));
                wiring.calendars = Arc::new(calendars);
                wiring
            })
            .await;
        support::deliver_with(&window, "comma", gtk::gdk::ModifierType::CONTROL_MASK);
        assert!(crate::settings::settings_shown(&window).await.is_some());
        let panel = window.settings().expect("settings").panel().clone();
        panel.show_section(postio_ui::settings::Section::Calendars);
        let turn_off = postio_ui::calendar::settings::TURN_OFF.to_owned();
        assert!(
            crate::settle_until(async || panel.calendars_texts().contains(&turn_off)).await,
            "an account with calendars offers Turn off: {:?}",
            panel.calendars_texts()
        );

        assert!(
            panel.calendar_button_is_destructive(&turn_off),
            "Turn off removes calendars, so it looks like it does"
        );
        assert!(
            !panel.calendar_button_is_destructive("Sync now"),
            "Sync now is routine"
        );

        panel.test_press_calendar_sync(&turn_off);
        let dialog = panel.turn_off_dialog().expect("Turn off asks first");
        assert_eq!(
            dialog.heading().as_deref(),
            Some(
                format!(
                    "Turn off calendars for {}?",
                    fixture.account.address.address
                )
                .as_str()
            )
        );
        dialog.emit_by_name::<()>("response", &[&"turn-off"]);

        assert!(
            crate::settle_until(async || !panel.calendars_texts().contains(&turn_off)).await,
            "the account has no calendars left: {:?}",
            panel.calendars_texts()
        );
        let connection = fixture.database.connect().await.expect("a connection");
        assert!(
            CalendarRepository::new(&connection)
                .servers()
                .await
                .expect("servers")
                .is_empty()
        );
    });
}

pub fn y_answers_an_invitation_that_came_only_by_sync() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events(&fixture).await;
        with_invitation(&fixture).await;
        let address = fixture.account.address.address.clone();
        {
            let connection = fixture.database.connect().await.expect("a connection");
            let mut identity =
                postio_model::Identity::new(fixture.account.id, fixture.account.address.clone());
            identity.is_default = true;
            postio_storage::repository::IdentityRepository::new(&connection)
                .create(&mut identity)
                .await
                .expect("an identity");
            let held = CalendarRepository::new(&connection)
                .held_uid(
                    CalendarRepository::new(&connection)
                        .local()
                        .await
                        .expect("local")
                        .id,
                    "invited@example.test",
                )
                .await
                .expect("a read")
                .expect("the invitation");
            let object = String::from_utf8(held.object.clone())
                .expect("utf-8")
                .replace(
                    "END:VEVENT",
                    &format!("ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:{address}\r\nEND:VEVENT"),
                );
            postio_storage::sql::execute(
                &connection,
                "UPDATE events SET object = ?1 WHERE id = ?2",
                (object.into_bytes(), held.id.get()),
            )
            .await
            .expect("the person is invited");
        }
        let (window, _client) = fixture.open().await;
        plan_on(&window).await;
        support::keys(&window, &["j"]);
        assert!(crate::settle_until(async || rings(&window, "Design sync ?")).await);

        support::keys(&window, &["y"]);

        let accepted = || async {
            let connection = fixture.database.connect().await.expect("a connection");
            CalendarRepository::new(&connection)
                .agenda(
                    postio_model::calendar::AgendaAnchor::From(
                        (postio_model::clock::now()).clone().timestamp(),
                    ),
                    10,
                )
                .await
                .expect("the agenda")
                .into_iter()
                .any(|entry| {
                    entry.title == "Design sync" && entry.my_partstat.as_deref() == Some("ACCEPTED")
                })
        };
        assert!(
            crate::settle_until(async || accepted().await).await,
            "y answers it though no mail brought it"
        );
    });
}

pub fn mod_j_joins_the_ringed_event_s_call_in_the_browser() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events(&fixture).await;
        {
            let connection = fixture.database.connect().await.expect("a connection");
            let held = CalendarRepository::new(&connection)
                .held_uid(
                    CalendarRepository::new(&connection)
                        .local()
                        .await
                        .expect("local")
                        .id,
                    "case-1@example.test",
                )
                .await
                .expect("a read")
                .expect("Next up");
            let object = String::from_utf8(held.object.clone())
                .expect("utf-8")
                .replace(
                    "SUMMARY:Next up\r\n",
                    "SUMMARY:Next up\r\nLOCATION:https://meet.google.com/abc-defg-hij\r\n",
                );
            postio_storage::sql::execute(
                &connection,
                "UPDATE events SET object = ?1 WHERE id = ?2",
                (object.into_bytes(), held.id.get()),
            )
            .await
            .expect("the call link");
        }
        let (window, _client) = fixture.open().await;
        let opened: std::rc::Rc<std::cell::RefCell<Vec<String>>> = std::rc::Rc::default();
        window.set_launcher({
            let opened = std::rc::Rc::clone(&opened);
            move |uri| opened.borrow_mut().push(uri.to_owned())
        });
        plan_on(&window).await;

        support::press(&window, "j", gtk::gdk::ModifierType::CONTROL_MASK);

        assert!(
            crate::settle_until(async || !opened.borrow().is_empty()).await,
            "mod+j opens the call"
        );
        assert_eq!(*opened.borrow(), ["https://meet.google.com/abc-defg-hij"]);
    });
}

pub fn r_offers_free_times_and_fills_the_first() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events(&fixture).await;
        let (window, _client) = fixture.open().await;
        let view = plan_on(&window).await;

        support::keys(&window, &["r"]);

        let editor = view.editor();
        assert!(
            crate::settle_until(async || editor.free_said().is_some()).await,
            "r lists the free times"
        );
        let shown = editor.shown().expect("the move prompt");
        let said = editor.free_said().expect("said");
        assert!(said.starts_with("Free: "), "{said}");
        let starts = shown
            .fields
            .iter()
            .find(|(field, _)| *field == postio_ui::calendar::editor::EditorField::Starts)
            .map(|(_, text)| text.clone())
            .expect("a start");
        assert_eq!(
            Some(&starts),
            shown.suggestions.first(),
            "filled with the first"
        );

        support::keys(&window, &["Tab"]);
        let second = shown.suggestions.get(1).cloned().expect("a second offer");
        assert!(
            crate::settle_until(async || editor
                .shown()
                .is_some_and(|now| now.fields.iter().any(|(field, text)| *field
                    == postio_ui::calendar::editor::EditorField::Starts
                    && *text == second)))
            .await,
            "Tab takes the next free time"
        );
    });
}

pub fn p_opens_propose_a_time_with_free_times() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events(&fixture).await;
        with_invitation(&fixture).await;
        let (window, _client) = fixture.open().await;
        let view = plan_on(&window).await;
        support::keys(&window, &["j"]);
        assert!(crate::settle_until(async || rings(&window, "Design sync ?")).await);

        support::keys(&window, &["p"]);

        let editor = view.editor();
        assert!(
            crate::settle_until(async || editor.shown().is_some_and(
                |shown| shown.heading == "Propose a new time for Design sync to Hollis Varga"
            ))
            .await,
            "p opens the proposal prompt, naming the event and its organiser: {:?}",
            editor.shown().map(|shown| shown.heading)
        );
        assert!(
            editor
                .free_said()
                .is_some_and(|said| said.starts_with("Free: "))
        );
    });
}

pub fn clicking_a_cell_chooses_that_side_after_the_same_screen_is_shown_again() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events(&fixture).await;
        conflicted(&fixture).await;
        let (window, _client) = fixture.open().await;
        let _ = plan_on(&window).await;
        support::keys(&window, &["Return"]);
        assert!(crate::settle_until(async || says(&window, "[Next up]")).await);

        let theirs = window
            .calendar()
            .and_then(|calendar| calendar.grid().conflict_cell("Next one"))
            .expect("their title is a cell");
        window
            .calendar()
            .expect("the calendar")
            .grid()
            .test_show_again();
        support::click(&window, &theirs, 1);

        assert!(
            crate::settle_until(async || says(&window, "[Next one]")).await,
            "a click chooses their title: {:?}",
            conflict_said(&window)
        );
    });
}

pub fn question_mark_opens_the_key_map_from_the_calendar() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events(&fixture).await;
        let (window, _client) = fixture.open().await;
        plan_on(&window).await;

        support::press(&window, "question", gtk::gdk::ModifierType::SHIFT_MASK);

        assert!(
            crate::settle_until(async || window.key_map().is_some()).await,
            "? teaches the keys wherever the person is"
        );
        let titles = || -> Vec<String> {
            let Some(dialog) = window.key_map() else {
                return Vec::new();
            };
            support::with_class(&dialog, "focus-keymap-row")
                .iter()
                .map(|row| support::texts(&support::only(row, "focus-keymap-title")).join(" "))
                .collect()
        };
        assert!(
            crate::settle_until(async || titles().iter().any(|title| title == "Reschedule")).await,
            "the calendar's own keys are on it: {:?}",
            titles()
        );
        let dialog = window.key_map().expect("the key map");
        let groups: Vec<String> = support::with_class(&dialog, "focus-keymap-group-title")
            .iter()
            .map(|title| support::texts(title).join(" "))
            .collect();
        assert_eq!(
            groups.first().map(String::as_str),
            Some("Calendar"),
            "the place the person is in comes first: {groups:?}"
        );
    });
}
