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
