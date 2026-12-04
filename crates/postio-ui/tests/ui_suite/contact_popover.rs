use postio_core::Keymap;
use postio_model::{
    Contact, ContactArrival, ContactId, ContactKind, ContactStats, OpenItem, OpenSide,
};

use postio_model::{AddressId, ContactAddress, EmailAddress, MessageId};

use postio_ui::contact_popover::*;

fn now() -> jiff::ZonedDateTime {
    jiff::civil::datetime(2026, 9, 26, 16, 5, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .unwrap()
}

fn ada() -> Contact {
    let address = ContactAddress::new(
        AddressId::new(1),
        EmailAddress::new(Some("Ada Moreno"), "ada@example.org"),
    );
    let mut person = Contact::new(address);
    person.id = ContactId::new(7);
    person.title = Some("Finance lead".into());
    person.organization = Some("Northwind Partners".into());
    person
}

fn stats() -> ContactStats {
    ContactStats {
        messages: 431,
        from_you: 88,
        opened: 400,
        last: Some(now().timestamp()),
        months: Vec::new(),
        recent: Vec::new(),
    }
}

fn keymap() -> Keymap {
    Keymap::resolve_on(
        &postio_config::KeyBindings::default(),
        postio_config::paths::Platform::Apple,
    )
}

#[test]
fn initials_are_the_first_and_last_words_first_letters() {
    assert_eq!(initials("Ada Moreno"), "AM");
    assert_eq!(initials("ada maria moreno"), "AM");
    assert_eq!(initials("Cher"), "C");
    assert_eq!(initials("ada.moreno@example.org"), "AM");
    assert_eq!(initials("  "), "?");
    assert_eq!(initials("Émile Zola"), "ÉZ");
}

#[test]
fn a_person_is_a_circle_and_a_robot_is_a_glyph_in_a_rounded_square() {
    let person = avatar(ContactId::new(7), "Ada Moreno", ContactKind::Person);
    assert_eq!((person.text.as_str(), person.round), ("AM", true));
    for (kind, glyph) in [
        (ContactKind::List, "≡"),
        (ContactKind::Newsletter, "✉"),
        (ContactKind::Automated, "⚙"),
    ] {
        let sender = avatar(ContactId::new(7), "Field Notes", kind);
        assert_eq!((sender.text.as_str(), sender.round), (glyph, false));
    }
    assert_eq!(
        avatar(ContactId::new(7), "Acme", ContactKind::Company).text,
        "A"
    );
}

#[test]
fn a_colour_belongs_to_the_person_and_never_changes() {
    let one = avatar(ContactId::new(7), "Ada Moreno", ContactKind::Person);
    let again = avatar(ContactId::new(7), "Ada Moreno", ContactKind::Person);
    assert_eq!(one.rgb, again.rgb);
    assert!(PALETTE.contains(&one.rgb));
    let colours: std::collections::HashSet<u32> = (1..=8)
        .map(|id| avatar(ContactId::new(id), "x", ContactKind::Person).rgb)
        .collect();
    assert_eq!(colours.len(), PALETTE.len(), "eight people, eight colours");
}

#[test]
fn the_popover_says_who_what_and_how_much() {
    let open = [
        OpenItem {
            side: OpenSide::WaitingOnYou,
            text: "Approve the Q3 numbers by Friday".into(),
            message: MessageId::new(1),
        },
        OpenItem {
            side: OpenSide::WaitingOnThem,
            text: "Q4 headcount numbers".into(),
            message: MessageId::new(2),
        },
        OpenItem {
            side: OpenSide::WaitingOnYou,
            text: "a third never shows".into(),
            message: MessageId::new(3),
        },
    ];
    let person = ada();
    let stats = stats();
    let popover = view(
        &Facts {
            person: &person,
            address: "ada@example.org",
            stats: &stats,
            open: &open,
            arrival: None,
            default_arrival: ContactArrival::Inbox,
            introduction: None,
            card: false,
        },
        &keymap(),
        now(),
    );
    assert_eq!(popover.name, "Ada Moreno");
    assert_eq!(popover.subline, "ada@example.org");
    let shouted = view(
        &Facts {
            person: &person,
            address: "ADA@Example.ORG",
            stats: &stats,
            open: &[],
            arrival: None,
            default_arrival: ContactArrival::Inbox,
            introduction: None,
            card: false,
        },
        &keymap(),
        now(),
    );
    assert_eq!(shouted.subline, "ada@example.org", "as the store spells it");
    assert_eq!(popover.role, "Finance lead, Northwind Partners");
    let tiles: Vec<_> = popover
        .tiles
        .iter()
        .map(|tile| (tile.value.as_str(), tile.caption.as_str()))
        .collect();
    assert_eq!(
        tiles,
        [("431", "messages"), ("—", "replies in"), ("today", "last")]
    );
    let lines: Vec<_> = popover
        .open
        .iter()
        .map(|line| (line.label.as_str(), line.text.as_str(), line.yours))
        .collect();
    assert_eq!(
        lines,
        [
            ("Waiting on you", "Approve the Q3 numbers by Friday", true),
            ("Waiting on Ada", "Q4 headcount numbers", false),
        ]
    );
    assert_eq!(popover.arrival_title, "Mail from Ada arrives in");
}

#[test]
fn a_sender_not_yet_saved_is_introduced_by_how_they_reached_you_and_their_signature() {
    let mut person = ada();
    person.saved_at = None;
    let stats = ContactStats {
        messages: 1,
        ..stats()
    };
    let introduction = postio_model::Introduction {
        details: postio_model::SignatureDetails {
            name: None,
            title: Some("Partnerships".into()),
            company: Some("Harbor Data Co.".into()),
            phones: vec!["+1 555 0142".into()],
            websites: vec!["harbordata.example".into()],
        },
        last_at: Some(now().timestamp()),
        with: vec!["Ben Adeyemi".into()],
    };
    let popover = view(
        &Facts {
            person: &person,
            address: "ada@example.org",
            stats: &stats,
            open: &[],
            arrival: None,
            default_arrival: ContactArrival::Inbox,
            card: true,
            introduction: Some(&introduction),
        },
        &keymap(),
        now(),
    );
    let intro = popover.intro.expect("an introduction");
    assert_eq!(intro.sent, "Sent 1 message \u{b7} today 16:05");
    assert_eq!(
        intro.status,
        "Not saved yet. First email today; Ben Adeyemi is on copy."
    );
    assert_eq!(
        intro.signature_title.as_deref(),
        Some("From their signature")
    );
    assert_eq!(
        intro.signature_lines,
        [
            "Partnerships \u{b7} Harbor Data Co.",
            "+1 555 0142 \u{b7} harbordata.example"
        ]
    );
    assert_eq!(
        intro.signature_foot.as_deref(),
        Some("Read on this Mac. Added only if you save.")
    );
    let actions: Vec<(&str, Option<&str>)> = popover
        .actions
        .iter()
        .map(|a| (a.label.as_str(), a.key.as_deref()))
        .collect();
    assert_eq!(
        actions,
        [
            ("Add contact", Some("cmd+Return")),
            ("Not now", Some("Escape")),
            ("Ignore sender", Some("cmd+BackSpace"))
        ]
    );
    assert!(popover.actions[0].primary);
}

#[test]
fn a_signature_that_said_nothing_leaves_the_card_out() {
    let introduction = postio_model::Introduction {
        details: postio_model::SignatureDetails::default(),
        last_at: None,
        with: Vec::new(),
    };
    let stats = ContactStats {
        messages: 3,
        ..stats()
    };
    let intro = intro_view(&introduction, &stats, &keymap(), now());
    assert_eq!(intro.signature_title, None);
    assert!(intro.signature_lines.is_empty() && intro.signature_foot.is_none());
    assert_eq!(intro.status, "Not saved yet. 3 emails so far.");
}

#[test]
fn the_arrival_control_shows_the_one_in_force_and_inbox_for_none() {
    let person = ada();
    let stats = stats();
    let on = |arrival| {
        let facts = Facts {
            person: &person,
            address: "ada@example.org",
            stats: &stats,
            open: &[],
            arrival,
            default_arrival: ContactArrival::Inbox,
            introduction: None,
            card: false,
        };
        view(&facts, &keymap(), now())
            .arrival
            .iter()
            .filter(|option| option.on)
            .map(|option| option.label.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(on(None), ["Inbox"]);
    assert_eq!(on(Some(ContactArrival::Digest)), ["Digest"]);
    assert_eq!(on(Some(ContactArrival::Filtered)), ["Filtered out"]);
    assert_eq!(on(Some(ContactArrival::Blocked)), ["Blocked"]);
}

#[test]
fn with_no_rule_it_shows_where_the_default_rules_put_their_mail() {
    let person = ada();
    let stats = stats();
    let on = |arrival, default_arrival| {
        view(
            &Facts {
                person: &person,
                address: "ada@example.org",
                stats: &stats,
                open: &[],
                arrival,
                default_arrival,
                introduction: None,
                card: false,
            },
            &keymap(),
            now(),
        )
        .arrival
        .iter()
        .filter(|option| option.on)
        .map(|option| option.label.clone())
        .collect::<Vec<_>>()
    };
    assert_eq!(on(None, ContactArrival::Filtered), ["Filtered out"]);
    assert_eq!(on(None, ContactArrival::Digest), ["Digest"]);
    assert_eq!(
        on(Some(ContactArrival::Inbox), ContactArrival::Filtered),
        ["Inbox"],
        "a rule of theirs outranks the default"
    );
}

#[test]
fn the_arrival_controls_own_keys_are_drawn_with_it() {
    let person = ada();
    let stats = stats();
    let popover = view(
        &Facts {
            person: &person,
            address: "ada@example.org",
            stats: &stats,
            open: &[],
            arrival: None,
            default_arrival: ContactArrival::Inbox,
            introduction: None,
            card: false,
        },
        &keymap(),
        now(),
    );
    let hints: Vec<_> = popover
        .hints
        .iter()
        .map(|hint| (hint.key.as_str(), hint.label.as_str()))
        .collect();
    assert_eq!(hints, [("Left/Right", "choose"), ("0", "default rules")]);
}

#[test]
fn the_actions_are_all_mail_write_and_a_card_that_waits_for_its_mode() {
    let person = ada();
    let stats = stats();
    let popover = view(
        &Facts {
            person: &person,
            address: "ada@example.org",
            stats: &stats,
            open: &[],
            arrival: None,
            default_arrival: ContactArrival::Inbox,
            introduction: None,
            card: false,
        },
        &keymap(),
        now(),
    );
    let actions: Vec<_> = popover
        .actions
        .iter()
        .map(|action| (action.label.as_str(), action.primary, action.enabled))
        .collect();
    assert_eq!(
        actions,
        [
            ("All mail", true, true),
            ("Write", false, true),
            ("Open card", false, false)
        ]
    );
    assert_eq!(popover.actions[1].key.as_deref(), Some("c"));
    assert_eq!(popover.actions[2].key.as_deref(), Some("cmd+i"));
}

#[test]
fn a_stranger_in_the_mail_is_not_called_a_contact() {
    let mut person = ada();
    person.title = None;
    person.organization = None;
    assert_eq!(role_line(&person), "Seen in your mail");
    person.saved_at = Some(jiff::Timestamp::now());
    assert_eq!(role_line(&person), "In your contacts");
    person.kind = ContactKind::Newsletter;
    assert_eq!(role_line(&person), "Newsletter");
}

#[test]
fn the_last_tile_names_the_day_the_way_a_person_would() {
    let at = |days: i64| Some(now().timestamp() - jiff::SignedDuration::from_hours(24 * days));
    assert_eq!(last_word(None, now()), "—");
    assert_eq!(last_word(at(0), now()), "today");
    assert_eq!(last_word(at(1), now()), "yesterday");
    assert_eq!(last_word(at(3), now()), "wednesday");
    assert_eq!(last_word(at(14), now()), "12 Sep");
    assert_eq!(last_word(at(400), now()), "Aug 2025");
}

#[test]
fn one_message_is_not_messages() {
    let mut one = stats();
    one.messages = 1;
    let tiles = tiles(&one, now());
    assert_eq!(tiles[0].caption, "message");
}

#[test]
fn a_reply_time_is_said_in_the_unit_a_person_would() {
    let said = |minutes| reply_word(Some(jiff::SignedDuration::from_mins(minutes)));
    assert_eq!(said(0), "~1 min");
    assert_eq!(said(45), "~45 min");
    assert_eq!(said(180), "~3 h");
    assert_eq!(said(60 * 47), "~47 h");
    assert_eq!(said(60 * 24 * 3), "~3 d");
    assert_eq!(reply_word(None), "—");
}

#[test]
fn the_arrival_steps_along_the_line_and_stops_at_its_ends() {
    use ContactArrival::{Blocked, Digest, Filtered, Inbox};
    assert_eq!(step_arrival(None, 1), Digest);
    assert_eq!(step_arrival(Some(Inbox), -1), Inbox);
    assert_eq!(step_arrival(Some(Digest), 1), Filtered);
    assert_eq!(step_arrival(Some(Filtered), 1), Blocked);
    assert_eq!(
        step_arrival(Some(Blocked), 1),
        Blocked,
        "the strongest is the line's end"
    );
    assert_eq!(step_arrival(Some(Filtered), -1), Digest);
}
