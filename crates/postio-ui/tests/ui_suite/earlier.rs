use postio_model::listing::MessageSummary;
use postio_model::{EmailAddress, MessageId};
use postio_ui::earlier::{HEADING, view};

fn now() -> jiff::ZonedDateTime {
    jiff::civil::datetime(2026, 12, 6, 12, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .unwrap()
}

fn summary(id: i64, from: Option<&str>, subject: Option<&str>) -> MessageSummary {
    MessageSummary {
        id: MessageId::new(id),
        thread: None,
        from: from.map(|name| EmailAddress::new(Some(name), "ada@example.com")),
        subject: subject.map(str::to_owned),
        preview: None,
        received_at: jiff::Timestamp::from_second(1_790_000_000).unwrap(),
        seen: true,
        flagged: false,
        answered: false,
        send_state: None,
        send_at: None,
        has_attachments: false,
        thread_count: 1,
        to: Vec::new(),
        validation_code: None,
    }
}

#[test]
fn nothing_nearer_means_no_section_at_all() {
    assert_eq!(view(&[], now()), None);
}

#[test]
fn each_thread_is_a_line_of_who_what_and_when() {
    let shown = view(
        &[
            summary(1, Some("Ada Lovelace"), Some("Lease renewal")),
            summary(2, None, None),
        ],
        now(),
    )
    .expect("a section");

    assert_eq!(shown.heading, HEADING);
    assert_eq!(shown.rows.len(), 2);
    assert_eq!(shown.rows[0].message, MessageId::new(1));
    assert_eq!(shown.rows[0].subject, "Lease renewal");
    assert_eq!(shown.rows[0].from, "Ada Lovelace");
    assert_eq!(shown.rows[1].subject, "(no subject)");
    assert_eq!(shown.rows[1].from, "");
    assert!(!shown.rows[0].when.is_empty());
}

#[test]
fn the_newest_conversation_is_first_and_a_long_one_carries_its_count() {
    let mut older = summary(1, Some("Ada Lovelace"), Some("Lease renewal"));
    older.received_at = jiff::Timestamp::from_second(1_780_000_000).unwrap();
    let mut newer = summary(2, Some("Ben Adeyemi"), Some("Atlas budget"));
    newer.received_at = jiff::Timestamp::from_second(1_790_000_000).unwrap();
    newer.thread_count = 4;

    let shown = view(&[older, newer], now()).expect("a section");

    assert_eq!(shown.rows[0].message, MessageId::new(2));
    assert_eq!(shown.rows[0].count.as_deref(), Some("4"));
    assert_eq!(shown.rows[1].count, None, "a single message has no badge");
}
