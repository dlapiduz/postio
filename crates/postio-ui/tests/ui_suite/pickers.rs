use postio_core::Keymap;

use postio_ui::pickers::*;

fn local_at(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> jiff::ZonedDateTime {
    jiff::civil::datetime(
        year as i16,
        month as i8,
        day as i8,
        hour as i8,
        minute as i8,
        0,
        0,
    )
    .to_zoned_datetime(jiff::tz::TimeZone::system())
    .unwrap()
}

fn saturday_afternoon() -> jiff::ZonedDateTime {
    local_at(2026, 9, 26, 16, 9)
}

#[test]
fn a_time_today_is_the_time_and_another_day_names_the_day() {
    let now = saturday_afternoon();
    assert_eq!(
        when_label(local_at(2026, 9, 26, 18, 0), now.clone()),
        "18:00"
    );
    assert_eq!(
        when_label(local_at(2026, 9, 27, 8, 0), now.clone()),
        "Sun 27 Sep, 08:00"
    );
    assert_eq!(
        when_label(local_at(2026, 10, 3, 8, 0), now.clone()),
        "Sat 3 Oct, 08:00"
    );
}

#[test]
fn tue_9am_is_the_coming_tuesday_and_the_past_is_nothing() {
    let now = saturday_afternoon();
    assert_eq!(
        typed("tue 9am", now.clone()),
        Some(local_at(2026, 9, 29, 9, 0))
    );
    assert_eq!(typed("yesterday 9am", now.clone()), None, "the past");
    assert_eq!(typed("receipts", now.clone()), None, "not a date");
}

#[test]
fn the_target_is_one_conversation_or_a_count() {
    assert_eq!(
        target(1, "Ada Moreno", "Atlas Q3 budget"),
        "Ada Moreno \u{b7} Atlas Q3 budget"
    );
    assert_eq!(target(3, "Ada Moreno", "Atlas Q3 budget"), "3 threads");
}

#[test]
fn a_filter_keeps_what_contains_it_and_offers_what_nobody_has() {
    let names = ["Atlas", "Harbor", "Kitchen reno"];
    assert_eq!(filtered(names, ""), [0, 1, 2]);
    assert_eq!(filtered(names, "AR"), [1]);
    assert_eq!(filtered(names, "re"), [2]);
    assert!(!offers_create(names, ""), "nothing typed, nothing to make");
    assert!(!offers_create(names, "atlas"), "Atlas exists, in any case");
    assert!(offers_create(names, "Receipts"));
    assert_eq!(
        create_label(" Receipts "),
        "Create label \u{201c}Receipts\u{201d}"
    );
}

#[test]
fn the_list_pickers_footnotes_name_their_keys() {
    assert_eq!(
        label_footnote(Keymap::defaults()),
        "space toggles a label \u{b7} Return closes \u{b7} typing a name that \
         doesn\u{2019}t exist offers \u{201c}Create label\u{201d}."
    );
    for (platform, undo) in [
        (postio_config::paths::Platform::Freedesktop, "z"),
        (postio_config::paths::Platform::Apple, "z"),
    ] {
        assert_eq!(
            move_footnote(&Keymap::resolve_on(&Default::default(), platform)),
            format!("Return moves the message and it leaves the inbox \u{b7} {undo} undoes.")
        );
    }
}

#[test]
fn the_date_field_says_how_to_start_when_the_words_land_or_what_it_wants() {
    let now = saturday_afternoon();
    assert_eq!(date_hint("", now.clone()), TYPE_A_DATE);
    assert_eq!(date_hint("  ", now.clone()), TYPE_A_DATE);
    assert_eq!(date_hint("tue 9am", now.clone()), "Tue 29 Sep, 09:00");
    assert_eq!(date_hint("receipts", now.clone()), NOT_A_DATE);
    assert_eq!(
        date_hint("yesterday 9am", now.clone()),
        NOT_A_DATE,
        "the past"
    );
}

#[test]
fn the_footnotes_say_what_happens_next() {
    assert_eq!(
        snooze_footnote(Keymap::defaults()),
        "The message leaves the inbox and comes back at the top at that time. \
         Snoozed mail is under g b."
    );
    assert!(
        remind_footnote(saturday_afternoon())
            .ends_with("marked \u{201c}No reply since Sat 26 Sep\u{201d}."),
        "{}",
        remind_footnote(saturday_afternoon())
    );
}

fn label(id: i64, name: &str) -> postio_model::Label {
    let mut label = postio_model::Label::new(postio_model::AccountId::new(1), name);
    label.id = postio_model::LabelId::new(id);
    label
}

fn folder(id: i64, name: &str, role: postio_model::MailboxRole) -> postio_model::Mailbox {
    let mut folder = postio_model::Mailbox::new(postio_model::AccountId::new(1), name, None);
    folder.id = postio_model::MailboxId::new(id);
    folder.role = role;
    folder
}

#[test]
fn a_label_is_applied_only_when_every_conversation_carries_it() {
    use postio_model::ThreadId;
    let threads = [ThreadId::new(1), ThreadId::new(2)];
    let carried = vec![
        (ThreadId::new(1), label(1, "a")),
        (ThreadId::new(2), label(1, "a")),
        (ThreadId::new(1), label(2, "b")),
    ];
    let applied = applied_labels(carried.clone(), &threads);
    assert!(applied.contains(&postio_model::LabelId::new(1)));
    assert!(!applied.contains(&postio_model::LabelId::new(2)));
    assert!(applied_labels(carried, &[]).is_empty());
}

#[test]
fn a_name_nobody_has_is_offered_first_as_a_new_label() {
    let labels = vec![label(1, "Travel"), label(2, "Taxes")];
    assert_eq!(
        label_rows(&labels, " Ta"),
        vec![
            LabelRow::Create("Ta".into()),
            LabelRow::Label(labels[1].clone())
        ]
    );
    assert_eq!(label_rows(&labels, "travel").len(), 1);
    assert_eq!(label_detail(true, 4), APPLIED);
    assert_eq!(label_detail(false, 4), "4");
    let made = with_label(labels, label(3, "archive"));
    assert_eq!(made[0].name, "archive");
}

#[test]
fn the_archive_is_offered_first_and_recent_is_not_listed_twice() {
    use postio_model::MailboxRole::{Archive, Inbox, Regular};
    let mut folders = vec![
        folder(1, "Receipts", Regular),
        folder(2, "Archive", Archive),
        folder(3, "Travel", Regular),
        folder(4, "INBOX", Inbox),
    ];
    folders.retain(is_destination);
    order_destinations(&mut folders);
    let rows = move_rows(&folders, &[], &[postio_model::MailboxId::new(3)], "");
    let named: Vec<_> = rows
        .iter()
        .map(|row| (row.name.as_str(), row.section, row.numbered))
        .collect();
    assert_eq!(
        named,
        vec![
            ("Travel", Some(RECENT_HEADING), true),
            ("Archive", Some(ALL_FOLDERS_HEADING), false),
            ("Receipts", None, false),
        ]
    );
    assert_eq!(move_rows(&folders, &[], &[], "rec").len(), 1);
}

#[test]
fn a_folder_counts_its_conversations_or_its_messages_when_they_were_not_read() {
    use postio_model::MailboxRole::Regular;
    let mut travel = folder(3, "Travel", Regular);
    travel.counts.total = 4;
    let mut receipts = folder(1, "Receipts", Regular);
    receipts.counts.total = 7;
    let folders = [receipts, travel];
    let rows = move_rows(&folders, &[(postio_model::MailboxId::new(3), 2)], &[], "");
    let counts: Vec<_> = rows
        .iter()
        .map(|row| (row.name.as_str(), row.count.as_str()))
        .collect();
    assert_eq!(counts, [("Receipts", "7"), ("Travel", "2")]);
}

#[test]
fn only_a_bare_digit_or_space_in_an_empty_filter_is_not_typing() {
    assert!(is_typing(true, false, true, true));
    assert!(!is_typing(true, true, true, true));
    assert!(is_typing(true, true, false, true));
    assert!(!is_typing(false, false, true, false));
}
