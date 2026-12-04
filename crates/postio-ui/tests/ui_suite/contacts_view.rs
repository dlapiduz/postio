use postio_core::Keymap;
use postio_model::{
    ContactArrival, ContactCardRead, ContactKind, ContactListRow, ContactTab, ContactsOverview,
    RecentMessage, ReviewSummary,
};

#[test]
fn the_words_name_this_machine_as_the_keys_do() {
    use postio_config::paths::Platform;
    let on = |platform| Keymap::resolve_on(&postio_config::KeyBindings::default(), platform);
    assert_eq!(this_computer(&on(Platform::Apple)), "this Mac");
    assert_eq!(this_computer(&on(Platform::Freedesktop)), "this computer");
}
use postio_model::{
    AddressId, Contact, ContactAddress, ContactId, ContactSettings, ContactSource, ContactState,
    ContactStats, EmailAddress, FileChip, IssueRead, MessageId, OpenItem, OpenSide,
};

use postio_ui::contacts_view::*;

fn now() -> jiff::ZonedDateTime {
    jiff::civil::datetime(2026, 9, 26, 16, 5, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .unwrap()
}

fn keymap() -> Keymap {
    Keymap::resolve_on(
        &postio_config::KeyBindings::default(),
        postio_config::paths::Platform::Apple,
    )
}

fn list_row(kind: ContactKind, name: &str, messages: u32) -> ContactListRow {
    ContactListRow {
        id: ContactId::new(7),
        name: name.to_owned(),
        preferred: Some("ada@example.org".to_owned()),
        address_count: 3,
        last_seen_at: Some(now().timestamp()),
        source: ContactSource::Mail,
        state: ContactState::Live,
        sort_key: name.to_lowercase(),
        kind,
        messages,
        saved: true,
        arrival: None,
        notify: false,
        html_original: false,
        digest_cadence: None,
    }
}

#[test]
fn counts_have_their_thousands_separated() {
    assert_eq!(thousands(0), "0");
    assert_eq!(thousands(999), "999");
    assert_eq!(thousands(1533), "1,533");
    assert_eq!(thousands(1_234_567), "1,234,567");
}

#[test]
fn the_strip_has_five_tabs_with_the_chosen_one_on_and_all_without_a_count() {
    let overview = ContactsOverview {
        total: 1533,
        saved: 640,
        tabs: vec![
            (ContactTab::All, 1533),
            (ContactTab::People, 612),
            (ContactTab::Companies, 88),
            (ContactTab::Lists, 141),
            (ContactTab::Automated, 692),
        ],
        review: ReviewSummary::default(),
        building: None,
    };
    let strip = strip(&overview, ContactTab::People, &keymap());
    assert_eq!(strip.title, "Contacts");
    assert_eq!(strip.key.as_deref(), Some("g c"));
    assert_eq!(strip.total, "1,533");
    let tabs: Vec<_> = strip
        .tabs
        .iter()
        .map(|tab| (tab.title.as_str(), tab.count.as_deref(), tab.on))
        .collect();
    assert_eq!(
        tabs,
        [
            ("All", None, false),
            ("People", Some("612"), true),
            ("Companies", Some("88"), false),
            ("Lists and newsletters", Some("141"), false),
            ("Automated", Some("692"), false),
        ]
    );
    assert!(strip.review.is_none(), "nothing to review hides the line");
}

#[test]
fn the_review_line_names_only_what_is_waiting() {
    let review = ReviewSummary {
        duplicates: 3,
        bounced: 2,
        frequent_unsaved: 5,
    };
    assert_eq!(
        review_text(&review),
        "3 sets of contacts may be the same person · 2 addresses bounced recently · 5 people you write to often aren't saved"
    );
    assert_eq!(
        review_text(&ReviewSummary {
            duplicates: 0,
            bounced: 1,
            frequent_unsaved: 99,
        }),
        "1 address bounced recently · 99+ people you write to often aren't saved"
    );
    assert_eq!(review_text(&ReviewSummary::default()), "");
}

#[test]
fn a_row_says_the_name_the_tag_the_address_and_the_count_line() {
    let mut ada = list_row(ContactKind::Person, "Ada Moreno", 431);
    ada.notify = true;
    let view = row(&ada, None, now());
    assert_eq!(view.name, "Ada Moreno");
    assert_eq!(view.tag.as_deref(), Some("notify"));
    assert_eq!(view.address, "ada@example.org +2");
    assert_eq!(view.when, "today");
    assert_eq!(view.count_line, "431 messages");
    assert_eq!(view.letter, Some('A'), "the first row starts its letter");
    let mut news = list_row(ContactKind::Newsletter, "Field Notes Weekly", 48);
    news.arrival = Some(ContactArrival::Digest);
    news.digest_cadence = Some("weekly".to_owned());
    news.address_count = 1;
    let view = row(&news, Some("ada moreno"), now());
    assert_eq!(view.tag.as_deref(), Some("digest weekly"));
    assert_eq!(view.count_line, "newsletter · 48 issues");
    assert_eq!(view.address, "ada@example.org");
    assert_eq!(view.letter, Some('F'));
    assert_eq!(row(&news, Some("field guide"), now()).letter, None);
    for (kind, line) in [
        (ContactKind::Company, "company · 57 messages"),
        (ContactKind::List, "list · 57 messages"),
        (ContactKind::Automated, "automated · 57 messages"),
    ] {
        assert_eq!(count_line(&list_row(kind, "X", 57)), line);
    }
    assert_eq!(
        count_line(&list_row(ContactKind::Person, "X", 1)),
        "1 message"
    );
}

#[test]
fn a_tag_prefers_where_mail_goes_over_how_it_is_drawn() {
    let mut row = list_row(ContactKind::Person, "X", 1);
    row.html_original = true;
    assert_eq!(tag_of(&row).as_deref(), Some("always original"));
    row.notify = true;
    assert_eq!(tag_of(&row).as_deref(), Some("notify"));
    row.arrival = Some(ContactArrival::Filtered);
    assert_eq!(tag_of(&row).as_deref(), Some("filtered"));
    row.arrival = Some(ContactArrival::Inbox);
    assert_eq!(tag_of(&row).as_deref(), Some("notify"));
}

#[test]
fn a_letter_is_the_first_letter_or_a_hash() {
    assert_eq!(letter_of("ada moreno"), 'A');
    assert_eq!(letter_of("émile"), 'É');
    assert_eq!(letter_of("3m"), '#');
    assert_eq!(letter_of(""), '#');
}

fn address(id: i64, email: &str, name: Option<&str>, seen: u32) -> ContactAddress {
    let mut owned = ContactAddress::new(AddressId::new(id), EmailAddress::new(name, email));
    owned.times_seen = seen;
    owned.last_seen_at = Some(
        jiff::civil::datetime(2025, 3, 4, 9, 0, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .unwrap()
            .timestamp(),
    );
    owned
}

fn ada_card() -> ContactCardRead {
    let mut person = Contact::new(address(1, "ada@example.org", Some("Ada Moreno"), 431));
    person.id = ContactId::new(7);
    person.title = Some("Finance lead".into());
    person.organization = Some("Northwind Partners".into());
    person.saved_at = Some(jiff::Timestamp::now());
    person.note = Some("Prefers numbers in a sheet.".into());
    person
        .addresses
        .push(address(2, "a.moreno@example.net", Some("A. Moreno"), 14));
    person
        .addresses
        .push(address(3, "ada.moreno@example.com", Some("Ada M."), 6));
    let month = postio_model::month_key(now().timestamp());
    ContactCardRead {
        person,
        groups: vec!["Atlas core".into(), "Finance".into()],
        stats: ContactStats {
            messages: 431,
            from_you: 168,
            opened: 400,
            last: Some(now().timestamp()),
            months: vec![(month - 11, 10), (month - 1, 20), (month, 40)],
            recent: Vec::new(),
        },
        open: vec![
            OpenItem {
                side: OpenSide::WaitingOnYou,
                text: "Can you approve these by Friday".into(),
                message: MessageId::new(1),
            },
            OpenItem {
                side: OpenSide::WaitingOnThem,
                text: "Q4 headcount numbers".into(),
                message: MessageId::new(2),
            },
        ],
        settings: ContactSettings {
            notify: true,
            remind_days: Some(3),
            ..ContactSettings::default()
        },
        default_arrival: ContactArrival::Inbox,
        files: vec![FileChip {
            name: "Atlas-Q3-budget.xlsx".into(),
            mime: "application/vnd.ms-excel".into(),
        }],
        issues: Vec::new(),
        address_notes: Vec::new(),
        keys: Vec::new(),
    }
}

#[test]
fn a_persons_card_says_who_where_how_much_and_what_is_open() {
    let view = card(&ada_card(), &keymap(), now());
    assert_eq!(view.name, "Ada Moreno");
    assert_eq!(
        view.role,
        "Person · Finance lead, Northwind Partners · saved · groups: Atlas core, Finance"
    );
    let buttons: Vec<_> = view
        .buttons
        .iter()
        .map(|button| (button.label.as_str(), button.primary, button.enabled))
        .collect();
    assert_eq!(
        buttons,
        [
            ("Write", true, true),
            ("All mail", false, true),
            ("Edit", false, true)
        ]
    );
    assert_eq!(view.addresses[0].address, "ada@example.org");
    assert!(view.addresses[0].primary);
    assert_eq!(view.addresses[0].note, "primary · replies go here");
    assert_eq!(view.addresses[1].note, "last used March 2025 · 14 messages");
    assert_eq!(
        view.also_seen.as_deref(),
        Some("Also seen as \u{201c}A. Moreno\u{201d} and \u{201c}Ada M.\u{201d} in headers")
    );
    assert_eq!(view.arrival_title, "How mail from Ada arrives");
    assert_eq!(
        view.arrival
            .iter()
            .filter(|o| o.on)
            .map(|o| o.label.as_str())
            .collect::<Vec<_>>(),
        ["Inbox"]
    );
    let switches: Vec<_> = view
        .switches
        .iter()
        .map(|s| (s.title.as_str(), s.on))
        .collect();
    assert_eq!(
        switches,
        [
            ("Notify me when Ada writes", true),
            ("Always show Ada\u{2019}s HTML as sent", false),
            ("Remind if no reply, by default", true),
        ]
    );
    assert!(
        view.switches[2]
            .note
            .starts_with("When you write to Ada, turn on ")
    );
    assert_eq!(view.notes.as_deref(), Some("Prefers numbers in a sheet."));
    assert_eq!(view.stats_title, "Your mail together");
    let tiles: Vec<_> = view
        .tiles
        .iter()
        .map(|t| (t.value.as_str(), t.caption.as_str()))
        .collect();
    assert_eq!(
        tiles,
        [
            ("431", "messages"),
            ("168", "from you"),
            ("—", "replies in"),
            ("today", "last 16:05")
        ]
    );
    assert_eq!(view.months.bars.len(), 12);
    assert_eq!(view.months.bars[11], 1.0);
    assert_eq!(view.months.bars[10], 0.5);
    assert_eq!(view.months.bars[0], 0.25);
    assert_eq!(view.months.bars[5], 0.0);
    assert_eq!(
        (view.months.from.as_str(), view.months.to.as_str()),
        ("Oct 2025", "Sep 2026")
    );
    assert_eq!(view.lines_title, "Open between you");
    assert_eq!(view.lines[0].label, "Waiting on you");
    assert!(view.lines[0].yours);
    assert_eq!(view.lines[1].label, "Waiting on Ada");
    assert_eq!(view.files_title.as_deref(), Some("Recent files from Ada"));
    assert_eq!(view.files[0].kind, "XLSX");
}

#[test]
fn every_button_on_a_lists_card_works_and_unsubscribe_is_there_only_with_mail_to_act_on() {
    let mut list = ada_card();
    list.person.kind = ContactKind::List;
    list.issues = vec![IssueRead {
        message: MessageId::new(9),
        subject: "Minutes".into(),
        at: jiff::civil::datetime(2026, 9, 26, 12, 0, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .unwrap()
            .timestamp(),
        opened: false,
    }];
    let view = card(&list, &keymap(), now());
    let buttons: Vec<_> = view
        .buttons
        .iter()
        .map(|b| (b.label.as_str(), b.enabled))
        .collect();
    assert_eq!(
        buttons,
        [
            ("All messages", true),
            ("Unsubscribe", true),
            ("Edit", true)
        ]
    );
    list.issues.clear();
    let view = card(&list, &keymap(), now());
    assert!(view.buttons.iter().all(|b| b.enabled), "{:?}", view.buttons);
    assert!(view.buttons.iter().all(|b| b.label != "Unsubscribe"));
}

#[test]
fn a_newsletters_card_is_its_issues_and_how_often_they_come() {
    let mut news = ada_card();
    news.person.kind = ContactKind::Newsletter;
    news.person.name = Some("Field Notes Weekly".into());
    news.person.title = None;
    news.person.organization = None;
    news.person.note = None;
    news.person.addresses.truncate(1);
    news.settings = ContactSettings {
        arrival: Some(ContactArrival::Digest),
        digest: Some(postio_model::contact_settings::DigestSetting {
            name: "Newsletters".into(),
            cadence: "weekly".into(),
            day: Some("Saturday".into()),
            at: "16:00".into(),
        }),
        archive_after_days: Some(30),
        ..ContactSettings::default()
    };
    news.stats.recent = (0..4)
        .map(|week| RecentMessage {
            message: MessageId::new(week + 1),
            at: jiff::civil::datetime(2026, 9, 5, 12, 0, 0, 0)
                .to_zoned_datetime(jiff::tz::TimeZone::UTC)
                .unwrap()
                .timestamp()
                + jiff::SignedDuration::from_hours(24 * (7 * week)),
            outgoing: false,
        })
        .collect();
    news.stats.opened = 31;
    news.files = Vec::new();
    news.issues = vec![
        IssueRead {
            message: MessageId::new(4),
            subject: "The quiet season".into(),
            at: jiff::civil::datetime(2026, 9, 26, 12, 0, 0, 0)
                .to_zoned_datetime(jiff::tz::TimeZone::UTC)
                .unwrap()
                .timestamp(),
            opened: false,
        },
        IssueRead {
            message: MessageId::new(3),
            subject: "Seed saving, done properly".into(),
            at: jiff::civil::datetime(2026, 9, 19, 12, 0, 0, 0)
                .to_zoned_datetime(jiff::tz::TimeZone::UTC)
                .unwrap()
                .timestamp(),
            opened: true,
        },
    ];
    let view = card(&news, &keymap(), now());
    assert_eq!(
        view.role,
        "Newsletter · recognised from its unsubscribe header · stays in Postio, not synced · groups: Atlas core, Finance"
    );
    let buttons: Vec<_> = view.buttons.iter().map(|b| b.label.as_str()).collect();
    assert_eq!(buttons, ["All issues", "Unsubscribe", "Edit"]);
    assert_eq!(view.stats_title, "Its mail");
    let tiles: Vec<_> = view
        .tiles
        .iter()
        .map(|t| (t.value.as_str(), t.caption.as_str()))
        .collect();
    assert_eq!(
        tiles,
        [
            ("70", "issues this year"),
            ("31", "you opened"),
            ("weekly", "on Saturdays"),
            ("today", "last issue"),
        ]
    );
    assert_eq!(view.lines_title, "Recent issues");
    assert_eq!(
        view.lines
            .iter()
            .map(|l| (l.text.as_str(), l.state.as_str()))
            .collect::<Vec<_>>(),
        [
            ("The quiet season", "not opened"),
            ("Seed saving, done properly", "opened")
        ]
    );
    assert!(
        view.files_title.is_none() && view.files.is_empty(),
        "no files for a newsletter"
    );
    assert_eq!(
        view.switches[0].title,
        "In the weekly digest, Saturday 16:00"
    );
    assert!(view.switches[0].on);
    assert_eq!(view.switches[2].title, "Archive issues after 30 days");
    assert_eq!(
        view.arrival
            .iter()
            .filter(|o| o.on)
            .map(|o| o.label.as_str())
            .collect::<Vec<_>>(),
        ["Digest"]
    );
}

#[test]
fn a_file_chip_is_lettered_by_its_extension() {
    assert_eq!(file_kind("Atlas-Q3-budget.xlsx", "application/x"), "XLSX");
    assert_eq!(file_kind("invoice-2026-08.pdf", "application/pdf"), "PDF");
    assert_eq!(file_kind("README", "text/plain"), "PLAI");
    assert_eq!(file_kind("a.verylongextension", "image/png"), "PNG");
}

#[test]
fn the_footer_names_the_keys_and_says_how_far_the_catch_up_has_got() {
    let mut overview = ContactsOverview {
        total: 1533,
        saved: 640,
        ..ContactsOverview::default()
    };
    let footer_view = footer(&overview, &keymap());
    assert_eq!(footer_view.status, "1,533 contacts · 640 saved");
    let labels: Vec<_> = footer_view.hints.iter().map(|h| h.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "move",
            "all mail with them",
            "write",
            "edit",
            "contact popover, anywhere",
            "merge selected",
            "filter"
        ]
    );
    overview.building = Some((1200, 1533));
    assert_eq!(
        footer(&overview, &keymap()).status,
        "Building contacts, 1,200 of 1,533 · 1,533 contacts · 640 saved"
    );
}

#[test]
fn a_sender_with_too_few_messages_has_no_frequency() {
    assert!(frequency(&[]).is_none());
}
