use postio_config::paths::Platform;
use postio_model::calendar::{Calendar, CalendarDefault};
use postio_model::ids::{AccountId, CalendarId};
use postio_ui::calendar::popover::{label, order, popover};

fn calendar(id: i64, account: Option<i64>, name: &str, shown: bool) -> Calendar {
    Calendar {
        id: CalendarId::new(id),
        account: account.map(AccountId::new),
        href: None,
        name: name.to_owned(),
        colour: Some("#3d6fb0".to_owned()),
        writable: id != 4,
        shown,
        schedules: false,
        default_alarm_minutes: None,
        default_for: None,
    }
}

type KeyNameShown = (Option<String>, String, bool);

fn calendars() -> Vec<Calendar> {
    vec![
        calendar(2, Some(1), "Work", true),
        calendar(1, None, "On this computer", true),
        calendar(3, Some(1), "Team", false),
        calendar(4, Some(2), "Holidays", true),
    ]
}

fn addresses() -> Vec<(AccountId, String)> {
    vec![
        (AccountId::new(1), "ada@example.com".to_owned()),
        (AccountId::new(2), "ada@example.net".to_owned()),
    ]
}

#[test]
fn the_bar_says_how_many_are_shown() {
    assert_eq!(label(&calendars()), "Calendars 3 of 4");
}

#[test]
fn calendars_are_grouped_by_account_and_numbered_in_the_order_shown() {
    let keymap = postio_core::Keymap::resolve_on(
        &postio_config::KeyBindings::default(),
        Platform::Freedesktop,
    );
    let drawn = popover(&calendars(), &addresses(), (9, 18), &keymap);
    let said: Vec<(String, Vec<KeyNameShown>)> = drawn
        .groups
        .iter()
        .map(|group| {
            (
                group.heading.clone(),
                group
                    .rows
                    .iter()
                    .map(|row| (row.key.clone(), row.name.clone(), row.shown))
                    .collect(),
            )
        })
        .collect();
    assert_eq!(
        said,
        [
            (
                "On this computer".to_owned(),
                vec![(Some("1".to_owned()), "On this computer".to_owned(), true)]
            ),
            (
                "ada@example.com".to_owned(),
                vec![
                    (Some("2".to_owned()), "Work".to_owned(), true),
                    (Some("3".to_owned()), "Team".to_owned(), false),
                ]
            ),
            (
                "ada@example.net".to_owned(),
                vec![(Some("4".to_owned()), "Holidays".to_owned(), true)]
            ),
        ]
    );
    assert_eq!(drawn.groups[2].rows[0].note, "read-only");
    assert_eq!(
        order(&calendars(), &addresses()),
        [1, 2, 3, 4].map(CalendarId::new)
    );
    let keys: Vec<String> = drawn
        .keys
        .iter()
        .map(|hint| format!("{} {}", hint.key, hint.label))
        .collect();
    assert_eq!(keys, ["1-9 show or hide", "0 show all", "Escape close"]);
}

fn with_defaults() -> Vec<Calendar> {
    let mut list = calendars();
    list[0].default_for = Some(CalendarDefault::WorkHours);
    list[1].default_for = Some(CalendarDefault::OutsideWorkHours);
    list
}

#[test]
fn each_row_says_which_default_it_is_or_that_it_is_read_only() {
    let keymap = postio_core::Keymap::resolve_on(
        &postio_config::KeyBindings::default(),
        Platform::Freedesktop,
    );
    let drawn = popover(&with_defaults(), &addresses(), (9, 18), &keymap);
    let notes: Vec<(String, String)> = drawn
        .groups
        .iter()
        .flat_map(|group| &group.rows)
        .map(|row| (row.name.clone(), row.note.clone()))
        .collect();
    assert_eq!(
        notes,
        [
            ("On this computer", "default outside work hours"),
            ("Work", "default 9:00\u{2013}18:00 on weekdays"),
            ("Team", ""),
            ("Holidays", "read-only"),
        ]
        .map(|(name, note)| (name.to_owned(), note.to_owned()))
    );
}

#[test]
fn work_hours_are_two_whole_hours_however_they_are_joined() {
    use postio_ui::calendar::settings::{read_work_hours, work_hours_text};
    for (typed, hours) in [
        ("9-18", (9, 18)),
        ("8 to 17", (8, 17)),
        ("7:00\u{2013}15:00", (7, 15)),
        (" 10 - 16 ", (10, 16)),
        ("0-24", (0, 24)),
    ] {
        assert_eq!(read_work_hours(typed), Ok(hours), "{typed}");
    }
    for typed in ["", "18-9", "9", "9-25", "nine to five", "9:30-17", "9-9"] {
        assert_eq!(
            read_work_hours(typed),
            Err(format!(
                "Postio reads work hours as two whole hours, like 9-18, not \u{201c}{typed}\u{201d}"
            )),
            "{typed}"
        );
    }
    assert_eq!(work_hours_text((9, 18)), "9-18");
}

#[test]
fn the_settings_pane_offers_a_default_only_on_a_calendar_that_takes_events() {
    let drawn = postio_ui::calendar::settings::settings(
        &with_defaults(),
        &addresses(),
        Vec::new(),
        Vec::new(),
        (9, 18),
    );
    let rows: Vec<_> = drawn.groups.iter().flat_map(|group| &group.rows).collect();
    let work = rows.iter().find(|row| row.name == "Work").expect("Work");
    assert_eq!(work.default_for, Some(CalendarDefault::WorkHours));
    assert_eq!(
        work.choices
            .iter()
            .map(|(_, label)| label.as_str())
            .collect::<Vec<_>>(),
        [
            "Not chosen for a time",
            "New events 9:00\u{2013}18:00 on weekdays",
            "New events outside work hours"
        ]
    );
    let holidays = rows
        .iter()
        .find(|row| row.name == "Holidays")
        .expect("Holidays");
    assert!(
        holidays.choices.is_empty(),
        "a read-only calendar takes no new events"
    );
    assert_eq!(holidays.note, "read-only");
    assert_eq!(
        drawn
            .groups
            .iter()
            .map(|group| group.heading.as_str())
            .collect::<Vec<_>>(),
        ["", "ada@example.com", "ada@example.net"],
        "the row already says On this computer, so its group needs no heading"
    );
}

#[test]
fn quick_add_reads_its_marks_from_the_calendars() {
    let marks = postio_ui::calendar::quick_add::Marks::of(&with_defaults(), (9, 18));
    assert_eq!(marks.work, Some(CalendarId::new(2)));
    assert_eq!(marks.outside, Some(CalendarId::new(1)));
}
