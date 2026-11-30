use gtk::prelude::*;
use postio_storage::repository::{CalendarRepository, StoredEvent, StoredOccurrence};

use crate::support::{self, Fixture};

pub async fn with_events(fixture: &Fixture) {
    let connection = fixture.database.connect().await.expect("a connection");
    let calendars = CalendarRepository::new(&connection);
    let local = calendars.local().await.expect("local").id;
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
        let event = calendars
            .put_event(&StoredEvent {
                calendar: local,
                uid: format!("case-{n}@example.test"),
                href: None,
                etag: None,
                object: format!(
                    "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//t//EN\r\nBEGIN:VEVENT\r\nUID:case-{n}@example.test\r\n\
                     DTSTAMP:20260101T000000Z\r\nDTSTART:{}\r\nDURATION:PT30M\r\nSUMMARY:{title}\r\n\
                     DESCRIPTION:Notes for {title}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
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

pub fn c_types_a_new_event_and_mod_s_puts_it_on_the_grid() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events(&fixture).await;
        let (window, _client) = fixture.open().await;
        let view = plan_on(&window).await;

        support::keys(&window, &["c"]);
        let title = view
            .editor()
            .entry(postio_ui::calendar::editor::EditorField::Title)
            .expect("a title field")
            .clone();
        assert!(
            crate::settle_until(async || title.has_focus() || title.focus_child().is_some()).await,
            "c opens the editor with the keyboard in its title"
        );
        title.set_text("Dentist");
        support::deliver_with(&window, "s", gtk::gdk::ModifierType::CONTROL_MASK);

        assert!(
            crate::settle_until(async || !view.editor().is_open() && rings(&window, "Dentist"))
                .await,
            "mod+s saves, closes the editor and rings the new event: {:?}",
            ringed(&window)
        );
        assert!(
            crate::settle_until(async || view.grid().has_keyboard()).await,
            "the keyboard is back on the grid"
        );
    });
}

pub fn escape_leaves_the_editor_without_saving() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events(&fixture).await;
        let (window, _client) = fixture.open().await;
        let view = plan_on(&window).await;
        support::keys(&window, &["c"]);
        assert!(crate::settle_until(async || view.editor().is_open()).await);
        view.editor()
            .entry(postio_ui::calendar::editor::EditorField::Title)
            .expect("a title field")
            .set_text("Not kept");

        support::keys(&window, &["Escape"]);
        assert!(
            crate::settle_until(async || !view.editor().is_open()
                && rings(&window, "Next up")
                && view.grid().has_keyboard())
            .await,
            "Escape closes the editor and gives the keyboard back to the grid's ring"
        );
        assert!(!view.grid().titles_said().contains(&"Not kept".to_owned()));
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
