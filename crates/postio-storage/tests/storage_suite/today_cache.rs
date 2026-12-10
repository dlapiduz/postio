use postio_model::{MailboxId, Message, MessageId, OrderEvent, OrderId, OrderStatus, Part};
use postio_storage::Connection;
use postio_storage::repository::{
    MessageRepository, OrderRepository, OrderWords, TodayCacheRepository,
};
use postio_storage::test_support;

async fn mail(
    connection: &Connection,
    inbox: MailboxId,
    account: postio_model::AccountId,
) -> MessageId {
    let mut message = Message::new(
        account,
        inbox,
        jiff::Timestamp::from_second(1_780_000_000).unwrap(),
    );
    MessageRepository::new(connection)
        .create(&mut message)
        .await
        .expect("a message")
}

async fn an_order(
    connection: &Connection,
    message: MessageId,
    account: postio_model::AccountId,
) -> OrderId {
    OrderRepository::new(connection)
        .record(&OrderEvent {
            account,
            message,
            thread: None,
            domain: "shop.example.test".to_owned(),
            sent_at: jiff::Timestamp::from_second(1_780_000_000).unwrap(),
            status: OrderStatus::Shipped,
            status_at: postio_model::Found {
                part: Part::Subject,
                span: 0..1,
            },
            number: None,
            arrival: None,
        })
        .await
        .expect("an order")
}

#[tokio::test]
async fn an_order_is_kept_per_model_and_set_so_asking_twice_asks_once() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let one = mail(&connection, inbox, account.id).await;
    let two = mail(&connection, inbox, account.id).await;
    let cache = TodayCacheRepository::new(&connection);

    assert_eq!(cache.ranking("small", &[one, two]).await.unwrap(), None);
    cache.record_ranking("small", &[two, one]).await.unwrap();

    assert_eq!(
        cache.ranking("small", &[one, two]).await.unwrap(),
        Some(vec![two, one]),
        "the same set in any order finds it"
    );
    assert_eq!(cache.ranking("small", &[one]).await.unwrap(), None);
    assert_eq!(cache.ranking("other", &[one, two]).await.unwrap(), None);

    cache.record_ranking("small", &[one]).await.unwrap();
    assert_eq!(
        cache.ranking("small", &[one, two]).await.unwrap(),
        None,
        "only the latest set stays"
    );
}

#[tokio::test]
async fn what_an_order_says_is_kept_with_the_mail_it_was_read_from() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let shipped = mail(&connection, inbox, account.id).await;
    let later = mail(&connection, inbox, account.id).await;
    let order = an_order(&connection, shipped, account.id).await;
    let cache = TodayCacheRepository::new(&connection);
    let words = OrderWords {
        arrival: "arrive on Friday".to_owned(),
        items: "a lamp".to_owned(),
    };

    cache
        .record_reading(order, shipped, "small", &words)
        .await
        .unwrap();

    assert_eq!(
        cache.readings(&[(order, shipped)], "small").await.unwrap(),
        [(order, words.clone())]
    );
    assert!(
        cache
            .readings(&[(order, later)], "small")
            .await
            .unwrap()
            .is_empty(),
        "a newer mail is read again"
    );
    cache.forget_readings().await.unwrap();
    assert!(
        cache
            .readings(&[(order, shipped)], "small")
            .await
            .unwrap()
            .is_empty()
    );
    cache.record_ranking("small", &[shipped]).await.unwrap();
    assert!(cache.any_rankings().await.unwrap());
    cache.forget_rankings().await.unwrap();
    assert!(!cache.any_rankings().await.unwrap());
    assert_eq!(cache.ranking("small", &[shipped]).await.unwrap(), None);
}

#[tokio::test]
async fn readings_batch_in_requested_order_and_any_flags_reflect_contents() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let first_mail = mail(&connection, inbox, account.id).await;
    let second_mail = mail(&connection, inbox, account.id).await;
    let first_order = an_order(&connection, first_mail, account.id).await;
    let second_order = an_order(&connection, second_mail, account.id).await;
    let cache = TodayCacheRepository::new(&connection);

    assert!(!cache.any_rankings().await.unwrap());
    assert!(!cache.any_readings().await.unwrap());
    assert!(cache.readings(&[], "small").await.unwrap().is_empty());

    let w1 = OrderWords {
        arrival: "Friday".to_owned(),
        items: "lamp".to_owned(),
    };
    let w2 = OrderWords {
        arrival: "Monday".to_owned(),
        items: "kettle".to_owned(),
    };
    cache
        .record_reading(first_order, first_mail, "small", &w1)
        .await
        .unwrap();
    cache
        .record_reading(second_order, second_mail, "small", &w2)
        .await
        .unwrap();

    assert!(cache.any_readings().await.unwrap());
    assert_eq!(
        cache
            .readings(
                &[(second_order, second_mail), (first_order, first_mail)],
                "small"
            )
            .await
            .unwrap(),
        [(second_order, w2), (first_order, w1)]
    );

    cache.forget_readings().await.unwrap();
    assert!(!cache.any_readings().await.unwrap());
}

#[tokio::test]
async fn coming_up_cache_stores_events_and_negative_entries_per_model() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let one = mail(&connection, inbox, account.id).await;
    let two = mail(&connection, inbox, account.id).await;
    let three = mail(&connection, inbox, account.id).await;
    let cache = TodayCacheRepository::new(&connection);

    assert!(!cache.any_coming().await.unwrap());
    assert!(cache.coming_cached(&[], "small").await.unwrap().is_empty());

    let event = postio_model::today::ComingUp {
        message: one,
        kind: postio_model::today::ComingKind::Flight,
        title: "Flight to Lisbon".to_owned(),
        start: jiff::Timestamp::from_second(1_780_100_000).unwrap(),
        place: "Gate 4".to_owned(),
        detail: "AA 142".to_owned(),
    };
    cache.record_coming(one, "small", &event).await.unwrap();
    cache.record_no_coming(two, "small").await.unwrap();

    assert!(cache.any_coming().await.unwrap());
    assert_eq!(
        cache
            .coming_cached(&[two, three, one], "small")
            .await
            .unwrap(),
        [(two, None), (one, Some(event))]
    );
    assert!(
        cache
            .coming_cached(&[one, two], "other")
            .await
            .unwrap()
            .is_empty()
    );

    postio_storage::sql::execute(
        &connection,
        "DELETE FROM messages WHERE id = ?1",
        [one.get()],
    )
    .await
    .unwrap();
    assert_eq!(
        cache.coming_cached(&[one, two], "small").await.unwrap(),
        [(two, None)]
    );

    cache.forget_coming().await.unwrap();
    assert!(!cache.any_coming().await.unwrap());
    assert!(
        cache
            .coming_cached(&[two], "small")
            .await
            .unwrap()
            .is_empty()
    );
}
