use jiff::ZonedDateTime;
use jiff::civil::date;
use postio_model::calendar::{AgendaEntry, EventStatus};
use postio_model::ids::{CalendarId, EventId};
use postio_ui::calendar::quick_add::{Choice, Invited, Marks, Nearby, default_calendar, quick_add};

fn at(month: i8, day: i8, hour: i8, minute: i8) -> ZonedDateTime {
    date(2026, month, day)
        .at(hour, minute, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::fixed(jiff::tz::offset(2)))
        .unwrap()
}

fn choices() -> Vec<Choice> {
    vec![
        Choice {
            id: CalendarId::new(1),
            name: "On this computer".to_owned(),
            address: None,
        },
        Choice {
            id: CalendarId::new(2),
            name: "Work".to_owned(),
            address: Some("ada@example.com".to_owned()),
        },
        Choice {
            id: CalendarId::new(3),
            name: "Personal".to_owned(),
            address: Some("ada@example.net".to_owned()),
        },
    ]
}

fn marked() -> Marks {
    Marks {
        work: Some(CalendarId::new(2)),
        outside: Some(CalendarId::new(3)),
        ..Marks::default()
    }
}

#[test]
fn the_default_calendar_follows_d14() {
    let monday_10 = at(9, 28, 10, 0);
    let monday_20 = at(9, 28, 20, 0);
    let saturday_10 = at(10, 3, 10, 0);
    for (invitees, when, marks, expected) in [
        (&["ben@example.com"][..], &monday_20, marked(), "Work"),
        (&["kim@example.org"][..], &monday_10, marked(), "Personal"),
        (&[][..], &monday_10, marked(), "Work"),
        (&[][..], &monday_20, marked(), "Personal"),
        (&[][..], &saturday_10, marked(), "Personal"),
        (&[][..], &monday_10, Marks::default(), "On this computer"),
        (
            &["kim@example.org"][..],
            &monday_10,
            Marks::default(),
            "On this computer",
        ),
    ] {
        let invitees: Vec<String> = invitees.iter().map(|&a| a.to_owned()).collect();
        let (chosen, why) = default_calendar(&choices(), &marks, &invitees, when)
            .expect("a calendar is always chosen when one exists");
        let name = &choices().into_iter().find(|c| c.id == chosen).unwrap().name;
        assert_eq!(name, expected, "{invitees:?} at {when}: {why}");
        assert!(!why.is_empty(), "the choice says why");
    }
}

fn nothing() -> Nearby<'static> {
    Nearby {
        entries: &[],
        loaded: (date(2026, 9, 28), date(2026, 10, 5)),
        viewing: date(2026, 9, 28),
    }
}

fn row(view: &postio_ui::calendar::quick_add::QuickAddView, label: &str) -> (String, String) {
    view.rows
        .iter()
        .find(|row| row.label == label)
        .map(|row| (row.value.clone(), row.from.clone()))
        .unwrap_or_else(|| panic!("no {label} row in {:?}", view.rows))
}

#[test]
fn each_row_says_what_it_came_from_and_the_calendar_says_why() {
    let keymap = postio_core::Keymap::default();
    let (view, made) = quick_add(
        "Lunch with Ana thursday 12:30 at Harbor Café",
        &at(9, 28, 11, 20),
        nothing(),
        &choices(),
        &marked(),
        None,
        &[],
        &keymap,
    );
    assert_eq!(row(&view, "What").0, "Lunch with Ana");
    let (when, from) = row(&view, "When");
    assert_eq!(when, "Thu 1 Oct, 12:30\u{2013}13:30");
    assert!(from.contains("\u{201c}thursday 12:30\u{201d}"), "{from}");
    assert_eq!(row(&view, "Where").0, "Harbor Café");
    assert_eq!(
        row(&view, "Calendar").0,
        "Personal",
        "Ana has no address on a work domain (screen 05)"
    );
    let (fields, calendar) = made.expect("a line with a title makes an event");
    assert_eq!(calendar, CalendarId::new(3));
    assert_eq!(fields.title, "Lunch with Ana");
    assert_eq!(fields.location, "Harbor Café");
}

#[test]
fn a_chosen_calendar_overrides_the_default_and_says_so() {
    let keymap = postio_core::Keymap::default();
    let (view, made) = quick_add(
        "Gym tomorrow 7am",
        &at(9, 28, 11, 20),
        nothing(),
        &choices(),
        &marked(),
        Some(CalendarId::new(1)),
        &[],
        &keymap,
    );
    let (name, why) = row(&view, "Calendar");
    assert_eq!(name, "On this computer");
    assert_eq!(why, "chosen with Tab");
    assert_eq!(made.map(|(_, calendar)| calendar), Some(CalendarId::new(1)));
}

#[test]
fn the_strip_names_a_clash_and_otherwise_says_how_long_is_free() {
    let keymap = postio_core::Keymap::default();
    let entry = |id, hour, title: &str| AgendaEntry {
        event: EventId::new(id),
        calendar: CalendarId::new(2),
        calendar_name: "Work".to_owned(),
        colour: None,
        title: title.to_owned(),
        location: String::new(),
        start: at(10, 1, hour, 0).timestamp(),
        end: at(10, 1, hour + 1, 0).timestamp(),
        all_day: false,
        floating: false,
        recurrence_id: None,
        status: EventStatus::Confirmed,
        my_partstat: None,
        queued: false,
        conflict: false,
    };
    let day = [entry(1, 11, "Standup"), entry(2, 15, "Review")];
    let nearby = Nearby {
        entries: &day,
        ..nothing()
    };
    let strip = |line: &str| {
        quick_add(
            line,
            &at(9, 28, 11, 20),
            nearby,
            &choices(),
            &marked(),
            None,
            &[],
            &keymap,
        )
        .0
        .strip
        .unwrap_or_default()
    };
    assert!(
        strip("Lunch thursday 11:30").contains("Clashes with Standup"),
        "{}",
        strip("Lunch thursday 11:30")
    );
    assert!(
        strip("Lunch thursday 12:30").contains("Free from 12:00 to 15:00"),
        "{}",
        strip("Lunch thursday 12:30")
    );
    let unloaded = quick_add(
        "Lunch 20 oct 12:30",
        &at(9, 28, 11, 20),
        nearby,
        &choices(),
        &marked(),
        None,
        &[],
        &keymap,
    )
    .0
    .strip
    .unwrap_or_default();
    assert!(
        !unloaded.contains("Free") && !unloaded.contains("Clashes"),
        "a day not read says nothing about what is on it: {unloaded}"
    );
}

#[test]
fn an_empty_line_makes_nothing_and_a_line_with_no_time_starts_at_the_next_hour_of_the_day_in_view()
{
    let keymap = postio_core::Keymap::default();
    let (_, made) = quick_add(
        "",
        &at(9, 28, 11, 20),
        nothing(),
        &choices(),
        &marked(),
        None,
        &[],
        &keymap,
    );
    assert!(made.is_none());
    let viewing = Nearby {
        viewing: date(2026, 9, 30),
        ..nothing()
    };
    let (view, made) = quick_add(
        "Call the bank",
        &at(9, 28, 11, 20),
        viewing,
        &choices(),
        &marked(),
        None,
        &[],
        &keymap,
    );
    assert_eq!(row(&view, "When").0, "Wed 30 Sep, 12:00\u{2013}13:00");
    assert_eq!(made.unwrap().0.title, "Call the bank");
}

#[test]
fn its_keys_are_return_tab_and_escape() {
    let keymap = postio_core::Keymap::resolve_on(
        &postio_config::KeyBindings::default(),
        postio_config::paths::Platform::Freedesktop,
    );
    let (view, _) = quick_add(
        "Gym",
        &at(9, 28, 11, 20),
        nothing(),
        &choices(),
        &marked(),
        None,
        &[],
        &keymap,
    );
    let said: Vec<String> = view
        .keys
        .iter()
        .map(|hint| format!("{} {}", hint.key, hint.label))
        .collect();
    assert_eq!(said, ["Return create", "Tab calendar", "Escape cancel"]);
}

fn linux() -> postio_core::Keymap {
    postio_core::Keymap::resolve_on(
        &postio_config::KeyBindings::default(),
        postio_config::paths::Platform::Freedesktop,
    )
}

#[test]
fn a_name_found_in_contacts_is_invited_and_one_that_is_not_says_so() {
    let known = [Invited {
        typed: "ana".to_owned(),
        name: "Ana Ruiz".to_owned(),
        address: "ana@example.net".to_owned(),
    }];
    let (view, made) = quick_add(
        "Lunch with Ana and Bo thursday 12:30",
        &at(9, 28, 11, 20),
        nothing(),
        &choices(),
        &marked(),
        None,
        &known,
        &linux(),
    );
    let invited: Vec<(&str, &str)> = view
        .rows
        .iter()
        .filter(|row| row.label == "Invite")
        .map(|row| (row.value.as_str(), row.from.as_str()))
        .collect();
    assert_eq!(
        invited,
        [
            ("Ana Ruiz \u{b7} ana@example.net", "from Contacts"),
            ("Bo", "not in Contacts: type an address to invite"),
        ]
    );
    assert_eq!(
        row(&view, "Calendar"),
        (
            "Personal".to_owned(),
            "shares example.net with who you invite".to_owned()
        ),
        "D14 reads the address Contacts gave"
    );
    let (fields, _) = made.expect("an event");
    let attendees: Vec<(Option<&str>, &str)> = fields
        .attendees
        .iter()
        .map(|who| (who.name.as_deref(), who.address.as_str()))
        .collect();
    assert_eq!(attendees, [(Some("Ana Ruiz"), "ana@example.net")]);
    let said: Vec<String> = view
        .keys
        .iter()
        .map(|hint| format!("{} {}", hint.key, hint.label))
        .collect();
    assert_eq!(
        said,
        [
            "Return create",
            "ctrl+Return create and invite Ana Ruiz",
            "Tab calendar",
            "Escape cancel"
        ]
    );
}

#[test]
fn an_address_typed_after_with_is_invited_as_typed() {
    let (view, made) = quick_add(
        "Review with quinn@example.com tomorrow 10am",
        &at(9, 28, 11, 20),
        nothing(),
        &choices(),
        &marked(),
        None,
        &[],
        &linux(),
    );
    assert_eq!(row(&view, "Invite").0, "quinn@example.com");
    let (fields, calendar) = made.expect("an event");
    assert_eq!(fields.attendees.len(), 1);
    assert_eq!(fields.attendees[0].address, "quinn@example.com");
    assert_eq!(calendar, CalendarId::new(2), "Work shares example.com");
}

#[test]
fn a_slot_written_by_either_clock_reads_back_as_that_slot() {
    for line in ["30 Sep 2026 14:30 Dentist", "30 Sep 2026 2:30 PM Dentist"] {
        let (view, _) = quick_add(
            line,
            &at(9, 28, 11, 20),
            nothing(),
            &choices(),
            &marked(),
            None,
            &[],
            &linux(),
        );
        assert_eq!(row(&view, "What").0, "Dentist", "{line}");
        assert_eq!(
            row(&view, "When").0,
            "Wed 30 Sep, 14:30\u{2013}15:30",
            "{line}"
        );
    }
}
