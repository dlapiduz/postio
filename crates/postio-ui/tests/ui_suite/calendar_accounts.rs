use postio_model::calendar::{CalendarOffer, OfferKind, TurnOnRefusal};
use postio_model::ids::AccountId;
use postio_ui::calendar::accounts::{OfferField, RowAction, Typed, add_account, refusal};
use postio_ui::calendar::settings::{off_rows, reminder_label};

fn offer(id: i64, address: &str, provider: Option<&str>, kind: OfferKind) -> CalendarOffer {
    CalendarOffer {
        account: AccountId::new(id),
        address: address.to_owned(),
        username: address.to_owned(),
        provider: provider.map(str::to_owned),
        kind,
        password_help: (kind == OfferKind::KnownServer)
            .then(|| "https://account.apple.com/".to_owned()),
        mail_password_serves: true,
        on: false,
    }
}

fn offers() -> Vec<CalendarOffer> {
    vec![
        offer(1, "you@example.com", Some("Gmail"), OfferKind::Google),
        offer(2, "you@example.net", Some("iCloud"), OfferKind::KnownServer),
        offer(3, "you@example.org", None, OfferKind::Discovered),
    ]
}

#[test]
fn each_mail_account_is_a_row_with_its_calendars_and_adding_mail_comes_last() {
    let view = add_account(
        &offers(),
        0,
        &Typed::default(),
        None,
        false,
        postio_core::Keymap::defaults(),
    );

    let titles: Vec<&str> = view.rows.iter().map(|row| row.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "Google \u{b7} you@example.com",
            "iCloud \u{b7} you@example.net",
            "Other CalDAV \u{b7} you@example.org",
            "Add a mail account",
        ]
    );
    assert_eq!(view.rows[0].action, Some(RowAction::Manage));
    assert_eq!(view.rows[3].action, Some(RowAction::AddMailAccount));
    assert!(
        view.fields.is_empty() && view.connect.is_none(),
        "Google's calendars are not built yet, so nothing connects"
    );
    assert!(
        !view.lede.contains("separate"),
        "no calendar-only accounts (O4)"
    );
}

#[test]
fn icloud_asks_for_its_app_password_and_says_where_to_make_one() {
    let typed = Typed {
        password: "abcd".to_owned(),
        ..Typed::default()
    };
    let view = add_account(
        &offers(),
        1,
        &typed,
        None,
        false,
        postio_core::Keymap::defaults(),
    );

    assert_eq!(view.connect.as_deref(), Some("Connect iCloud"));
    let fields: Vec<(OfferField, &str, &str)> = view
        .fields
        .iter()
        .map(|field| (field.field, field.label.as_str(), field.value.as_str()))
        .collect();
    assert_eq!(
        fields,
        [
            (OfferField::Username, "Username", "you@example.net"),
            (OfferField::Password, "App password", "abcd"),
        ]
    );
    let help = view.fields[1].help.as_deref().expect("help");
    assert!(
        help.starts_with("Make one at account.apple.com/."),
        "{help}"
    );
    assert!(help.ends_with("It's kept in the system keyring."), "{help}");
    assert!(view.syncs.is_some());
}

#[test]
fn other_caldav_takes_an_address_and_a_turned_on_account_offers_nothing_to_connect() {
    let view = add_account(
        &offers(),
        2,
        &Typed::default(),
        None,
        false,
        postio_core::Keymap::defaults(),
    );
    assert_eq!(view.fields[0].field, OfferField::Address);
    assert_eq!(
        view.fields[0].placeholder,
        "Found from example.org when left empty"
    );

    let mut on = offers();
    on[1].on = true;
    let view = add_account(
        &on,
        1,
        &Typed::default(),
        None,
        false,
        postio_core::Keymap::defaults(),
    );
    assert!(view.connect.is_none() && view.fields.is_empty());
    assert_eq!(
        view.rows[1].detail,
        "Calendars on, synced with this account"
    );

    let last = add_account(
        &offers(),
        9,
        &Typed::default(),
        None,
        false,
        postio_core::Keymap::defaults(),
    );
    assert_eq!(last.selected, 3);
    assert_eq!(last.connect.as_deref(), Some("Add a mail account"));
}

#[test]
fn a_refusal_says_what_to_do() {
    assert_eq!(
        refusal(&TurnOnRefusal::NoServer, "you@example.org"),
        "Postio found no calendar server for example.org. Enter its address."
    );
    assert!(refusal(&TurnOnRefusal::Password, "you@example.org").contains("refused that password"));
}

#[test]
fn settings_lists_accounts_without_calendars_and_each_calendar_s_default_reminder() {
    let off = off_rows(&offers());
    assert_eq!(
        off.iter().map(|row| row.title.as_str()).collect::<Vec<_>>(),
        ["you@example.net", "you@example.org"],
        "Google waits on its own client"
    );
    assert_eq!(reminder_label(Some(10)), "10 minutes before");
    assert_eq!(reminder_label(None), "No reminder");
}
