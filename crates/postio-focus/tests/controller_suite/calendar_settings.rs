use crate::search_support::asks;
use postio_config::paths::Platform;
use postio_focus::{Effect, FocusController, Input, Intent, NoRows, Policy, Reply, Request};
use postio_model::calendar::{CalendarAccount, CalendarChoice, CalendarSetting, CalendarSettings};
use postio_model::ids::{AccountId, CalendarId};
use postio_ui::calendar::settings::{CalendarsView, Control, HTTPS_ONLY};

fn controller() -> FocusController {
    let mut focus = FocusController::new(Policy::for_platform(Platform::Freedesktop));
    let _ = focus.handle(Input::Keymap(postio_core::Keymap::resolve_on(
        &postio_config::KeyBindings::default(),
        Platform::Freedesktop,
    )));
    focus
}

fn drawn(effects: &[Effect]) -> Option<CalendarsView> {
    effects.iter().rev().find_map(|effect| match effect {
        Effect::Show(Intent::CalendarSettings(view)) => Some((**view).clone()),
        _ => None,
    })
}

fn settings(on: bool) -> CalendarSettings {
    CalendarSettings {
        local: CalendarChoice {
            id: CalendarId::new(1),
            name: "On this computer".to_owned(),
            shown: true,
            minutes_before: None,
            error: None,
        },
        accounts: vec![CalendarAccount {
            account: AccountId::new(7),
            address: "ada@example.com".to_owned(),
            on,
            typed: None,
            preset_address: false,
            waits_for_browser_sign_in: false,
            calendars: Vec::new(),
        }],
    }
}

fn answer(focus: &mut FocusController, effects: &[Effect], with: CalendarSettings) -> Effect {
    let [(ticket, _)] = asks(effects)[..] else {
        panic!("one ask: {effects:?}");
    };
    let effects = focus.handle_on(
        Input::Reply(ticket, Reply::CalendarSettings(Ok(with))),
        &NoRows,
    );
    Effect::Show(Intent::CalendarSettings(Box::new(
        drawn(&effects).expect("drawn from the answer"),
    )))
}

#[test]
fn the_pane_asks_on_opening_and_each_control_asks_for_its_own_change() {
    let mut focus = controller();
    let effects = focus.handle_on(Input::CalendarSettingsOpened, &NoRows);
    assert!(
        matches!(asks(&effects)[..], [(_, Request::CalendarSettings)]),
        "{effects:?}"
    );
    answer(&mut focus, &effects, settings(false));

    let cases = [
        (
            Input::CalendarSetting(Control::Account(AccountId::new(7))),
            CalendarSetting::TurnOn {
                account: AccountId::new(7),
                typed: None,
            },
        ),
        (
            Input::CalendarSetting(Control::Address {
                account: AccountId::new(7),
                text: " https://dav.example.com/ ".to_owned(),
            }),
            CalendarSetting::TurnOn {
                account: AccountId::new(7),
                typed: Some("https://dav.example.com/".to_owned()),
            },
        ),
        (
            Input::CalendarSetting(Control::Shown(CalendarId::new(1))),
            CalendarSetting::Show {
                calendar: CalendarId::new(1),
                shown: false,
            },
        ),
        (
            Input::CalendarSetting(Control::Reminder {
                calendar: CalendarId::new(1),
                minutes: Some(10),
            }),
            CalendarSetting::Remind {
                calendar: CalendarId::new(1),
                minutes: Some(10),
            },
        ),
    ];
    for (input, wanted) in cases {
        let effects = focus.handle_on(input.clone(), &NoRows);
        let [(_, Request::SetCalendar(asked))] = &asks(&effects)[..] else {
            panic!("{input:?} asks the host: {effects:?}");
        };
        assert_eq!(*asked, wanted, "{input:?}");
        answer(&mut focus, &effects, settings(false));
    }

    let effects = focus.handle_on(
        Input::CalendarSetting(Control::Account(AccountId::new(7))),
        &NoRows,
    );
    answer(&mut focus, &effects, settings(true));
    let effects = focus.handle_on(
        Input::CalendarSetting(Control::Account(AccountId::new(7))),
        &NoRows,
    );
    assert!(
        matches!(
            &asks(&effects)[..],
            [(_, Request::SetCalendar(CalendarSetting::TurnOff(account)))] if *account == AccountId::new(7)
        ),
        "a switch that is on turns off: {effects:?}"
    );
}

#[test]
fn an_address_that_is_not_https_is_refused_without_asking_the_host() {
    let mut focus = controller();
    let effects = focus.handle_on(Input::CalendarSettingsOpened, &NoRows);
    answer(&mut focus, &effects, settings(false));

    let effects = focus.handle_on(
        Input::CalendarSetting(Control::Address {
            account: AccountId::new(7),
            text: "http://dav.example.com/".to_owned(),
        }),
        &NoRows,
    );

    assert!(asks(&effects).is_empty(), "{effects:?}");
    assert_eq!(
        drawn(&effects).and_then(|view| view.error),
        Some(HTTPS_ONLY.to_owned())
    );
}
