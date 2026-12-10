use postio_model::ids::{AccountId, MailboxId, MessageId, ThreadId};
use postio_model::{EmailAddress, Message, RfcMessageId};
use postio_storage::Connection;
use postio_storage::repository::{MessageRepository, ReminderRepository, ThreadingRepository};
use postio_storage::test_support;

fn at(hour: i64) -> jiff::Timestamp {
    jiff::civil::datetime(2026, 9, 29, 0, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .unwrap()
        .timestamp()
        + jiff::SignedDuration::from_hours(hour)
}

async fn file(
    connection: &Connection,
    (account, mailbox): (AccountId, MailboxId),
    hour: i64,
    rfc: &str,
    references: &[&str],
    sender: &str,
) -> (MessageId, ThreadId) {
    let mut message = Message::new(account, mailbox, at(hour));
    message.rfc_message_id = Some(RfcMessageId::new(rfc));
    message.references = references.iter().map(RfcMessageId::new).collect();
    message.from = vec![EmailAddress::new(None::<String>, sender)];
    let id = MessageRepository::new(connection)
        .create(&mut message)
        .await
        .expect("create");
    let threaded = ThreadingRepository::new(connection, account)
        .thread(&message)
        .await
        .expect("thread");
    (id, threaded.thread_id)
}

#[tokio::test]
async fn setting_a_second_reminder_replaces_the_first_and_clearing_takes_it_away() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let (first, thread) = file(
        &connection,
        (account.id, inbox),
        0,
        "a@x.test",
        &[],
        "ada@example.com",
    )
    .await;
    let (second, _) = file(
        &connection,
        (account.id, inbox),
        1,
        "b@x.test",
        &["a@x.test"],
        "me@example.com",
    )
    .await;
    let reminders = ReminderRepository::new(&connection);
    assert_eq!(reminders.standing(thread).await.expect("a read"), None);

    let id = reminders
        .set(thread, first, at(48), at(2))
        .await
        .expect("set");
    assert!(reminders.fire(id, at(49)).await.expect("fired"));
    assert!(
        reminders
            .standing(thread)
            .await
            .expect("a read")
            .expect("one")
            .is_surfaced(),
        "fired and standing: surfaced"
    );

    let again = reminders
        .set(thread, second, at(96), at(50))
        .await
        .expect("set");
    assert_eq!(again, id, "one reminder per conversation");
    let standing = reminders
        .standing(thread)
        .await
        .expect("a read")
        .expect("one");
    assert_eq!(standing.anchor, second);
    assert_eq!(standing.set_at, at(50));
    assert_eq!(standing.due_at, at(96));
    assert_eq!(standing.fired_at, None);
    assert!(!standing.is_surfaced());

    assert!(reminders.clear(thread).await.expect("cleared"));
    assert!(!reminders.clear(thread).await.expect("nothing left"));
    assert_eq!(reminders.standing(thread).await.expect("a read"), None);
}

#[tokio::test]
async fn a_reminder_falls_due_fires_once_and_a_reply_cancels_or_settles_it() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let (anchor_a, thread_a) = file(
        &connection,
        (account.id, inbox),
        0,
        "a@x.test",
        &[],
        "me@example.com",
    )
    .await;
    let (anchor_b, thread_b) = file(
        &connection,
        (account.id, inbox),
        1,
        "b@x.test",
        &[],
        "me@example.com",
    )
    .await;
    let (anchor_c, thread_c) = file(
        &connection,
        (account.id, inbox),
        2,
        "c@x.test",
        &[],
        "me@example.com",
    )
    .await;
    let reminders = ReminderRepository::new(&connection);
    let a = reminders
        .set(thread_a, anchor_a, at(10), at(3))
        .await
        .expect("set");
    let b = reminders
        .set(thread_b, anchor_b, at(20), at(3))
        .await
        .expect("set");
    let c = reminders
        .set(thread_c, anchor_c, at(30), at(3))
        .await
        .expect("set");

    assert!(reminders.due(at(9)).await.expect("a read").is_empty());
    let due: Vec<_> = reminders
        .due(at(25))
        .await
        .expect("a read")
        .into_iter()
        .map(|r| r.id)
        .collect();
    assert_eq!(due, vec![a, b], "due soonest first, and c is not due yet");

    assert!(reminders.fire(a, at(25)).await.expect("fired"));
    assert!(!reminders.fire(a, at(26)).await.expect("already fired"));
    let due: Vec<_> = reminders
        .due(at(25))
        .await
        .expect("a read")
        .into_iter()
        .map(|r| r.id)
        .collect();
    assert_eq!(due, vec![b], "a fired reminder is not due again");
    assert_eq!(
        reminders
            .surfaced()
            .await
            .expect("a read")
            .into_iter()
            .map(|r| r.id)
            .collect::<Vec<_>>(),
        vec![a]
    );

    assert!(reminders.cancel(b, at(15)).await.expect("cancelled"));
    assert!(
        !reminders
            .cancel(b, at(16))
            .await
            .expect("already cancelled")
    );
    assert!(!reminders.fire(b, at(25)).await.expect("not fired"));
    assert!(
        reminders
            .standing(thread_b)
            .await
            .expect("a read")
            .is_none()
    );
    assert!(
        !reminders.cancel(a, at(27)).await.expect("a write"),
        "a reminder that fired is settled, not cancelled"
    );

    assert!(reminders.settle(a, at(28)).await.expect("settled"));
    assert!(!reminders.settle(a, at(29)).await.expect("already settled"));
    assert!(reminders.surfaced().await.expect("a read").is_empty());

    let standing = reminders
        .standing_on(&[thread_a, thread_b, thread_c])
        .await
        .expect("a read");
    assert_eq!(standing.iter().map(|r| r.id).collect::<Vec<_>>(), vec![c]);
    assert!(reminders.standing_on(&[]).await.expect("a read").is_empty());
}

#[tokio::test]
async fn who_wrote_since_a_reminder_was_set_is_everyone_but_the_earlier_mail() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let (_, thread) = file(
        &connection,
        (account.id, inbox),
        0,
        "a@x.test",
        &[],
        "me@example.com",
    )
    .await;
    file(
        &connection,
        (account.id, inbox),
        5,
        "b@x.test",
        &["a@x.test"],
        "Ada@Example.com",
    )
    .await;
    file(
        &connection,
        (account.id, inbox),
        6,
        "c@x.test",
        &["a@x.test"],
        "ada@example.com",
    )
    .await;
    let reminders = ReminderRepository::new(&connection);

    let mut writers = reminders
        .writers_since(thread, at(2))
        .await
        .expect("a read");
    writers.sort();
    assert_eq!(
        writers,
        vec!["ada@example.com".to_owned()],
        "normalised, once each"
    );
    assert!(
        reminders
            .writers_since(thread, at(6))
            .await
            .expect("a read")
            .is_empty()
    );
}

#[tokio::test]
async fn surfaced_in_shows_only_fired_reminders_on_conversations_with_mail_in_those_inboxes() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let archive = test_support::mailbox(&connection, &account, "Archive")
        .await
        .id;
    let (in_inbox, thread_in) = file(
        &connection,
        (account.id, inbox),
        0,
        "a@x.test",
        &[],
        "me@example.com",
    )
    .await;
    let (in_archive, thread_out) = file(
        &connection,
        (account.id, archive),
        1,
        "b@x.test",
        &[],
        "me@example.com",
    )
    .await;
    let reminders = ReminderRepository::new(&connection);
    let waiting = reminders
        .set(thread_in, in_inbox, at(5), at(2))
        .await
        .expect("set");
    let archived = reminders
        .set(thread_out, in_archive, at(5), at(2))
        .await
        .expect("set");
    assert!(reminders.surfaced_in(&[]).await.expect("a read").is_empty());
    assert!(
        reminders
            .surfaced_in(&[inbox])
            .await
            .expect("a read")
            .is_empty(),
        "unfired reminders are not surfaced"
    );
    reminders.fire(waiting, at(6)).await.expect("fired");
    reminders.fire(archived, at(7)).await.expect("fired");

    let shown: Vec<_> = reminders
        .surfaced_in(&[inbox])
        .await
        .expect("a read")
        .into_iter()
        .map(|r| r.id)
        .collect();
    assert_eq!(
        shown,
        vec![waiting],
        "an archived conversation takes its row with it"
    );
    assert_eq!(reminders.surfaced().await.expect("a read").len(), 2);
}

#[tokio::test]
async fn the_replies_still_awaited_are_the_standing_reminders_oldest_first_with_who_and_what() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let mut sent = Vec::new();
    for (hour, rfc, subject) in [(3, "late@x.test", "Venue"), (1, "early@x.test", "Budget")] {
        let mut message = Message::new(account.id, inbox, at(hour));
        message.rfc_message_id = Some(RfcMessageId::new(rfc));
        message.subject = Some(subject.to_owned());
        message.from = vec![account.address.clone()];
        message.to = vec![EmailAddress::new(Some("Grace"), "grace@example.org")];
        let id = MessageRepository::new(&connection)
            .create(&mut message)
            .await
            .expect("create");
        let thread = ThreadingRepository::new(&connection, account.id)
            .thread(&message)
            .await
            .expect("thread")
            .thread_id;
        sent.push((id, thread, hour));
    }
    let reminders = ReminderRepository::new(&connection);
    for (id, thread, hour) in &sent {
        reminders
            .set(*thread, *id, at(hour + 72), at(*hour))
            .await
            .expect("set");
    }
    reminders.clear(sent[0].1).await.expect("cleared");
    assert!(
        reminders
            .waiting_due(at(100), 10)
            .await
            .expect("a read")
            .len()
            == 1,
        "a cleared one is no longer awaited"
    );
    let venue_reminder = reminders
        .set(sent[0].1, sent[0].0, at(80), at(4))
        .await
        .expect("set again");

    assert!(
        reminders
            .waiting_due(at(10), 10)
            .await
            .expect("a read")
            .is_empty(),
        "newly sent mail whose wait has not elapsed is not awaited yet"
    );
    assert_eq!(
        reminders
            .waiting_due(at(73), 10)
            .await
            .expect("a read")
            .len(),
        1,
        "only the reminder whose due time has passed appears"
    );

    let waiting = reminders.waiting_due(at(100), 10).await.expect("a read");
    let subjects: Vec<_> = waiting.iter().map(|row| row.subject.as_deref()).collect();
    assert_eq!(subjects, [Some("Budget"), Some("Venue")], "oldest first");
    assert_eq!(waiting[0].message, sent[1].0);
    assert_eq!(waiting[0].to, "Grace");
    assert_eq!(waiting[0].sent_at, at(1));
    assert_eq!(
        reminders
            .waiting_due(at(100), 1)
            .await
            .expect("a read")
            .len(),
        1
    );

    reminders.fire(venue_reminder, at(5)).await.expect("fired");
    let fired_early = reminders.waiting_due(at(10), 10).await.expect("a read");
    assert_eq!(
        fired_early
            .iter()
            .map(|row| row.subject.as_deref())
            .collect::<Vec<_>>(),
        [Some("Venue")],
        "a fired reminder appears even before due_at"
    );
}

#[tokio::test]
async fn a_reminder_on_mail_the_account_received_is_not_a_reply_awaited() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let mut received = Message::new(account.id, inbox, at(1));
    received.rfc_message_id = Some(RfcMessageId::new("in@x.test"));
    received.subject = Some("Lunch?".to_owned());
    received.from = vec![EmailAddress::new(Some("Grace"), "grace@example.org")];
    received.to = vec![account.address.clone()];
    let id = MessageRepository::new(&connection)
        .create(&mut received)
        .await
        .expect("create");
    let thread = ThreadingRepository::new(&connection, account.id)
        .thread(&received)
        .await
        .expect("thread")
        .thread_id;
    let reminders = ReminderRepository::new(&connection);
    reminders.set(thread, id, at(80), at(2)).await.expect("set");

    assert!(
        reminders
            .waiting_due(at(100), 10)
            .await
            .expect("a read")
            .is_empty(),
        "nobody owes an answer to mail they received"
    );
}
