use jiff::ToSpan;
use postio_model::{
    AccountId, Found, MailboxId, Message, MessageId, OrderEvent, OrderId, OrderNumber, OrderStatus,
    Part, ThreadId,
};
use postio_storage::Connection;
use postio_storage::repository::{MessageRepository, OrderRepository};
use postio_storage::test_support;
use postio_storage::test_support::counting::scans;

fn at(day: i8, hour: i8) -> jiff::Timestamp {
    jiff::civil::datetime(2026, 6, day, hour, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .unwrap()
        .timestamp()
}

struct Shop {
    account: AccountId,
    inbox: MailboxId,
}

async fn shop(connection: &Connection) -> Shop {
    let (account, inbox) = test_support::account_with_inbox(connection).await;
    Shop {
        account: account.id,
        inbox,
    }
}

async fn thread(connection: &Connection, shop: &Shop) -> ThreadId {
    postio_storage::sql::execute(
        connection,
        "INSERT INTO threads (account_id, subject) VALUES (?1, 'a parcel')",
        [shop.account.get()],
    )
    .await
    .expect("a thread");
    ThreadId::new(connection.last_insert_rowid())
}

async fn message(
    connection: &Connection,
    shop: &Shop,
    sent: jiff::Timestamp,
    thread: Option<ThreadId>,
) -> MessageId {
    let mut message = Message::new(shop.account, shop.inbox, sent);
    message.thread_id = thread;
    MessageRepository::new(connection)
        .create(&mut message)
        .await
        .expect("a message")
}

fn event(
    shop: &Shop,
    message: MessageId,
    domain: &str,
    number: Option<&str>,
    status: OrderStatus,
    sent: jiff::Timestamp,
) -> OrderEvent {
    OrderEvent {
        account: shop.account,
        message,
        thread: None,
        domain: domain.to_owned(),
        sent_at: sent,
        status,
        status_at: Found {
            part: Part::Subject,
            span: 5..12,
        },
        number: number.map(|key| OrderNumber {
            key: key.to_owned(),
            at: Found {
                part: Part::Text,
                span: 20..26,
            },
        }),
        arrival: Some("Arriving Monday".to_owned()),
    }
}

async fn record(
    connection: &Connection,
    shop: &Shop,
    domain: &str,
    number: Option<&str>,
    status: OrderStatus,
    sent: jiff::Timestamp,
) -> (OrderId, MessageId) {
    let id = message(connection, shop, sent, None).await;
    let order = OrderRepository::new(connection)
        .record(&event(shop, id, domain, number, status, sent))
        .await
        .expect("recorded");
    (order, id)
}

async fn listed(connection: &Connection, now: jiff::Timestamp) -> Vec<OrderId> {
    let mut ids: Vec<OrderId> = OrderRepository::new(connection)
        .on_the_way(now, 10)
        .await
        .expect("a read")
        .into_iter()
        .map(|order| order.id)
        .collect();
    ids.sort();
    ids
}

#[tokio::test]
async fn mail_from_one_sender_with_one_number_is_one_order_at_its_latest_status() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let shop = shop(&connection).await;

    let (ordered, _) = record(
        &connection,
        &shop,
        "harbor.example.test",
        Some("100482"),
        OrderStatus::Ordered,
        at(8, 9),
    )
    .await;
    let (shipped, shipped_mail) = record(
        &connection,
        &shop,
        "harbor.example.test",
        Some("100482"),
        OrderStatus::Shipped,
        at(9, 7),
    )
    .await;

    assert_eq!(ordered, shipped);
    let orders = OrderRepository::new(&connection)
        .on_the_way(at(9, 12), 10)
        .await
        .expect("a read");
    assert_eq!(orders.len(), 1);
    assert_eq!(orders[0].status, OrderStatus::Shipped);
    assert_eq!(orders[0].status_at, at(9, 7));
    assert_eq!(orders[0].latest, shipped_mail);
    assert_eq!(orders[0].number.as_deref(), Some("100482"));
    assert_eq!(orders[0].domain, "harbor.example.test");
}

#[tokio::test]
async fn a_late_arriving_older_notice_does_not_move_the_order_back() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let shop = shop(&connection).await;
    record(
        &connection,
        &shop,
        "harbor.example.test",
        Some("100482"),
        OrderStatus::OutForDelivery,
        at(11, 6),
    )
    .await;

    record(
        &connection,
        &shop,
        "harbor.example.test",
        Some("100482"),
        OrderStatus::Shipped,
        at(9, 7),
    )
    .await;

    let orders = OrderRepository::new(&connection)
        .on_the_way(at(11, 8), 10)
        .await
        .expect("a read");
    assert_eq!(orders[0].status, OrderStatus::OutForDelivery);
}

#[tokio::test]
async fn the_same_number_from_another_sender_or_account_is_another_order() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let shop = shop(&connection).await;
    let (harbor, _) = record(
        &connection,
        &shop,
        "harbor.example.test",
        Some("100482"),
        OrderStatus::Ordered,
        at(8, 9),
    )
    .await;

    let (lantern, _) = record(
        &connection,
        &shop,
        "lantern.example.test",
        Some("100482"),
        OrderStatus::Ordered,
        at(8, 15),
    )
    .await;
    let (other_number, _) = record(
        &connection,
        &shop,
        "harbor.example.test",
        Some("100517"),
        OrderStatus::Ordered,
        at(10, 11),
    )
    .await;

    assert_ne!(harbor, lantern);
    assert_ne!(harbor, other_number);
    let orders = OrderRepository::new(&connection)
        .on_the_way(at(10, 12), 10)
        .await
        .expect("a read");
    assert_eq!(orders.len(), 3);
}

#[tokio::test]
async fn the_same_key_twice_is_one_order() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let shop = shop(&connection).await;
    let (first, _) = record(
        &connection,
        &shop,
        "harbor.example.test",
        Some("hg-20417"),
        OrderStatus::Ordered,
        at(8, 9),
    )
    .await;
    let (again, _) = record(
        &connection,
        &shop,
        "harbor.example.test",
        Some("hg-20417"),
        OrderStatus::Shipped,
        at(9, 9),
    )
    .await;

    assert!(first.is_assigned());
    assert_eq!(first, again);
}

#[tokio::test]
async fn a_message_with_no_number_joins_the_order_of_its_thread() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let shop = shop(&connection).await;
    let thread = thread(&connection, &shop).await;
    let confirmation = message(&connection, &shop, at(8, 9), Some(thread)).await;
    let orders = OrderRepository::new(&connection);
    let order = orders
        .record(&event(
            &shop,
            confirmation,
            "harbor.example.test",
            Some("100482"),
            OrderStatus::Ordered,
            at(8, 9),
        ))
        .await
        .expect("recorded");

    let delivered = message(&connection, &shop, at(11, 14), Some(thread)).await;
    let mut notice = event(
        &shop,
        delivered,
        "harbor.example.test",
        None,
        OrderStatus::Delivered,
        at(11, 14),
    );
    notice.thread = Some(thread);
    let joined = orders.record(&notice).await.expect("recorded");

    assert_eq!(joined, order);
    let now = orders.on_the_way(at(11, 15), 10).await.expect("a read");
    assert_eq!(now.len(), 1);
    assert_eq!(now[0].status, OrderStatus::Delivered);
    assert_eq!(now[0].number.as_deref(), Some("100482"));
}

#[tokio::test]
async fn a_message_with_no_number_and_no_thread_mate_is_an_order_of_its_own() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let shop = shop(&connection).await;
    let thread = thread(&connection, &shop).await;
    let orders = OrderRepository::new(&connection);

    let first = message(&connection, &shop, at(8, 9), Some(thread)).await;
    let mut notice = event(
        &shop,
        first,
        "harbor.example.test",
        None,
        OrderStatus::Shipped,
        at(8, 9),
    );
    notice.thread = Some(thread);
    let alone = orders.record(&notice).await.expect("recorded");
    let elsewhere = record(
        &connection,
        &shop,
        "harbor.example.test",
        None,
        OrderStatus::Shipped,
        at(9, 9),
    )
    .await
    .0;

    assert_ne!(alone, elsewhere);
    assert_eq!(orders.on_the_way(at(9, 10), 10).await.unwrap().len(), 2);
}

#[tokio::test]
async fn a_numbered_message_in_a_numberless_thread_order_gives_it_its_number() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let shop = shop(&connection).await;
    let thread = thread(&connection, &shop).await;
    let orders = OrderRepository::new(&connection);
    let first = message(&connection, &shop, at(8, 9), Some(thread)).await;
    let mut early = event(
        &shop,
        first,
        "harbor.example.test",
        None,
        OrderStatus::Shipped,
        at(8, 9),
    );
    early.thread = Some(thread);
    let order = orders.record(&early).await.expect("recorded");

    let second = message(&connection, &shop, at(9, 9), Some(thread)).await;
    let mut later = event(
        &shop,
        second,
        "harbor.example.test",
        Some("100482"),
        OrderStatus::OutForDelivery,
        at(9, 9),
    );
    later.thread = Some(thread);

    assert_eq!(orders.record(&later).await.expect("recorded"), order);
    let now = orders.on_the_way(at(9, 10), 10).await.expect("a read");
    assert_eq!(now[0].number.as_deref(), Some("100482"));
}

#[tokio::test]
async fn recording_a_message_again_changes_nothing_but_what_it_now_says() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let shop = shop(&connection).await;
    let orders = OrderRepository::new(&connection);
    let (order, mail) = record(
        &connection,
        &shop,
        "harbor.example.test",
        Some("100482"),
        OrderStatus::Shipped,
        at(9, 7),
    )
    .await;

    let mut again = event(
        &shop,
        mail,
        "harbor.example.test",
        Some("100482"),
        OrderStatus::OutForDelivery,
        at(9, 7),
    );
    again.status_at.span = 1..4;
    assert_eq!(orders.record(&again).await.expect("recorded"), order);

    let events = orders.events(order).await.expect("a read");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].status, OrderStatus::OutForDelivery);
    assert_eq!(events[0].status_at.span, 1..4);
    assert_eq!(orders.on_the_way(at(9, 8), 10).await.unwrap().len(), 1);
}

#[tokio::test]
async fn the_spans_an_event_was_read_from_come_back_as_they_went_in() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let shop = shop(&connection).await;
    let thread = thread(&connection, &shop).await;
    let mail = message(&connection, &shop, at(9, 7), Some(thread)).await;
    let mut sent = event(
        &shop,
        mail,
        "harbor.example.test",
        Some("100482"),
        OrderStatus::Shipped,
        at(9, 7),
    );
    sent.thread = Some(thread);
    let orders = OrderRepository::new(&connection);
    let order = orders.record(&sent).await.expect("recorded");

    assert_eq!(orders.events(order).await.expect("a read"), vec![sent]);

    let without = message(&connection, &shop, at(9, 8), Some(thread)).await;
    let bare = event(
        &shop,
        without,
        "harbor.example.test",
        Some("100482"),
        OrderStatus::OutForDelivery,
        at(9, 8),
    );
    let bare = OrderEvent {
        number: None,
        thread: Some(thread),
        ..bare
    };
    orders.record(&bare).await.expect("recorded");
    let events = orders.events(order).await.expect("a read");
    assert_eq!(events.len(), 2);
    assert_eq!(events[0], bare, "newest first, and no number is none");
}

#[tokio::test]
async fn an_order_leaves_a_day_after_it_is_delivered_or_out_for_delivery() {
    for status in [OrderStatus::Delivered, OrderStatus::OutForDelivery] {
        let database = test_support::memory().await;
        let connection = database.connect().await.expect("checkout");
        let shop = shop(&connection).await;
        record(
            &connection,
            &shop,
            "harbor.example.test",
            Some("100482"),
            status,
            at(11, 14),
        )
        .await;
        let orders = OrderRepository::new(&connection);

        assert_eq!(orders.on_the_way(at(12, 13), 10).await.unwrap().len(), 1);
        assert!(
            orders.on_the_way(at(12, 14), 10).await.unwrap().is_empty(),
            "{status:?}: a day to the minute is gone"
        );
    }
}

#[tokio::test]
async fn a_confirmation_that_says_nothing_of_arrival_is_a_receipt_and_not_on_the_way() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let shop = shop(&connection).await;
    let orders = OrderRepository::new(&connection);
    let mut expected = Vec::new();
    for (number, arrival, then_ships, shown) in [
        ("100001", None, false, false),
        ("100002", Some("Arriving Monday"), false, true),
        ("100003", None, true, true),
    ] {
        let id = message(&connection, &shop, at(8, 9), None).await;
        let confirmed = OrderEvent {
            arrival: arrival.map(str::to_owned),
            ..event(
                &shop,
                id,
                "harbor.example.test",
                Some(number),
                OrderStatus::Ordered,
                at(8, 9),
            )
        };
        let order = orders.record(&confirmed).await.expect("recorded");
        if then_ships {
            let id = message(&connection, &shop, at(8, 10), None).await;
            let shipped = OrderEvent {
                arrival: None,
                ..event(
                    &shop,
                    id,
                    "harbor.example.test",
                    Some(number),
                    OrderStatus::Shipped,
                    at(8, 10),
                )
            };
            orders.record(&shipped).await.expect("recorded");
        }
        if shown {
            expected.push(order);
        }
    }

    assert_eq!(listed(&connection, at(8, 12)).await, expected);
}

#[tokio::test]
async fn a_sender_s_later_unnumbered_notice_closes_its_earlier_unnumbered_order() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let shop = shop(&connection).await;
    let harbor = "harbor.example.test";
    let (shipped, _) = record(
        &connection,
        &shop,
        harbor,
        None,
        OrderStatus::Shipped,
        at(8, 9),
    )
    .await;
    let (numbered, _) = record(
        &connection,
        &shop,
        harbor,
        Some("100482"),
        OrderStatus::Shipped,
        at(8, 9),
    )
    .await;
    let (elsewhere, _) = record(
        &connection,
        &shop,
        "lamps.example.test",
        None,
        OrderStatus::Shipped,
        at(8, 9),
    )
    .await;
    let orders = OrderRepository::new(&connection);

    let (again, _) = record(
        &connection,
        &shop,
        harbor,
        None,
        OrderStatus::Shipped,
        at(9, 9),
    )
    .await;
    let (returning, _) = record(
        &connection,
        &shop,
        harbor,
        None,
        OrderStatus::Returned,
        at(9, 9),
    )
    .await;
    assert_eq!(
        listed(&connection, at(9, 10)).await,
        [shipped, numbered, elsewhere, again],
        "a notice no further along, or of a return, closes nothing"
    );
    let _ = returning;

    let (delivered, _) = record(
        &connection,
        &shop,
        harbor,
        None,
        OrderStatus::Delivered,
        at(9, 12),
    )
    .await;
    assert_eq!(
        listed(&connection, at(9, 13)).await,
        [numbered, elsewhere, delivered],
        "the sender's delivery closes what it had shipped without a number"
    );
    assert_eq!(orders.events(shipped).await.unwrap().len(), 1);
}

#[tokio::test]
async fn an_order_with_no_news_for_thirty_days_leaves_but_its_mail_stays() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let shop = shop(&connection).await;
    let (order, message) = record(
        &connection,
        &shop,
        "harbor.example.test",
        Some("100482"),
        OrderStatus::Shipped,
        at(1, 9),
    )
    .await;
    let orders = OrderRepository::new(&connection);

    assert_eq!(
        orders
            .on_the_way(at(1, 9) + 719_i64.hours(), 10)
            .await
            .unwrap()
            .len(),
        1
    );
    assert!(
        orders
            .on_the_way(at(1, 9) + 720_i64.hours(), 10)
            .await
            .unwrap()
            .is_empty(),
        "thirty days to the minute is gone"
    );
    assert_eq!(
        orders.events(order).await.unwrap().len(),
        1,
        "the order and its mail are kept"
    );
    let _ = message;
}

#[tokio::test]
async fn a_cancelled_or_returned_order_leaves_at_once() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let shop = shop(&connection).await;
    record(
        &connection,
        &shop,
        "harbor.example.test",
        Some("100517"),
        OrderStatus::Cancelled,
        at(10, 11),
    )
    .await;
    record(
        &connection,
        &shop,
        "lantern.example.test",
        Some("77001"),
        OrderStatus::Returned,
        at(10, 12),
    )
    .await;

    record(
        &connection,
        &shop,
        "harbor.example.test",
        Some("100999"),
        OrderStatus::Shipped,
        at(10, 8),
    )
    .await;

    let now = OrderRepository::new(&connection)
        .on_the_way(at(10, 12), 10)
        .await
        .expect("a read");

    let numbers: Vec<_> = now.iter().map(|order| order.number.as_deref()).collect();
    assert_eq!(numbers, [Some("100999")]);
}

#[tokio::test]
async fn a_dismissed_order_leaves_and_comes_back_when_the_dismissal_is_undone() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let shop = shop(&connection).await;
    let (order, _) = record(
        &connection,
        &shop,
        "harbor.example.test",
        Some("100482"),
        OrderStatus::Shipped,
        at(9, 7),
    )
    .await;
    let orders = OrderRepository::new(&connection);

    orders.dismiss(order, at(9, 9)).await.expect("dismissed");
    assert!(orders.on_the_way(at(9, 10), 10).await.unwrap().is_empty());

    record(
        &connection,
        &shop,
        "harbor.example.test",
        Some("100482"),
        OrderStatus::OutForDelivery,
        at(11, 6),
    )
    .await;
    assert!(
        orders.on_the_way(at(11, 7), 10).await.unwrap().is_empty(),
        "later mail does not undo a dismissal"
    );

    orders.restore(order).await.expect("restored");
    let back = orders.on_the_way(at(11, 7), 10).await.unwrap();
    assert_eq!(back.len(), 1);
    assert_eq!(back[0].dismissed_at, None);
}

#[tokio::test]
async fn orders_come_newest_first_and_a_page_at_a_time() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let shop = shop(&connection).await;
    for (number, day) in [("111", 8), ("222", 10), ("333", 9)] {
        record(
            &connection,
            &shop,
            "harbor.example.test",
            Some(number),
            OrderStatus::Shipped,
            at(day, 7),
        )
        .await;
    }
    let orders = OrderRepository::new(&connection);

    let numbers: Vec<_> = orders
        .on_the_way(at(11, 7), 10)
        .await
        .unwrap()
        .into_iter()
        .map(|order| order.number.unwrap())
        .collect();
    assert_eq!(numbers, ["222", "333", "111"]);
    assert_eq!(orders.on_the_way(at(11, 7), 2).await.unwrap().len(), 2);
}

#[tokio::test]
async fn a_delivered_order_leaves_with_its_deleted_notice_and_one_on_its_way_stays() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let shop = Shop {
        account: account.id,
        inbox,
    };
    let mut trash = test_support::mailbox(&connection, &account, "Deleted Messages").await;
    trash.role = postio_model::MailboxRole::Trash;
    postio_storage::repository::MailboxRepository::new(&connection)
        .update(&trash)
        .await
        .expect("a trash folder");
    let (arrived, notice) = record(
        &connection,
        &shop,
        "harbor.example.test",
        Some("100482"),
        OrderStatus::Delivered,
        at(9, 7),
    )
    .await;
    let (coming, dispatch) = record(
        &connection,
        &shop,
        "harbor.example.test",
        Some("100777"),
        OrderStatus::Shipped,
        at(9, 7),
    )
    .await;
    assert_eq!(listed(&connection, at(9, 8)).await, [arrived, coming]);

    for mail in [notice, dispatch] {
        postio_storage::sql::execute(
            &connection,
            "UPDATE messages SET mailbox_id = ?2 WHERE id = ?1",
            [mail.get(), trash.id.get()],
        )
        .await
        .expect("deleted");
    }

    assert_eq!(
        listed(&connection, at(9, 8)).await,
        [coming],
        "a parcel still on its way is watched whatever became of its mail"
    );
}

#[tokio::test]
async fn an_order_carries_the_subject_of_its_latest_mail() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let shop = shop(&connection).await;
    let mut mail = Message::new(shop.account, shop.inbox, at(9, 7));
    mail.subject = Some("Delivered 2 items: Clothing, Swimwear".to_owned());
    let id = MessageRepository::new(&connection)
        .create(&mut mail)
        .await
        .expect("a message");
    OrderRepository::new(&connection)
        .record(&event(
            &shop,
            id,
            "harbor.example.test",
            None,
            OrderStatus::Delivered,
            at(9, 7),
        ))
        .await
        .expect("recorded");

    let orders = OrderRepository::new(&connection)
        .on_the_way(at(9, 8), 10)
        .await
        .expect("a read");

    assert_eq!(
        orders[0].subject.as_deref(),
        Some("Delivered 2 items: Clothing, Swimwear")
    );
}

#[tokio::test]
async fn an_order_stays_when_its_message_was_filtered() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let shop = shop(&connection).await;
    let (_, mail) = record(
        &connection,
        &shop,
        "harbor.example.test",
        Some("100482"),
        OrderStatus::Shipped,
        at(9, 7),
    )
    .await;
    postio_storage::sql::execute(
        &connection,
        "INSERT INTO filter_decisions (message_id, reason, layer, decided_at)
         VALUES (?1, 'shipping', 'senders', 0)",
        [mail.get()],
    )
    .await
    .expect("filtered");

    let now = OrderRepository::new(&connection)
        .on_the_way(at(9, 8), 10)
        .await
        .expect("a read");

    assert_eq!(now.len(), 1);
}

#[tokio::test]
async fn deleting_every_message_of_an_order_takes_the_order_off_the_list() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let shop = shop(&connection).await;
    let (_, mail) = record(
        &connection,
        &shop,
        "harbor.example.test",
        Some("100482"),
        OrderStatus::Shipped,
        at(9, 7),
    )
    .await;
    let orders = OrderRepository::new(&connection);
    assert_eq!(orders.on_the_way(at(9, 8), 10).await.unwrap().len(), 1);

    postio_storage::sql::execute(
        &connection,
        "DELETE FROM messages WHERE id = ?1",
        [mail.get()],
    )
    .await
    .expect("deleted");

    assert!(orders.on_the_way(at(9, 8), 10).await.unwrap().is_empty());
}

#[tokio::test]
async fn rerecording_an_unnumbered_order_with_an_existing_number_merges_into_the_numbered_order() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let shop = shop(&connection).await;
    let orders = OrderRepository::new(&connection);

    let (numbered, first) = record(
        &connection,
        &shop,
        "harbor.example.test",
        Some("100482"),
        OrderStatus::Ordered,
        at(8, 9),
    )
    .await;

    let thread = thread(&connection, &shop).await;
    let second = message(&connection, &shop, at(9, 7), Some(thread)).await;
    let mut unnumbered_ship = event(
        &shop,
        second,
        "harbor.example.test",
        None,
        OrderStatus::Shipped,
        at(9, 7),
    );
    unnumbered_ship.thread = Some(thread);
    let orphan = orders.record(&unnumbered_ship).await.expect("recorded");
    assert_ne!(orphan, numbered);

    let third = message(&connection, &shop, at(10, 6), Some(thread)).await;
    let mut unnumbered_out = event(
        &shop,
        third,
        "harbor.example.test",
        None,
        OrderStatus::OutForDelivery,
        at(10, 6),
    );
    unnumbered_out.thread = Some(thread);
    assert_eq!(
        orders.record(&unnumbered_out).await.expect("recorded"),
        orphan
    );

    let mut backfilled = event(
        &shop,
        second,
        "harbor.example.test",
        Some("100482"),
        OrderStatus::Shipped,
        at(9, 7),
    );
    backfilled.thread = Some(thread);
    let merged = orders.record(&backfilled).await.expect("merged");

    assert_eq!(merged, numbered);
    let active = orders.on_the_way(at(10, 12), 10).await.expect("a read");
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].id, numbered);
    assert_eq!(active[0].status, OrderStatus::OutForDelivery);
    assert_eq!(active[0].latest, third);

    let events = orders.events(numbered).await.expect("events");
    let ids: Vec<_> = events.iter().map(|e| e.message).collect();
    assert_eq!(ids, [third, second, first]);
    assert!(orders.events(orphan).await.expect("orphan").is_empty());
    let order_rows: i64 =
        postio_storage::sql::scalar(&connection, "SELECT count(*) FROM orders", ())
            .await
            .expect("count");
    assert_eq!(order_rows, 1, "orphan order row is deleted");
}

#[tokio::test]
async fn deleting_the_latest_message_falls_back_to_the_earlier_event_and_deleting_all_removes_it() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let shop = shop(&connection).await;
    let (_, first) = record(
        &connection,
        &shop,
        "harbor.example.test",
        Some("100482"),
        OrderStatus::Ordered,
        at(8, 9),
    )
    .await;
    let (_, second) = record(
        &connection,
        &shop,
        "harbor.example.test",
        Some("100482"),
        OrderStatus::Shipped,
        at(9, 7),
    )
    .await;
    let orders = OrderRepository::new(&connection);

    postio_storage::sql::execute(
        &connection,
        "DELETE FROM messages WHERE id = ?1",
        [second.get()],
    )
    .await
    .expect("deleted latest");
    let active = orders.on_the_way(at(9, 8), 10).await.expect("a read");
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].status, OrderStatus::Ordered);
    assert_eq!(active[0].latest, first);

    let (_, third) = record(
        &connection,
        &shop,
        "harbor.example.test",
        Some("100482"),
        OrderStatus::OutForDelivery,
        at(10, 7),
    )
    .await;
    postio_storage::sql::execute(
        &connection,
        "DELETE FROM messages WHERE id IN (?1, ?2)",
        postio_storage::sql::bind![first.get(), third.get()],
    )
    .await
    .expect("deleted all");
    assert!(orders.on_the_way(at(10, 8), 10).await.unwrap().is_empty());
}

#[tokio::test]
async fn gathering_reads_seek_an_index_and_never_scan() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");

    let statements = [
        "SELECT order_id FROM order_events e JOIN messages m ON m.id = e.message_id
          WHERE m.thread_id = ?1 AND m.id != ?2 ORDER BY e.sent_at DESC LIMIT 1",
        "SELECT id FROM orders WHERE account_id = ?1 AND domain = ?2 AND number = ?3",
        "SELECT message_id FROM order_events WHERE order_id = ?1
          ORDER BY sent_at DESC, message_id DESC LIMIT 1",
        OrderRepository::explain_on_the_way(),
    ];
    for sql in statements {
        assert_eq!(scans(&connection, sql).await, Vec::<String>::new(), "{sql}");
    }
}
