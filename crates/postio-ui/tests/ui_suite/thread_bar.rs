use postio_core::{CommandId, Keymap};
use postio_model::MessageId;
use postio_model::thread_view::{ThreadMember, ThreadView};
use postio_ui::hints;

use postio_model::{EmailAddress, ThreadId};
use postio_ui::thread_bar::*;

fn now() -> jiff::ZonedDateTime {
    jiff::civil::datetime(2026, 9, 26, 16, 41, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .unwrap()
}

fn members(count: usize, unread: &[usize]) -> Vec<ThreadMember> {
    let first = jiff::civil::datetime(2026, 9, 21, 12, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .unwrap()
        .timestamp();
    (0..count)
        .map(|index| ThreadMember {
            id: MessageId::new(index as i64 + 1),
            from: Some(EmailAddress::new(Some("Ben Adeyemi"), "ben@example.net")),
            own: false,
            at: first + jiff::SignedDuration::from_hours(24 * (index as i64)),
            seen: !unread.contains(&index),
            has_attachments: false,
            line: postio_model::thread_view::Line::Quoted,
            answers: None,
            marker: false,
        })
        .collect()
}

fn view(members: Vec<ThreadMember>) -> ThreadView {
    ThreadView {
        thread: ThreadId::new(1),
        subject: None,
        members,
        draft: None,
        muted: None,
        labels: Vec::new(),
    }
}

fn shape(chips: &[Chip]) -> Vec<String> {
    chips
        .iter()
        .map(|chip| match chip {
            Chip::Message {
                index,
                current,
                unread,
                ..
            } => format!(
                "{index}{}{}",
                if *current { "*" } else { "" },
                if *unread { "." } else { "" }
            ),
            Chip::More { from, to, count } => {
                assert_eq!(*count, to - from + 1);
                format!("[{from}-{to}]")
            }
        })
        .collect()
}

#[test]
fn everything_that_fits_is_one_chip_per_message() {
    let all = members(6, &[4, 5]);
    let bar = chips(&all, 3, &[], 8, now());
    assert_eq!(shape(&bar), ["0", "1", "2", "3*", "4.", "5."]);
    assert_eq!(chips(&all, 3, &[], 6, now()).len(), 6);
}

#[test]
fn a_chip_says_who_and_when_and_what_marks_it() {
    let mut all = members(6, &[5]);
    all[5].at = jiff::civil::datetime(2026, 9, 26, 13, 40, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .unwrap()
        .timestamp();
    all[2].own = true;
    let bar = chips(&all, 5, &[MessageId::new(2)], 8, now());
    let Chip::Message {
        initials,
        label,
        current,
        unread,
        matched,
        ..
    } = &bar[0]
    else {
        panic!("the first is a message");
    };
    assert_eq!(initials, "BA");
    assert_eq!(label, "Ben \u{b7} Mon");
    assert!(!current && !unread && !matched);
    let Chip::Message { label, matched, .. } = &bar[1] else {
        panic!()
    };
    assert_eq!(label, "Ben \u{b7} Tue");
    assert!(*matched, "message 2 is the search's");
    let Chip::Message { label, .. } = &bar[2] else {
        panic!()
    };
    assert!(label.starts_with("You \u{b7} "));
    let Chip::Message {
        label,
        current,
        unread,
        ..
    } = &bar[5]
    else {
        panic!()
    };
    assert_eq!(label, "Ben \u{b7} 13:40");
    assert!(*current && *unread);
}

#[test]
fn forty_members_in_room_for_eight_keep_the_first_a_more_and_the_latest() {
    let all = members(40, &[]);
    let bar = chips(&all, 39, &[], 8, now());
    assert_eq!(
        shape(&bar),
        ["0", "[1-33]", "34", "35", "36", "37", "38", "39*"]
    );
}

#[test]
fn the_current_and_every_unread_are_kept() {
    let all = members(40, &[12, 13]);
    let bar = chips(&all, 3, &[], 8, now());
    let shown = shape(&bar);
    for want in ["0", "3*", "12.", "13."] {
        assert!(shown.contains(&want.to_owned()), "{want} in {shown:?}");
    }
    assert_eq!(shown.first().map(String::as_str), Some("0"));
    assert!(bar.len() <= 8, "{shown:?}");
    let mut next = 0;
    for chip in &bar {
        match chip {
            Chip::Message { index, .. } => {
                assert_eq!(*index, next);
                next += 1;
            }
            Chip::More { from, to, .. } => {
                assert_eq!(*from, next);
                next = to + 1;
            }
        }
    }
    assert_eq!(next, 40);
}

#[test]
fn kept_chips_beyond_the_room_stand_apart_with_a_more_between_each() {
    let all = members(20, &[3, 8, 14]);
    let bar = chips(&all, 3, &[], 5, now());
    assert_eq!(
        shape(&bar),
        [
            "0", "[1-2]", "3*.", "[4-7]", "8.", "[9-13]", "14.", "[15-19]"
        ]
    );
}

#[test]
fn a_gap_of_one_is_the_message_itself() {
    let all = members(10, &[]);
    let bar = chips(&all, 2, &[], 4, now());
    assert!(
        !bar.iter()
            .any(|chip| matches!(chip, Chip::More { count: 1, .. })),
        "{:?}",
        shape(&bar)
    );
}

#[test]
fn the_kicker_names_the_place_and_the_keys() {
    assert_eq!(
        kicker(3, 6, Keymap::defaults()),
        "Message 4 of 6 \u{b7} ] newer \u{b7} [ older"
    );
    let mut overrides = postio_config::KeyBindings::default();
    overrides.set(
        postio_core::CommandId::NextInConversation
            .as_str()
            .to_owned(),
        "L",
    );
    let rebound = Keymap::resolve(&overrides);
    assert_eq!(kicker(0, 2, &rebound), "Message 1 of 2 \u{b7} L newer");
    assert_eq!(
        kicker(1, 2, &rebound),
        "Message 2 of 2 \u{b7} [ older",
        "the latest has nothing newer"
    );
}

#[test]
fn the_older_banner_says_what_acts_on_what_and_offers_the_latest() {
    let banner = older_banner(Keymap::defaults());
    assert_eq!(
        banner.text,
        "This is an older message. Reply and forward act on it; archive, delete, \
         snooze, label and move act on the whole thread."
    );
    assert_eq!(banner.action, "Latest");
    assert_eq!(banner.key.as_deref(), Some("}"));
}

#[test]
fn reply_to_names_the_message_answered_unless_it_is_the_one_before() {
    let mut all = members(4, &[]);
    all[0].from = Some(EmailAddress::new(Some("Ana Ruiz"), "ana@example.com"));
    all[3].answers = Some(0);
    let v = view(all);
    assert_eq!(
        reply_to_row(&v, 3).as_deref(),
        Some("Ana Ruiz, Mon 21 Sep (message 1)")
    );
    assert_eq!(reply_to_row(&v, 2), None, "it answers the one before it");
    assert_eq!(reply_to_row(&v, 9), None, "no such message");
}

#[test]
fn the_count_line_is_the_size_and_what_is_new() {
    assert_eq!(count_line(&view(members(6, &[4, 5]))), "6 \u{b7} 2 new");
    assert_eq!(count_line(&view(members(6, &[]))), "6");
}

#[test]
fn the_match_banner_says_which_match_and_where_the_others_are() {
    let banner = match_banner("rate limit headers", 0, &[3, 5, 6], Keymap::defaults());
    assert_eq!(
        banner.text,
        "\u{2018}rate limit headers\u{2019} \u{b7} match 1 of 3 in this thread (messages 3, 5 and 6)"
    );
    assert_eq!(
        (banner.next.as_str(), banner.next_key.as_deref()),
        (
            "Next",
            hints::key(Keymap::defaults(), CommandId::FindNext).as_deref()
        )
    );
    assert!(banner.next_key.is_some(), "find next is bound");
    assert_eq!(
        (banner.back.as_str(), banner.back_key.as_deref()),
        ("Back to results", Some("Escape"))
    );
    let two = match_banner("rate", 1, &[3, 5], Keymap::defaults());
    assert!(
        two.text
            .ends_with("match 2 of 2 in this thread (messages 3 and 5)"),
        "{}",
        two.text
    );
    let one = match_banner("rate", 0, &[3], Keymap::defaults());
    assert!(
        one.text
            .ends_with("match 1 of 1 in this thread (message 3)"),
        "{}",
        one.text
    );
}
