use postio_model::{Message, MessageId};
use postio_storage::Connection;
use postio_storage::repository::{
    FilingModelQueueRepository, FilterDecision, FilterDecisionRepository, FilterLayer,
    FilterReason, MessageRepository,
};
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
async fn queued_mail_is_taken_oldest_first_and_goes_once_asked() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let ids = messages(&connection, 3).await;
    let queue = FilingModelQueueRepository::new(&connection);
    queue.queue(&[ids[2]], at(9)).await.expect("queued");
    queue.queue(&[ids[0], ids[1]], at(7)).await.expect("queued");
    queue
        .queue(&[ids[0]], at(12))
        .await
        .expect("queued twice is once");

    assert_eq!(
        queue.take(10).await.expect("a read"),
        vec![ids[0], ids[1], ids[2]]
    );
    assert_eq!(queue.take(1).await.expect("a read"), vec![ids[0]]);

    queue.settle(&[ids[0], ids[1]]).await.expect("settled");
    assert_eq!(queue.take(10).await.expect("a read"), vec![ids[2]]);
    queue.clear().await.expect("cleared");
    assert!(queue.take(10).await.expect("a read").is_empty());
}

#[tokio::test]
async fn restores_are_counted_by_who_filed_the_mail_since_a_day() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let ids = messages(&connection, 5).await;
    let decisions = FilterDecisionRepository::new(&connection);
    for (id, layer, hour) in [
        (ids[0], FilterLayer::Model, 9),
        (ids[1], FilterLayer::Model, 10),
        (ids[2], FilterLayer::Senders, 10),
        (ids[3], FilterLayer::Header, 11),
        (ids[4], FilterLayer::Model, 1),
    ] {
        decisions
            .record(&FilterDecision {
                message: id,
                reason: FilterReason::Promotion,
                source: None,
                layer,
                decided_at: at(hour),
            })
            .await
            .expect("decided");
    }
    decisions
        .restore(ids[0], Some(at(12)))
        .await
        .expect("restored");
    decisions
        .restore(ids[3], Some(at(12)))
        .await
        .expect("restored");
    decisions
        .restore(ids[4], Some(at(12)))
        .await
        .expect("restored");

    let shares = decisions.restores_since(at(8)).await.expect("a read");
    assert_eq!((shares.by_model, shares.model_restored), (2, 1));
    assert_eq!((shares.by_rules, shares.rules_restored), (2, 1));
}
