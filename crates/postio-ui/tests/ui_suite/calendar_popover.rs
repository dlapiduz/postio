use postio_config::paths::Platform;
use postio_model::calendar::Calendar;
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
    let drawn = popover(&calendars(), &addresses(), &keymap);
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
