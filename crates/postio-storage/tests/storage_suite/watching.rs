use postio_model::{Message, MessageId};
use postio_storage::Connection;
use postio_storage::repository::{MessageRepository, ThreadRepository, Watch, WatchRepository};
use postio_storage::test_support;

fn day(day: i8) -> jiff::Timestamp {
    jiff::civil::datetime(2026, 12, day, 9, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .unwrap()
        .timestamp()
}

async fn sent_and_received(connection: &Connection) -> (Vec<MessageId>, MessageId) {
    let account = test_support::account(connection).await;
    let sent = test_support::mailbox(connection, &account, "Sent").await;
    let inbox = test_support::mailbox(connection, &account, "INBOX").await;
    let repository = MessageRepository::new(connection);
    let mut asked = Vec::new();
    for sent_on in [1, 3, 5] {
        asked.push(
            repository
                .create(&mut Message::new(account.id, sent.id, day(sent_on)))
                .await
                .expect("a sent message"),
        );
    }
    let received = repository
        .create(&mut Message::new(account.id, inbox.id, day(4)))
        .await
        .expect("a received message");
    (asked, received)
}

#[tokio::test]
async fn sent_mail_is_owed_a_look_newest_first_once_and_only_within_the_window() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (sent, _received) = sent_and_received(&connection).await;
    let watch = WatchRepository::new(&connection);

    assert_eq!(
        watch
            .owed(Watch::FollowUp, day(2), 10)
            .await
            .expect("a read"),
        vec![sent[2], sent[1]],
        "the sent mail inside the window, newest first, and none that was received"
    );
    assert_eq!(
        watch
            .owed(Watch::FollowUp, day(2), 1)
            .await
            .expect("a read"),
        vec![sent[2]],
        "a batch"
    );

    watch
        .checked(&[sent[2]], Watch::FollowUp, day(6))
        .await
        .expect("recorded");
    assert_eq!(
        watch
            .owed(Watch::FollowUp, day(2), 10)
            .await
            .expect("a read"),
        vec![sent[1]],
        "a message looked at is not owed again"
    );
}

#[tokio::test]
async fn a_thread_is_answered_only_by_mail_that_is_not_the_person_s_own() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let account = test_support::account(&connection).await;
    let sent = test_support::mailbox(&connection, &account, "Sent").await;
    let inbox = test_support::mailbox(&connection, &account, "INBOX").await;
    let mut thread = postio_model::Thread::new(account.id);
    ThreadRepository::new(&connection)
        .create(&mut thread)
        .await
        .expect("a thread");
    let repository = MessageRepository::new(&connection);
    let mut asked = Message::new(account.id, sent.id, day(1));
    asked.thread_id = Some(thread.id);
    let asked = repository.create(&mut asked).await.expect("sent");
    let mut again = Message::new(account.id, sent.id, day(2));
    again.thread_id = Some(thread.id);
    repository.create(&mut again).await.expect("sent again");
    let watch = WatchRepository::new(&connection);
    assert!(!watch.answered(thread.id, asked).await.expect("a read"));

    let mut reply = Message::new(account.id, inbox.id, day(3));
    reply.thread_id = Some(thread.id);
    repository.create(&mut reply).await.expect("received");
    assert!(watch.answered(thread.id, asked).await.expect("a read"));
}

#[tokio::test]
async fn received_mail_is_owed_to_the_scam_and_gist_watches_and_a_warning_is_kept_until_dismissed()
{
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (sent, received) = sent_and_received(&connection).await;
    MessageRepository::new(&connection)
        .set_body(
            received,
            &postio_storage::repository::StoredBody {
                text: Some("Send the code today.".to_owned()),
                html: None,
                headers: None,
                headers_truncated: false,
                encoding_problems: false,
            },
            postio_model::BodyState::Full,
        )
        .await
        .expect("a body");
    let watch = WatchRepository::new(&connection);

    for which in [Watch::Scam, Watch::Gist] {
        assert_eq!(
            watch.owed(which, day(2), 10).await.expect("a read"),
            vec![received],
            "{which:?}: received mail only, never the person's own"
        );
    }
    assert_eq!(
        watch.owed(Watch::Scam, day(5), 10).await.expect("a read"),
        vec![]
    );
    assert!(!sent.is_empty());

    assert_eq!(watch.gist(received).await.expect("a read"), None);
    watch
        .keep_gist(
            received,
            "She wants the code.",
            "Send the code today.",
            day(6),
        )
        .await
        .expect("kept");
    assert_eq!(
        watch.gist(received).await.expect("a read").as_deref(),
        Some("She wants the code.")
    );
    assert_eq!(watch.warning(received).await.expect("a read"), None);
    watch
        .warn(received, "Send the code today.", day(6))
        .await
        .expect("kept");
    assert_eq!(
        watch.warning(received).await.expect("a read").as_deref(),
        Some("Send the code today.")
    );
    watch.dismiss(received, day(7)).await.expect("dismissed");
    assert_eq!(
        watch.warning(received).await.expect("a read"),
        None,
        "a dismissed warning is not shown"
    );
    watch
        .warn(received, "Send the code today.", day(8))
        .await
        .expect("kept again");
    assert_eq!(
        watch.warning(received).await.expect("a read"),
        None,
        "and not made again"
    );
}
