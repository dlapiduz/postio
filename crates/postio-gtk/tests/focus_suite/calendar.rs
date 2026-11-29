use chrono::{DateTime, Duration, Utc};
use gtk::prelude::*;
use postio_storage::repository::{CalendarRepository, StoredEvent, StoredOccurrence};

use crate::support::{self, Fixture};

pub async fn with_events(fixture: &Fixture) {
    let connection = fixture.database.connect().await.expect("a connection");
    let calendars = CalendarRepository::new(&connection);
    let local = calendars.local().await.expect("local").id;
    let unrounded: DateTime<Utc> = postio_model::clock::now().to_utc();
    let now = unrounded - Duration::nanoseconds(i64::from(unrounded.timestamp_subsec_nanos()));
    for (n, (title, from_now)) in [
        ("Earlier", -120),
        ("Next up", 60),
        ("After that", 180),
        ("Tomorrow's", 26 * 60),
    ]
    .into_iter()
    .enumerate()
    {
        let start = now + Duration::minutes(from_now);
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
                    start.format("%Y%m%dT%H%M%SZ")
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
                    end: start + Duration::minutes(30),
                    all_day: false,
                    floating: false,
                    recurrence_id: None,
                }],
            )
            .await
            .expect("its occurrence");
    }
}

pub fn g_e_opens_agenda_on_the_next_event_and_return_and_escape_walk_back_home() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events(&fixture).await;
        let (window, _client) = fixture.open().await;

        support::keys(&window, &["g", "e"]);
        assert!(
            crate::settle_until(async || window
                .calendar()
                .and_then(|view| view.ringed())
                .is_some_and(|row| row.title == "Next up"))
            .await,
            "Agenda opens with the ring on the next event that has not ended"
        );
        let view = window.calendar().expect("the agenda");

        support::keys(&window, &["j"]);
        assert!(
            crate::settle_until(async || view
                .ringed()
                .is_some_and(|row| row.title == "After that"))
            .await,
            "j moves the ring to the next occurrence"
        );

        support::keys(&window, &["Return"]);
        assert!(
            crate::settle_until(async || view
                .open_event()
                .is_some_and(|open| open.notes == "Notes for After that"))
            .await,
            "Return opens the event with its notes"
        );

        support::keys(&window, &["Escape"]);
        assert!(crate::settle_until(async || view.open_event().is_none()).await);
        assert_eq!(
            view.ringed().map(|row| row.title).as_deref(),
            Some("After that")
        );

        support::keys(&window, &["Escape"]);
        assert!(
            crate::settle_until(async || window.calendar().is_none()).await,
            "a second Escape leaves Calendar"
        );
        assert!(
            !support::subjects(&window).is_empty(),
            "the inbox is back with its rows"
        );
    });
}

pub fn slash_in_calendar_finds_an_event_and_return_opens_it_there() {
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
                        postio_model::calendar::AgendaAnchor::From(chrono::DateTime::UNIX_EPOCH),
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
        support::keys(&window, &["g", "e"]);
        assert!(
            crate::settle_until(async || window
                .calendar()
                .and_then(|view| view.ringed())
                .is_some())
            .await
        );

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
                .and_then(|view| view.open_event())
                .is_some_and(|open| open.notes == "Notes for After that"))
            .await,
            "Return opens the event in Calendar"
        );

        support::keys(&window, &["Escape"]);
        support::keys(&window, &["Escape"]);
        assert!(
            crate::settle_until(async || window.results().is_some()).await,
            "Escape climbs back to the results it was found in"
        );
    });
}

pub fn c_types_a_new_event_and_mod_s_puts_it_in_the_agenda() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events(&fixture).await;
        let (window, _client) = fixture.open().await;
        support::keys(&window, &["g", "e"]);
        assert!(
            crate::settle_until(async || window
                .calendar()
                .and_then(|view| view.ringed())
                .is_some())
            .await
        );
        let view = window.calendar().expect("the agenda");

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
            crate::settle_until(async || !view.editor().is_open()
                && view.ringed().is_some_and(|row| row.title == "Dentist"))
            .await,
            "mod+s saves, closes the editor and rings the new event"
        );
        assert!(
            crate::settle_until(async || view
                .keyboard_row()
                .is_some_and(|row| row.contains("Dentist")))
            .await,
            "the keyboard is on the ringed row, not another: {:?}",
            view.keyboard_row()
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
        support::keys(&window, &["g", "e"]);
        assert!(
            crate::settle_until(async || window
                .calendar()
                .and_then(|view| view.ringed())
                .is_some_and(|row| row.title == "Next up"))
            .await
        );
        let view = window.calendar().expect("the agenda");
        support::keys(&window, &["c"]);
        assert!(crate::settle_until(async || view.editor().is_open()).await);
        view.editor()
            .entry(postio_ui::calendar::editor::EditorField::Title)
            .expect("a title field")
            .set_text("Not kept");

        support::keys(&window, &["Escape"]);
        assert!(
            crate::settle_until(async || !view.editor().is_open()
                && view.ringed().is_some_and(|row| row.title == "Next up")
                && view.list_has_keyboard())
            .await,
            "Escape closes the editor and gives the keyboard back to the agenda's ring"
        );
    });
}

async fn agenda_on(
    window: &postio_gtk::window::FocusWindow,
) -> std::rc::Rc<postio_gtk::calendar::AgendaView> {
    support::keys(window, &["g", "e"]);
    assert!(
        crate::settle_until(async || window
            .calendar()
            .and_then(|view| view.ringed())
            .is_some_and(|row| row.title == "Next up"))
        .await
    );
    window.calendar().expect("the agenda")
}

pub fn v_moves_the_ringed_event_to_next_week() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events(&fixture).await;
        let (window, _client) = fixture.open().await;
        let view = agenda_on(&window).await;
        let before = view.ringed().expect("ringed").time;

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
        starts.set_text("next week");
        starts.emit_activate();

        assert!(
            crate::settle_until(async || !view.editor().is_open()
                && view
                    .ringed()
                    .is_some_and(|row| row.title == "Next up" && row.time == before)
                && view.titles().last().is_some_and(|title| title == "Next up"))
            .await,
            "Return moves it a week on at its own time, after the rest: {:?}",
            view.titles()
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
        let view = agenda_on(&window).await;

        support::keys(&window, &["numbersign"]);
        assert!(
            crate::settle_until(async || !view.titles().contains(&"Next up".to_owned())).await,
            "# deletes it at once: {:?}",
            view.titles()
        );

        support::keys(&window, &["z"]);
        assert!(
            crate::settle_until(async || view.titles().contains(&"Next up".to_owned())).await,
            "undo brings it back: {:?}",
            view.titles()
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
        let notices: std::rc::Rc<std::cell::RefCell<Vec<postio_ui::notify::ReminderNotice>>> =
            std::rc::Rc::default();
        window.set_reminder_sink({
            let (told, notices) = (std::rc::Rc::clone(&told), std::rc::Rc::clone(&notices));
            move |notice| {
                told.borrow_mut().push(notice.body.clone());
                notices.borrow_mut().push(notice.clone());
            }
        });
        let starts = postio_model::clock::now().to_utc() - Duration::hours(2);

        assert!(sink.emit(postio_core::Event::ReminderDue {
            event: postio_model::ids::EventId::new(7),
            title: "Standup".to_owned(),
            starts,
            due: starts - Duration::minutes(10),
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
        let notice = notices.borrow()[0].clone();
        assert_eq!(notice.buttons, ["Open", "Snooze 5 min"]);

        window.reminder_action("open-reminder", &notice.target);
        assert!(
            crate::settle_until(async || window.calendar().is_some()).await,
            "Open goes to Calendar"
        );
    });
}

pub fn an_event_changed_in_both_places_opens_on_both_and_keep_this_one_keeps_it() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        with_events(&fixture).await;
        let event = {
            let connection = fixture.database.connect().await.expect("a connection");
            let calendars = CalendarRepository::new(&connection);
            let local = calendars.local().await.expect("local").id;
            let held = calendars
                .held_uid(local, "case-1@example.test")
                .await
                .expect("a read")
                .expect("Next up");
            let change = calendars
                .record_change(
                    Some(held.id),
                    local,
                    postio_storage::repository::ChangeKind::Update,
                    Some((&held.object, None)),
                    None,
                    Utc::now(),
                )
                .await
                .expect("a change");
            calendars
                .settle(change, postio_storage::repository::ChangeState::Conflict)
                .await
                .expect("a conflict");
            let theirs = String::from_utf8(held.object.clone())
                .expect("text")
                .replace("SUMMARY:Next up", "SUMMARY:Moved by the server");
            calendars
                .hold_theirs(change, theirs.as_bytes(), "\"2\"")
                .await
                .expect("held");
            held.id
        };
        let (window, _client) = fixture.open().await;

        support::keys(&window, &["g", "e"]);
        let view = window.calendar().expect("the agenda");
        assert!(
            crate::settle_until(async || view.ringed().is_some_and(|row| row.title == "Next up"))
                .await
        );
        assert!(
            crate::settle_until(async || support::texts(&window)
                .iter()
                .any(|text| text == "Changed in both places"))
            .await,
            "the row says it changed in both places before it is opened"
        );
        support::keys(&window, &["Return"]);
        let keeps = || -> Vec<gtk::Label> {
            support::descendants(&window)
                .into_iter()
                .filter_map(|widget| widget.downcast::<gtk::Label>().ok())
                .filter(|label| label.is_mapped() && label.text() == "Keep this one")
                .collect()
        };
        assert!(
            crate::settle_until(async || keeps().len() == 2).await,
            "each version has its own Keep this one: {:?}",
            support::texts(&window)
        );
        let said = support::texts(&window);
        for wanted in [
            "Changed on the server too",
            "This computer",
            "Moved by the server",
        ] {
            assert!(said.iter().any(|text| text == wanted), "{wanted}: {said:?}");
        }

        support::keys(&window, &["s"]);

        let database = fixture.database.clone();
        assert!(
            crate::settle_until(async || {
                let connection = database.connect().await.expect("a connection");
                CalendarRepository::new(&connection)
                    .held(event)
                    .await
                    .expect("a read")
                    .is_some_and(|held| {
                        String::from_utf8_lossy(&held.object)
                            .contains("SUMMARY:Moved by the server")
                    })
            })
            .await,
            "keeping the server's version puts it here"
        );
        assert!(
            crate::settle_until(async || keeps().is_empty()).await,
            "the conflict is settled and the card shows one version"
        );
    });
}
