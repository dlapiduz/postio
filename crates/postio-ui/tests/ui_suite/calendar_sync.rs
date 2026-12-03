use postio_model::calendar::{CalendarSync, QueuedChange, QueuedKind, SyncTrouble, TroubleKind};
use postio_model::ids::AccountId;
use postio_ui::calendar::settings::{
    SyncAction, SyncRow, SyncState, sync_rows, trouble_line, turn_off_question,
};

fn zoned(hour: i8, minute: i8) -> jiff::ZonedDateTime {
    jiff::civil::date(2026, 9, 28)
        .at(hour, minute, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .unwrap()
}

fn addresses() -> Vec<(AccountId, String)> {
    vec![
        (AccountId::new(1), "you@example.com".to_owned()),
        (AccountId::new(2), "you@example.net".to_owned()),
    ]
}

fn healthy() -> CalendarSync {
    CalendarSync {
        account: AccountId::new(1),
        synced_at: Some(zoned(11, 18).timestamp()),
        trouble: None,
        queued: Vec::new(),
    }
}

fn broken() -> CalendarSync {
    CalendarSync {
        account: AccountId::new(2),
        synced_at: Some(zoned(8, 40).timestamp()),
        trouble: Some(SyncTrouble {
            kind: TroubleKind::Password,
            since: zoned(9, 2).timestamp(),
        }),
        queued: vec![
            QueuedChange {
                title: Some("Lunch with Ana".to_owned()),
                kind: QueuedKind::New,
            },
            QueuedChange {
                title: Some("Dentist".to_owned()),
                kind: QueuedKind::Changed,
            },
            QueuedChange {
                title: None,
                kind: QueuedKind::Removed,
            },
        ],
    }
}

#[test]
fn a_healthy_account_says_when_it_synced_and_offers_sync_now() {
    let rows = sync_rows(&[healthy()], &addresses(), &zoned(11, 20));

    assert_eq!(
        rows,
        vec![SyncRow {
            account: AccountId::new(1),
            title: "you@example.com".to_owned(),
            detail: String::new(),
            said: "synced 11:18".to_owned(),
            state: SyncState::Healthy,
            action: Some(SyncAction::SyncNow),
            changes: Vec::new(),
        }]
    );
}

#[test]
fn a_broken_account_names_its_reason_and_fix_and_its_waiting_changes_follow() {
    let rows = sync_rows(&[healthy(), broken()], &addresses(), &zoned(11, 20));

    let broken = &rows[1];
    assert_eq!(broken.title, "you@example.net");
    assert_eq!(broken.state, SyncState::Broken);
    assert_eq!(
        broken.detail,
        "The password stopped working. This happens when it is changed or an app password is \
         revoked. Nothing is lost."
    );
    assert_eq!(broken.said, "since 09:02");
    assert_eq!(broken.action, Some(SyncAction::UpdatePassword));

    let waiting = &rows[2];
    assert_eq!(waiting.account, AccountId::new(2));
    assert_eq!(waiting.state, SyncState::Waiting);
    assert_eq!(waiting.title, "Waiting to sync: 3 changes");
    assert_eq!(
        waiting.detail,
        "Lunch with Ana (new) \u{b7} Dentist (changed) \u{b7} an event (removed)"
    );
    assert_eq!(waiting.said, "you@example.net");
    assert_eq!(waiting.action, Some(SyncAction::Show));
    assert_eq!(
        waiting.changes,
        [
            "Lunch with Ana (new)",
            "Dentist (changed)",
            "an event (removed)"
        ]
    );
}

#[test]
fn an_unreachable_server_waits_without_alarm_and_a_day_old_sync_says_its_day() {
    let unreachable = CalendarSync {
        trouble: Some(SyncTrouble {
            kind: TroubleKind::Unreachable,
            since: zoned(9, 2).timestamp(),
        }),
        synced_at: Some(zoned(9, 0).timestamp() - jiff::SignedDuration::from_hours(24)),
        ..healthy()
    };

    let rows = sync_rows(
        std::slice::from_ref(&unreachable),
        &addresses(),
        &zoned(11, 20),
    );
    assert_eq!(rows[0].state, SyncState::Unreached);
    assert_eq!(
        rows[0].detail,
        "Postio can't reach the server. Changes wait here until it can."
    );
    assert_eq!(rows[0].said, "synced 27 Sep 09:00");
    assert_eq!(rows[0].action, Some(SyncAction::SyncNow));
    assert_eq!(
        trouble_line(&[unreachable], &addresses()),
        None,
        "a server that can't be reached is not broken"
    );
}

#[test]
fn the_toolbar_names_a_broken_account_until_it_is_fixed() {
    assert_eq!(
        trouble_line(&[healthy(), broken()], &addresses()).as_deref(),
        Some("you@example.net needs a new password")
    );
    assert_eq!(trouble_line(&[healthy()], &addresses()), None);
}

#[test]
fn an_account_never_synced_says_so() {
    let fresh = CalendarSync {
        synced_at: None,
        ..healthy()
    };
    assert_eq!(
        sync_rows(&[fresh], &addresses(), &zoned(11, 20))[0].said,
        "not synced yet"
    );
}

#[test]
fn turning_off_asks_first_and_counts_the_changes_it_would_lose() {
    let rows = sync_rows(&[healthy(), broken()], &addresses(), &zoned(11, 20));
    let (heading, body) = turn_off_question(&rows, AccountId::new(1)).expect("an account row asks");
    assert_eq!(heading, "Turn off calendars for you@example.com?");
    assert_eq!(
        body,
        "Its calendars leave this computer. They stay on the server, and Turn on brings them back."
    );
    let (_, losing) = turn_off_question(&rows, AccountId::new(2)).expect("asks");
    assert!(
        losing.ends_with(" 3 changes not yet synced are lost."),
        "{losing}"
    );
    assert_eq!(turn_off_question(&rows, AccountId::new(9)), None);
}
