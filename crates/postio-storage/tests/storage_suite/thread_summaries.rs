use postio_model::{AccountId, Message, MessageId, Thread, ThreadId};
use postio_storage::Connection;
use postio_storage::repository::{MessageRepository, ThreadRepository, ThreadSummaryRepository};
use postio_storage::test_support;

fn at(hour: i8) -> jiff::Timestamp {
    jiff::civil::datetime(2026, 12, 6, hour, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .unwrap()
        .timestamp()
}

async fn thread(connection: &Connection, account: AccountId) -> (ThreadId, MessageId) {
    let (_, inbox) = test_support::account_with_inbox(connection).await;
    let mut message = Message::new(account, inbox, at(8));
    let id = MessageRepository::new(connection)
        .create(&mut message)
        .await
        .expect("a message");
    let mut thread = Thread::new(account);
    ThreadRepository::new(connection)
        .create(&mut thread)
        .await
        .expect("a thread");
    (thread.id, id)
}

#[tokio::test]
async fn a_summary_is_kept_by_thread_with_its_newest_message_and_model() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let account = test_support::account_with_inbox(&connection).await.0.id;
    let (thread, newest) = thread(&connection, account).await;
    let summaries = ThreadSummaryRepository::new(&connection);

    assert_eq!(summaries.get(thread).await.expect("a read"), None);
    summaries
        .set(
            thread,
            newest,
            "a-small-model",
            r#"{"statements":[]}"#,
            at(9),
        )
        .await
        .expect("kept");
    let kept = summaries.get(thread).await.expect("a read").expect("kept");
    assert_eq!(kept.newest, newest);
    assert_eq!(kept.model, "a-small-model");
    assert_eq!(kept.statements, r#"{"statements":[]}"#);
    assert_eq!(kept.written_at, at(9));
}

#[tokio::test]
async fn a_second_summary_replaces_the_first() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let account = test_support::account_with_inbox(&connection).await.0.id;
    let (thread, newest) = thread(&connection, account).await;
    let summaries = ThreadSummaryRepository::new(&connection);
    summaries
        .set(thread, newest, "one", "{}", at(9))
        .await
        .expect("kept");
    summaries
        .set(thread, newest, "two", "{}", at(10))
        .await
        .expect("kept");
    let kept = summaries.get(thread).await.expect("a read").expect("kept");
    assert_eq!((kept.model.as_str(), kept.written_at), ("two", at(10)));
}

#[tokio::test]
async fn summaries_go_with_the_switch_and_with_their_thread() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let account = test_support::account_with_inbox(&connection).await.0.id;
    let (first, newest) = thread(&connection, account).await;
    let (second, _) = thread(&connection, account).await;
    let summaries = ThreadSummaryRepository::new(&connection);
    for id in [first, second] {
        summaries
            .set(id, newest, "m", "{}", at(9))
            .await
            .expect("kept");
    }

    summaries.clear_account(account).await.expect("cleared");
    assert_eq!(summaries.get(first).await.expect("a read"), None);
    assert_eq!(summaries.get(second).await.expect("a read"), None);

    summaries
        .set(first, newest, "m", "{}", at(9))
        .await
        .expect("kept");
    summaries.clear().await.expect("cleared");
    assert_eq!(summaries.get(first).await.expect("a read"), None);
}
