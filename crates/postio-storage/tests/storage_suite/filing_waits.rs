use postio_model::{Message, MessageId};
use postio_storage::Connection;
use postio_storage::repository::{FilingWaitRepository, MessageRepository};
use postio_storage::test_support;

fn at(hour: i8) -> jiff::Timestamp {
    jiff::civil::datetime(2026, 12, 5, hour, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .unwrap()
        .timestamp()
}

async fn messages(connection: &Connection, count: i8) -> Vec<MessageId> {
    let (account, inbox) = test_support::account_with_inbox(connection).await;
    let mut ids = Vec::new();
    for hour in 0..count {
        ids.push(
            MessageRepository::new(connection)
                .create(&mut Message::new(account.id, inbox, at(hour)))
                .await
                .expect("a message"),
        );
    }
    ids
}

#[tokio::test]
async fn what_is_due_comes_soonest_first_and_a_page_at_a_time() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let ids = messages(&connection, 3).await;
    let waits = FilingWaitRepository::new(&connection);
    waits.wait(ids[0], at(9)).await.expect("waits");
    waits.wait(ids[1], at(7)).await.expect("waits");
    waits.wait(ids[2], at(20)).await.expect("waits");

    assert_eq!(waits.next_due().await.expect("a read"), Some(at(7)));
    assert_eq!(
        waits.due(at(12), 10).await.expect("a read"),
        vec![ids[1], ids[0]]
    );
    assert_eq!(waits.due(at(12), 1).await.expect("a read"), vec![ids[1]]);
    assert!(
        waits.due(at(6), 10).await.expect("a read").is_empty(),
        "nothing yet"
    );
}

#[tokio::test]
async fn a_settled_wait_is_gone_and_a_second_wait_replaces_the_first() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let ids = messages(&connection, 2).await;
    let waits = FilingWaitRepository::new(&connection);
    waits.wait(ids[0], at(9)).await.expect("waits");
    waits.wait(ids[0], at(15)).await.expect("waits again");
    waits.wait(ids[1], at(10)).await.expect("waits");

    waits.settle(&[ids[1]]).await.expect("settled");

    assert_eq!(waits.next_due().await.expect("a read"), Some(at(15)));
    assert!(waits.due(at(12), 10).await.expect("a read").is_empty());
}

#[tokio::test]
async fn a_deleted_message_takes_its_wait_with_it() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let ids = messages(&connection, 1).await;
    let waits = FilingWaitRepository::new(&connection);
    waits.wait(ids[0], at(9)).await.expect("waits");

    postio_storage::sql::execute(
        &connection,
        "DELETE FROM messages WHERE id = ?1",
        [ids[0].get()],
    )
    .await
    .expect("deleted");

    assert_eq!(waits.next_due().await.expect("a read"), None);
}
