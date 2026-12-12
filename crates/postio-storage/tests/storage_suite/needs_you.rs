use postio_model::ids::{AccountId, MailboxId, MessageId};
use postio_model::listing::MarkerKind;
use postio_model::{EmailAddress, Message, RfcMessageId};
use postio_storage::Connection;
use postio_storage::repository::{
    Marker, MarkerRepository, MarkerSource, MessageRepository, ThreadRepository,
    ThreadingRepository,
};
use postio_storage::test_support;
use postio_storage::test_support::counting::{counted_async, install, scans};

fn now() -> jiff::Timestamp {
    jiff::civil::datetime(2026, 12, 6, 9, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .unwrap()
        .timestamp()
}

fn far_future() -> jiff::Timestamp {
    jiff::civil::datetime(2100, 1, 1, 0, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .unwrap()
        .timestamp()
}

fn ago(hours: i64) -> jiff::Timestamp {
    now() - jiff::SignedDuration::from_hours(hours)
}

struct Desk {
    account: AccountId,
    inbox: MailboxId,
    sent: MailboxId,
    archive: MailboxId,
}

async fn desk(connection: &Connection) -> Desk {
    let (account, inbox) = test_support::account_with_inbox(connection).await;
    let sent = test_support::mailbox(connection, &account, "Sent").await.id;
    let archive = test_support::mailbox(connection, &account, "Archive")
        .await
        .id;
    Desk {
        account: account.id,
        inbox,
        sent,
        archive,
    }
}

async fn file(
    connection: &Connection,
    desk: &Desk,
    mailbox: MailboxId,
    rfc: &str,
    references: &[&str],
    received: jiff::Timestamp,
) -> MessageId {
    let mut message = Message::new(desk.account, mailbox, received);
    message.rfc_message_id = Some(RfcMessageId::new(rfc));
    message.references = references.iter().map(RfcMessageId::new).collect();
    message.subject = Some(format!("About {rfc}"));
    message.from = vec![EmailAddress::new(Some("Quinn"), "quinn@example.com")];
    let id = MessageRepository::new(connection)
        .create(&mut message)
        .await
        .expect("create");
    ThreadingRepository::new(connection, desk.account)
        .thread(&message)
        .await
        .expect("thread");
    id
}

fn marker(message: MessageId, kind: MarkerKind, source: MarkerSource) -> Marker {
    Marker {
        message,
        kind,
        source,
        span: None,
        excerpt: Some("Can you send the slides?".to_owned()),
        starts_at: None,
        ends_at: None,
        due_at: None,
        invite: None,
        invite_state: None,
        answer: None,
        dismissed_at: None,
    }
}

async fn mark(connection: &Connection, marker: Marker) {
    MarkerRepository::new(connection)
        .insert(&marker)
        .await
        .expect("a marker");
}

async fn waiting(connection: &Connection) -> Vec<MessageId> {
    let threads = ThreadRepository::new(connection);
    let inboxes = threads.unified_inboxes().await.expect("inboxes");
    let mut found: Vec<MessageId> = threads
        .needs_you(&inboxes, now())
        .await
        .expect("a read")
        .into_iter()
        .map(|row| row.message)
        .collect();
    found.sort();
    found
}

#[tokio::test]
async fn unanswered_inbox_mail_that_asks_something_is_what_needs_you() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let desk = desk(&connection).await;
    let question = file(
        &connection,
        &desk,
        desk.inbox,
        "<q@example.com>",
        &[],
        ago(5),
    )
    .await;
    let todo = file(
        &connection,
        &desk,
        desk.inbox,
        "<t@example.com>",
        &[],
        ago(4),
    )
    .await;
    let plain = file(
        &connection,
        &desk,
        desk.inbox,
        "<p@example.com>",
        &[],
        ago(3),
    )
    .await;
    mark(
        &connection,
        marker(question, MarkerKind::Question, MarkerSource::Detector),
    )
    .await;
    mark(
        &connection,
        marker(todo, MarkerKind::Todo, MarkerSource::Model),
    )
    .await;

    let found = waiting(&connection).await;
    assert_eq!(found, vec![question, todo]);
    assert!(
        !found.contains(&plain),
        "mail that asks nothing is not here"
    );
}

#[tokio::test]
async fn mail_the_person_answered_or_put_away_or_dismissed_never_needs_them() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let desk = desk(&connection).await;
    let asked = file(
        &connection,
        &desk,
        desk.inbox,
        "<a@example.com>",
        &[],
        ago(8),
    )
    .await;
    let replied_to = file(
        &connection,
        &desk,
        desk.inbox,
        "<r@example.com>",
        &[],
        ago(8),
    )
    .await;
    file(
        &connection,
        &desk,
        desk.sent,
        "<mine@example.org>",
        &["<r@example.com>"],
        ago(6),
    )
    .await;
    let archived = file(
        &connection,
        &desk,
        desk.archive,
        "<x@example.com>",
        &[],
        ago(8),
    )
    .await;
    let dismissed = file(
        &connection,
        &desk,
        desk.inbox,
        "<d@example.com>",
        &[],
        ago(8),
    )
    .await;
    let asleep = file(
        &connection,
        &desk,
        desk.inbox,
        "<s@example.com>",
        &[],
        ago(8),
    )
    .await;
    MessageRepository::new(&connection)
        .snooze(&[asleep], far_future())
        .await
        .expect("snoozed");
    for message in [asked, replied_to, archived, dismissed, asleep] {
        mark(
            &connection,
            marker(message, MarkerKind::Question, MarkerSource::Detector),
        )
        .await;
    }
    MarkerRepository::new(&connection)
        .dismiss(dismissed, Some(ago(1)))
        .await
        .expect("dismissed");

    assert_eq!(waiting(&connection).await, vec![asked]);
}

#[tokio::test]
async fn a_reply_older_than_the_message_leaves_it_waiting() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let desk = desk(&connection).await;
    let first = file(
        &connection,
        &desk,
        desk.inbox,
        "<one@example.com>",
        &[],
        ago(10),
    )
    .await;
    file(
        &connection,
        &desk,
        desk.sent,
        "<mine@example.org>",
        &["<one@example.com>"],
        ago(9),
    )
    .await;
    let follow_up = file(
        &connection,
        &desk,
        desk.inbox,
        "<two@example.com>",
        &["<one@example.com>", "<mine@example.org>"],
        ago(2),
    )
    .await;
    mark(
        &connection,
        marker(first, MarkerKind::Question, MarkerSource::Detector),
    )
    .await;
    mark(
        &connection,
        marker(follow_up, MarkerKind::Question, MarkerSource::Detector),
    )
    .await;

    assert_eq!(waiting(&connection).await, vec![follow_up]);
}

#[tokio::test]
async fn an_invitation_needs_them_until_answered_and_a_notice_only_within_its_day() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let desk = desk(&connection).await;
    let open = file(
        &connection,
        &desk,
        desk.inbox,
        "<i1@example.com>",
        &[],
        ago(30),
    )
    .await;
    let answered = file(
        &connection,
        &desk,
        desk.inbox,
        "<i2@example.com>",
        &[],
        ago(30),
    )
    .await;
    let fresh = file(
        &connection,
        &desk,
        desk.inbox,
        "<n1@example.com>",
        &[],
        ago(3),
    )
    .await;
    let stale = file(
        &connection,
        &desk,
        desk.inbox,
        "<n2@example.com>",
        &[],
        ago(30),
    )
    .await;
    let invite = |message, answer| Marker {
        invite_state: Some(postio_storage::repository::InviteState::Open),
        answer,
        ..marker(message, MarkerKind::Invite, MarkerSource::Calendar)
    };
    mark(&connection, invite(open, None)).await;
    mark(
        &connection,
        invite(
            answered,
            Some(postio_model::listing::InviteAnswer::Accepted),
        ),
    )
    .await;
    mark(
        &connection,
        marker(fresh, MarkerKind::Todo, MarkerSource::Notice),
    )
    .await;
    mark(
        &connection,
        marker(stale, MarkerKind::Todo, MarkerSource::Notice),
    )
    .await;

    assert_eq!(waiting(&connection).await, vec![open, fresh]);
}

#[tokio::test]
async fn what_has_passed_no_longer_needs_them() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let desk = desk(&connection).await;
    let hours = jiff::SignedDuration::from_hours;
    let days = |count: i64| 24 * count;
    let event = |ends: jiff::Timestamp| Marker {
        starts_at: Some(ends - hours(1)),
        ends_at: Some(ends),
        invite_state: Some(postio_storage::repository::InviteState::Open),
        ..marker(
            MessageId::new(0),
            MarkerKind::Invite,
            MarkerSource::Calendar,
        )
    };
    let due = |kind, source, at: jiff::Timestamp| Marker {
        due_at: Some(at),
        ..marker(MessageId::new(0), kind, source)
    };
    let todo = |at| due(MarkerKind::Todo, MarkerSource::Detector, at);
    let reminder = |at| due(MarkerKind::NoReply, MarkerSource::Reminder, at);
    let undated = marker(
        MessageId::new(0),
        MarkerKind::Question,
        MarkerSource::Detector,
    );
    let cases = [
        ("a to-do a day past due", days(3), todo(ago(24)), false),
        ("a to-do overdue today", days(3), todo(ago(23)), true),
        (
            "old mail due tomorrow",
            days(40),
            todo(now() + hours(24)),
            true,
        ),
        (
            "a question from two weeks ago",
            days(14),
            undated.clone(),
            false,
        ),
        ("a question from last week", days(14) - 1, undated, true),
        (
            "an invitation to what has ended",
            days(3),
            event(now()),
            false,
        ),
        (
            "an old invitation to what is ahead",
            days(40),
            event(now() + hours(1)),
            true,
        ),
        (
            "a reminder they set long ago",
            days(40),
            reminder(ago(days(30))),
            true,
        ),
    ];
    let mut expected = Vec::new();
    for (index, (_, age, marker, stays)) in cases.iter().enumerate() {
        let rfc = format!("<case{index}@example.com>");
        let message = file(&connection, &desk, desk.inbox, &rfc, &[], ago(*age)).await;
        mark(
            &connection,
            Marker {
                message,
                ..marker.clone()
            },
        )
        .await;
        expected.push((message, *stays));
    }

    let found = waiting(&connection).await;
    for ((name, ..), (message, stays)) in cases.iter().zip(expected) {
        assert_eq!(found.contains(&message), stays, "{name}");
    }
}

#[tokio::test]
async fn a_row_carries_what_the_rule_order_sorts_by() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let desk = desk(&connection).await;
    let message = file(
        &connection,
        &desk,
        desk.inbox,
        "<due@example.com>",
        &[],
        ago(5),
    )
    .await;
    let due = now() + jiff::SignedDuration::from_hours(3);
    mark(
        &connection,
        Marker {
            due_at: Some(due),
            ..marker(message, MarkerKind::Question, MarkerSource::Detector)
        },
    )
    .await;

    let threads = ThreadRepository::new(&connection);
    let inboxes = threads.unified_inboxes().await.expect("inboxes");
    let rows = threads.needs_you(&inboxes, now()).await.expect("a read");
    let [row] = rows.as_slice() else {
        panic!("one row, got {rows:?}");
    };
    assert_eq!(row.message, message);
    assert_eq!(row.kind, MarkerKind::Question);
    assert_eq!(row.due_at, Some(due));
    assert_eq!(row.sender.as_deref(), Some("Quinn"));
    assert_eq!(row.sender_address.as_deref(), Some("quinn@example.com"));
    assert_eq!(row.received_at, ago(5));
    assert_eq!(row.subject.as_deref(), Some("About <due@example.com>"));
    assert_eq!(row.excerpt.as_deref(), Some("Can you send the slides?"));
}

#[tokio::test]
async fn the_read_walks_no_table_and_costs_the_same_statements_however_much_mail_there_is() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let desk = desk(&connection).await;
    let message = file(
        &connection,
        &desk,
        desk.inbox,
        "<w@example.com>",
        &[],
        ago(5),
    )
    .await;
    mark(
        &connection,
        marker(message, MarkerKind::Question, MarkerSource::Detector),
    )
    .await;
    install(&connection);
    let threads = ThreadRepository::new(&connection);
    let inboxes = threads.unified_inboxes().await.expect("inboxes");
    let _ = threads.needs_you(&inboxes, now()).await.expect("warm");

    let small = counted_async(|| async {
        threads.needs_you(&inboxes, now()).await.expect("a read");
    })
    .await;
    for n in 0..300 {
        file(
            &connection,
            &desk,
            desk.inbox,
            &format!("<bulk{n}@example.com>"),
            &[],
            ago(7),
        )
        .await;
    }
    let large = counted_async(|| async {
        threads.needs_you(&inboxes, now()).await.expect("a read");
    })
    .await;

    assert_eq!(small.statements, large.statements);
    assert_eq!(large.rows, small.rows, "unmarked mail is never read");
    let sql = ThreadRepository::explain_needs_you(inboxes.len());
    assert!(
        scans(&connection, &sql).await.is_empty(),
        "the read seeks:\n{}",
        test_support::plan(&connection, &sql).await
    );
}

#[tokio::test]
async fn mail_the_server_says_is_answered_and_muted_conversations_are_left_out() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let desk = desk(&connection).await;
    let answered = file(
        &connection,
        &desk,
        desk.inbox,
        "<a@example.com>",
        &[],
        ago(8),
    )
    .await;
    let muted = file(
        &connection,
        &desk,
        desk.inbox,
        "<m@example.com>",
        &[],
        ago(8),
    )
    .await;
    let waiting_on_me = file(
        &connection,
        &desk,
        desk.inbox,
        "<w@example.com>",
        &[],
        ago(8),
    )
    .await;
    let mut flags = postio_model::FlagSet::default();
    flags.insert(postio_model::Flag::Answered);
    MessageRepository::new(&connection)
        .set_flags(
            answered,
            &flags,
            postio_storage::repository::FlagSource::Local,
        )
        .await
        .expect("flags");
    let threads = ThreadRepository::new(&connection);
    let thread = threads
        .thread_id_of(muted)
        .await
        .expect("a read")
        .expect("threaded");
    threads.mute(thread).await.expect("muted");
    for message in [answered, muted, waiting_on_me] {
        mark(
            &connection,
            marker(message, MarkerKind::Question, MarkerSource::Detector),
        )
        .await;
    }

    assert_eq!(waiting(&connection).await, vec![waiting_on_me]);
}
