use postio_model::calendar::{CalendarAccount, CalendarChoice, CalendarSettings};
use postio_model::ids::{AccountId, CalendarId};
use postio_ui::calendar::settings::{
    HTTPS_ONLY, REMINDERS, address, calendars, next_reminder, reminder_label,
};

fn choice(id: u64, name: &str) -> CalendarChoice {
    CalendarChoice {
        id: CalendarId::new(id as i64),
        name: name.to_owned(),
        shown: true,
        minutes_before: None,
        error: None,
    }
}

fn account(address: &str) -> CalendarAccount {
    CalendarAccount {
        account: AccountId::new(1),
        address: address.to_owned(),
        on: false,
        typed: None,
        preset_address: false,
        waits_for_browser_sign_in: false,
        calendars: Vec::new(),
    }
}

#[test]
fn an_account_with_no_preset_offers_an_address_and_says_it_needs_one() {
    let settings = CalendarSettings {
        local: choice(1, "On this computer"),
        accounts: vec![
            account("ada@example.com"),
            CalendarAccount {
                preset_address: true,
                on: true,
                calendars: vec![CalendarChoice {
                    error: Some("forbidden".to_owned()),
                    ..choice(2, "Work")
                }],
                ..account("ines@example.com")
            },
            CalendarAccount {
                waits_for_browser_sign_in: true,
                ..account("lena@example.com")
            },
        ],
    };

    let view = calendars(&settings, None);

    let [local, typed, preset, browser] = view.groups.as_slice() else {
        panic!("{view:?}");
    };
    assert_eq!(local.title, "On this computer");
    assert!(local.switch.is_none(), "On this computer is always there");
    assert_eq!(local.calendars[0].reminder, "No reminder");
    assert_eq!(
        typed.address.as_ref().map(|field| field.label.as_str()),
        Some("Enter a calendar address")
    );
    assert_eq!(
        typed.status,
        "Off. Enter this account's calendar address to sync it"
    );
    assert!(preset.address.is_none(), "the preset table knows it");
    assert_eq!(preset.status, "On");
    assert_eq!(
        preset.calendars[0].error.as_deref(),
        Some("The server refused this calendar's password")
    );
    assert!(
        browser
            .switch
            .as_ref()
            .is_some_and(|switch| !switch.enabled),
        "{browser:?}"
    );
    assert!(view.reminders_note.contains("only while Postio is running"));
}

#[test]
fn a_calendar_address_is_https_and_the_reminders_cycle() {
    assert_eq!(
        address("  https://dav.example.com/  "),
        Ok("https://dav.example.com/".to_owned())
    );
    assert_eq!(address("http://dav.example.com/"), Err(HTTPS_ONLY));
    assert_eq!(address("https://"), Err(HTTPS_ONLY));
    assert_eq!(reminder_label(Some(10)), "10 minutes before");
    assert_eq!(reminder_label(Some(60)), "1 hour before");
    assert_eq!(next_reminder(None), Some(0));
    assert_eq!(next_reminder(REMINDERS[REMINDERS.len() - 1]), None);
    assert_eq!(
        next_reminder(Some(7)),
        None,
        "an unoffered value starts over"
    );
}
