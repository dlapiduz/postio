use postio_core::{CommandId, Keymap};
use postio_model::address::EmailAddress;

#[test]
fn a_named_persons_addresses_take_the_users_name_and_nothing_else_does() {
    use postio_ui::reader::header::with_user_names;
    let names = std::collections::HashMap::from([(
        "ada@work.example".to_owned(),
        "Ada Lovelace".to_owned(),
    )]);
    let shown = with_user_names(
        &[
            EmailAddress::new(Some("A. L."), "Ada@Work.example"),
            EmailAddress::new(Some("Ada Lovelace"), "not-ada@example.net"),
        ],
        &names,
    );
    assert_eq!(shown[0].name.as_deref(), Some("Ada Lovelace"));
    assert_eq!(
        shown[0].address, "Ada@Work.example",
        "the address is untouched"
    );
    assert_eq!(
        shown[1].name.as_deref(),
        Some("Ada Lovelace"),
        "a stranger keeps his own header, whatever it claims"
    );
}

#[test]
fn the_header_as_sent_is_offered_only_when_it_differs() {
    use postio_ui::reader::header::as_sent;
    let raw = [EmailAddress::new(Some("A. L."), "ada@work.example")];
    let named = [EmailAddress::new(Some("Ada Lovelace"), "ada@work.example")];
    assert_eq!(
        as_sent(&named, &raw).as_deref(),
        Some("As sent: A. L. <ada@work.example>")
    );
    assert_eq!(as_sent(&raw, &raw), None, "nothing was substituted");
}

#[test]
fn the_three_composing_verbs_act_on_the_latest_message() {
    for verb in [
        ReaderAction::Reply,
        ReaderAction::ReplyAll,
        ReaderAction::Forward,
    ] {
        assert_eq!(verb.scope(), ActionScope::LatestMessage, "{verb:?}");
    }
}

#[test]
fn archive_acts_on_the_whole_conversation() {
    assert_eq!(
        ReaderAction::Archive.scope(),
        ActionScope::WholeConversation
    );
}

#[test]
fn an_action_says_what_it_will_act_on_rather_than_naming_the_verb() {
    assert_eq!(
        ReaderAction::Reply.describe(6),
        "Reply to the latest message"
    );
    assert_eq!(ReaderAction::Archive.describe(6), "Archive all 6 messages");
}

#[test]
fn forward_does_not_read_as_forwarding_to_someone() {
    assert_eq!(
        ReaderAction::Forward.describe(6),
        "Forward the latest message"
    );
    assert_eq!(
        ReaderAction::ReplyAll.describe(6),
        "Reply all to the latest message"
    );
}

#[test]
fn a_two_message_thread_says_both_rather_than_all_two() {
    assert_eq!(ReaderAction::Archive.describe(2), "Archive both messages");
}

#[test]
fn a_lone_message_is_not_described_as_a_conversation() {
    assert_eq!(ReaderAction::Reply.describe(1), "Reply");
    assert_eq!(ReaderAction::Archive.describe(1), "Archive");
}

fn many(count: usize) -> Vec<EmailAddress> {
    (0..count)
        .map(|n| EmailAddress::new(Some(&format!("Person {n}")), format!("p{n}@example.com")))
        .collect()
}

#[test]
fn a_recipient_list_that_fits_is_not_touched() {
    let line = recipient_line(&many(RECIPIENTS_SHOWN));
    assert!(
        !line.contains("other"),
        "a list that fits must not be described as shortened: {line}"
    );
    assert!(line.contains("Person 0"), "{line}");
    assert!(
        line.contains(&format!("Person {}", RECIPIENTS_SHOWN - 1)),
        "{line}"
    );
}

#[test]
fn a_long_recipient_list_says_how_many_it_hid() {
    let line = recipient_line(&many(200));
    assert!(
        line.contains(&format!("{} others", 200 - RECIPIENTS_SHOWN)),
        "the hidden count is the whole point: {line}"
    );
}

#[test]
fn one_hidden_recipient_is_one_other_not_one_others() {
    let line = recipient_line(&many(RECIPIENTS_SHOWN + 1));
    assert!(line.contains("1 other"), "{line}");
    assert!(!line.contains("1 others"), "{line}");
}

#[test]
fn the_full_recipient_list_stays_reachable() {
    let header = MessageHeader::of(
        &many(1),
        &many(200),
        &[],
        Some("Subject"),
        jiff::civil::datetime(2026, 8, 12, 14, 32, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .unwrap()
            .timestamp(),
        jiff::ZonedDateTime::now(),
    );
    let full = header.to.as_deref().expect("a To line");
    assert!(full.contains("p199@example.com"), "the last recipient went");
    assert!(
        header
            .to_line()
            .expect("a rendered To line")
            .contains("others"),
        "what is drawn is the shortened form"
    );
}

use postio_ui::reader::header::*;

fn addr(name: Option<&str>, address: &str) -> EmailAddress {
    EmailAddress::new(name, address)
}

#[test]
fn a_named_address_shows_both_the_name_and_the_address() {
    let a = addr(Some("Ada Lovelace"), "ada@example.com");
    assert_eq!(address_line(&a), "Ada Lovelace <ada@example.com>");
}

#[test]
fn an_unnamed_address_shows_just_the_address() {
    let a = addr(None, "ada@example.com");
    assert_eq!(address_line(&a), "ada@example.com");
}

#[test]
fn a_blank_display_name_is_treated_as_absent() {
    let a = addr(Some("   "), "ada@example.com");
    assert_eq!(address_line(&a), "ada@example.com");
}

#[test]
fn several_addresses_join_with_a_comma() {
    let list = [
        addr(Some("Ada"), "ada@example.com"),
        addr(None, "bob@example.com"),
    ];
    assert_eq!(
        address_list(&list),
        "Ada <ada@example.com>, bob@example.com"
    );
}

#[test]
fn a_missing_subject_says_so_rather_than_showing_nothing() {
    assert_eq!(subject_text(None), NO_SUBJECT);
    assert_eq!(subject_text(Some("   ")), NO_SUBJECT);
}

#[test]
fn a_real_subject_passes_through_verbatim() {
    assert_eq!(subject_text(Some("Dinner Friday?")), "Dinner Friday?");
}

#[test]
fn the_date_line_is_always_absolute() {
    // Built in the local zone: fixing both ends in UTC passes in only one timezone.
    let local = |y, m, d, h, min| {
        jiff::civil::datetime(y as i16, m as i8, d as i8, h as i8, min as i8, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::system())
            .unwrap()
    };
    let now = local(2026, 8, 26, 9, 0);
    let at = local(2026, 8, 12, 14, 32).timestamp();

    assert_eq!(absolute_date(at, now), "Wed, 12 Aug 2026 at 14:32");
}

#[test]
fn a_whole_envelope_renders_every_line_a_reader_asks_for() {
    let local = |y, m, d, h, min| {
        jiff::civil::datetime(y as i16, m as i8, d as i8, h as i8, min as i8, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::system())
            .unwrap()
    };
    let header = MessageHeader::of(
        &[addr(Some("Ada Lovelace"), "ada@example.com")],
        &[addr(None, "bob@example.com")],
        &[
            addr(Some("Grace"), "grace@example.com"),
            addr(None, "carol@example.com"),
        ],
        Some("Dinner Friday?"),
        local(2026, 8, 12, 14, 32).timestamp(),
        local(2026, 8, 26, 9, 0),
    );

    assert_eq!(header.subject, "Dinner Friday?");
    assert_eq!(header.from, "Ada Lovelace <ada@example.com>");
    assert_eq!(header.to_line().as_deref(), Some("bob@example.com"));
    assert_eq!(header.cc_toggle_label().as_deref(), Some("Cc (2)"));
    assert_eq!(
        header.cc.as_deref(),
        Some("Grace <grace@example.com>, carol@example.com")
    );
    assert_eq!(header.date, "Wed, 12 Aug 2026 at 14:32");
}

#[test]
fn a_message_with_no_recipients_offers_neither_line() {
    let header = MessageHeader::of(
        &[addr(None, "ada@example.com")],
        &[],
        &[],
        None,
        jiff::Timestamp::now(),
        jiff::ZonedDateTime::now(),
    );
    assert_eq!(header.to_line(), None);
    assert_eq!(header.cc_toggle_label(), None);
    assert_eq!(header.cc, None);
    assert_eq!(header.subject, NO_SUBJECT);
}

#[test]
fn the_four_verbs_are_reply_reply_all_forward_and_archive_in_that_order() {
    let keymap = Keymap::resolve(&Default::default());
    assert_eq!(
        actions(&keymap),
        vec![
            (ReaderAction::Reply, Some("r".to_string())),
            (ReaderAction::ReplyAll, Some("a".to_string())),
            (ReaderAction::Forward, Some("f".to_string())),
            (ReaderAction::Archive, Some("e".to_string())),
        ]
    );
}

#[test]
fn a_rebind_reaches_the_buttons_hint() {
    let mut overrides = postio_config::KeyBindings::default();
    overrides.set("reply", "w");
    let keymap = Keymap::resolve(&overrides);
    let keys: Vec<_> = actions(&keymap).into_iter().map(|(_, key)| key).collect();
    assert_eq!(keys[0], Some("w".to_string()));
    assert_eq!(keys[1], Some("a".to_string()), "only Reply was rebound");
}

#[test]
fn a_key_lost_to_another_command_is_never_shown_as_still_working() {
    // Archive loses `e` to undo; its alternate shows, never `e`.
    let mut overrides = postio_config::KeyBindings::default();
    overrides.set("undo", "e");
    let keymap = Keymap::resolve(&overrides);
    let keys: Vec<_> = actions(&keymap).into_iter().map(|(_, key)| key).collect();

    assert_ne!(keys[3].as_deref(), Some("e"), "still teaching undo's key");
    assert_eq!(
        keys[3].as_deref(),
        keymap.binding(CommandId::Archive),
        "the hint is whatever the keymap says, or nothing"
    );
}

#[test]
fn a_verb_with_no_binding_left_shows_no_hint_at_all() {
    let mut overrides = postio_config::KeyBindings::default();
    overrides.set("undo", "e");
    overrides.set("flag", "mod+shift+a");
    let keymap = Keymap::resolve(&overrides);
    let keys: Vec<_> = actions(&keymap).into_iter().map(|(_, key)| key).collect();
    assert_eq!(keys[3], None);
}

#[test]
fn exactly_one_verb_is_the_primary_and_it_is_reply() {
    let primary: Vec<_> = ReaderAction::ALL
        .iter()
        .filter(|action| action.primary())
        .collect();
    assert_eq!(primary, vec![&ReaderAction::Reply]);
}

mod outgoing_tests {
    use postio_model::DraftState;
    use postio_ui::reader::header::*;

    #[test]
    fn a_message_on_its_way_is_never_offered_an_unsubscribe() {
        // #1525: an outgoing message's list id falls back to the user's own domain.
        for state in [
            DraftState::Queued,
            DraftState::Sending,
            DraftState::Failed,
            DraftState::Unconfirmed,
            DraftState::Editing,
        ] {
            assert!(
                !ReaderAction::unsubscribable(Some(state)),
                "{state:?} offers to unsubscribe from the user's own domain"
            );
        }
    }

    #[test]
    fn ordinary_mail_is_untouched() {
        assert!(ReaderAction::unsubscribable(None));
        assert!(ReaderAction::unsubscribable(Some(DraftState::Sent)));
    }
}
