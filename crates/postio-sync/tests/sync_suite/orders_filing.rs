use std::sync::Arc;

use postio_account::backend::{AppendMessage, MailBackend, MockBackend, MockMailbox};
use postio_account::cancel::CancelToken;
use postio_classify::{Facts, Layer, Outcome, Reason, ReasonKind};
use postio_model::test_corpus;
use postio_model::{Account, Mailbox, MailboxRole, Message, OrderStatus, UidValidity};
use postio_storage::repository::{MessageRepository, OrderRepository};
use postio_storage::test_support;
use postio_storage::{Checkout, Connection};
use postio_sync::{
    Classifier, FiledMessage, FilingPass, FocusFiling, Outcome as Pass, resync_mailbox_filing,
    sync_mailbox,
};

const INBOX: &str = "INBOX";

#[derive(Debug)]
struct FilesEverything;

impl Classifier for FilesEverything {
    fn at_filing(&self, filed: &FiledMessage<'_>, _: &dyn Facts) -> Outcome {
        if filed.role != MailboxRole::Inbox {
            return Outcome::default();
        }
        Outcome {
            filter: Some(Reason {
                kind: ReasonKind::Notification,
                source: None,
                layer: Layer::Header,
                waits_until: None,
            }),
            ..Outcome::default()
        }
    }
}

struct World {
    backend: MockBackend,
    _database: postio_storage::Store,
    connection: Checkout,
    account: Account,
    inbox: Mailbox,
}

async fn world() -> World {
    let backend = MockBackend::builder()
        .mailbox(MockMailbox::new(INBOX).uid_validity(UidValidity::new(1_707_000_000)))
        .mailbox(MockMailbox::new("Archive").uid_validity(UidValidity::new(1_707_000_000)))
        .build();
    backend.connect().await.expect("connect");
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let account = test_support::account(&connection).await;
    let inbox = test_support::mailbox(&connection, &account, INBOX).await;
    test_support::mailbox(&connection, &account, "Archive").await;
    sync_mailbox(&connection, &backend, &inbox, &CancelToken::new(), |_| {})
        .await
        .expect("the first sync");
    World {
        backend,
        _database: database,
        connection,
        account,
        inbox,
    }
}

impl World {
    async fn deliver(&self, fixture: &str) {
        let raw = test_corpus::load(fixture).bytes().to_vec();
        self.backend
            .append(INBOX, &AppendMessage::new(raw))
            .await
            .expect("deliver");
    }

    async fn pass(&self, filing: &dyn FilingPass) {
        let outcome = resync_mailbox_filing(
            &self.connection,
            &self.backend,
            &self.inbox,
            Some(filing),
            &CancelToken::new(),
            |_| {},
        )
        .await
        .expect("an incremental pass");
        assert!(matches!(outcome, Pass::Incremental { .. }), "{outcome:?}");
    }

    async fn on_the_way(&self, day: i8, hour: i8) -> Vec<postio_model::Order> {
        let now = jiff::civil::datetime(2026, 6, day, hour, 0, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .unwrap()
            .timestamp();
        OrderRepository::new(&self.connection)
            .on_the_way(now, 20)
            .await
            .expect("a read")
    }
}

#[tokio::test]
async fn one_orders_life_arrives_as_one_order_at_its_last_word() {
    let world = world().await;
    for fixture in [
        "order-confirmation",
        "order-shipped",
        "order-out-for-delivery",
        "order-delivered",
    ] {
        world.deliver(fixture).await;
    }

    world.pass(&FocusFiling::default()).await;

    let orders = world.on_the_way(11, 15).await;
    assert_eq!(orders.len(), 1, "{orders:?}");
    assert_eq!(orders[0].status, OrderStatus::Delivered);
    assert_eq!(orders[0].number.as_deref(), Some("100482"));
    assert_eq!(orders[0].domain, "harbor.example.test");
    assert_eq!(orders[0].account, world.account.id);
    let events = OrderRepository::new(&world.connection)
        .events(orders[0].id)
        .await
        .expect("a read");
    assert_eq!(
        events.len(),
        4,
        "the delivery with no number joined by thread"
    );
}

#[tokio::test]
async fn the_same_number_at_two_merchants_is_two_orders() {
    let world = world().await;
    world.deliver("order-confirmation").await;
    world.deliver("order-same-number-other-merchant").await;

    world.pass(&FocusFiling::default()).await;

    let domains: Vec<String> = postio_storage::sql::all(
        &world.connection,
        "SELECT domain FROM orders WHERE number = '100482' ORDER BY domain",
        (),
        |row| postio_storage::sql::RowExt::col(row, 0),
    )
    .await
    .expect("a read");
    assert_eq!(domains, ["harbor.example.test", "lantern.example.test"]);
}

#[tokio::test]
async fn a_cancelled_order_is_recorded_and_already_gone() {
    let world = world().await;
    world.deliver("order-cancelled").await;
    world.deliver("order-shipped").await;

    world.pass(&FocusFiling::default()).await;

    let numbers: Vec<_> = world
        .on_the_way(10, 12)
        .await
        .into_iter()
        .map(|order| order.number)
        .collect();
    assert_eq!(numbers, [Some("100482".to_owned())]);
}

#[tokio::test]
async fn filtered_mail_still_counts_toward_its_order() {
    let world = world().await;
    world.deliver("order-shipped").await;
    let filing = FocusFiling::with_classifier(Arc::new(FilesEverything));

    world.pass(&filing).await;
    let messages = postio_storage::repository::MessageRepository::new(&world.connection);
    let now = jiff::Timestamp::now();
    let pending: Vec<postio_model::MessageId> = postio_storage::sql::all(
        &world.connection,
        "SELECT id FROM messages WHERE auto_filing_pending = 1 ORDER BY id LIMIT 500",
        (),
        |row| {
            use postio_storage::sql::RowExt as _;
            Ok(postio_model::MessageId::new(row.col(0)?))
        },
    )
    .await
    .expect("pending");
    let mut rows = Vec::new();
    for id in pending {
        messages
            .set_validation_code(id, None, now)
            .await
            .expect("checked");
        rows.push(messages.get(id).await.expect("a read").expect("message"));
    }
    let filed: Vec<postio_sync::FiledMessage<'_>> = rows
        .iter()
        .map(|row| postio_sync::FiledMessage {
            message: row,
            thread: row.thread_id,
            role: postio_model::MailboxRole::Inbox,
        })
        .collect();
    filing
        .file_away(&world.connection, &filed)
        .await
        .expect("resumed filing");

    let in_inbox = postio_storage::sql::scalar(
        &world.connection,
        "SELECT count(*) FROM messages WHERE mailbox_id = ?1",
        [world.inbox.id.get()],
    )
    .await
    .expect("a read");
    assert_eq!(in_inbox, 0, "the pass filed the notice away");
    assert_eq!(world.on_the_way(9, 8).await.len(), 1);
}

#[tokio::test]
async fn mail_that_is_not_about_an_order_records_nothing() {
    let world = world().await;
    world.deliver("plain-text-simple").await;
    world.deliver("html-newsletter").await;
    world.deliver("order-shipped").await;

    world.pass(&FocusFiling::default()).await;

    let events =
        postio_storage::sql::scalar(&world.connection, "SELECT count(*) FROM order_events", ())
            .await
            .expect("a read");
    assert_eq!(events, 1, "only the shipping notice");
}

#[tokio::test]
async fn mail_in_sent_or_junk_is_not_an_order_but_the_same_mail_in_an_ordinary_folder_is() {
    let world = world().await;
    let mut seen = Vec::new();
    for folder in ["Sent", "Junk", "Elsewhere"] {
        let folder = test_support::mailbox(&world.connection, &world.account, folder).await;
        let mut copy = test_corpus::load("order-shipped").parse();
        copy.account_id = world.account.id;
        copy.mailbox_id = folder.id;
        let id = MessageRepository::new(&world.connection)
            .create(&mut copy)
            .await
            .expect("stored");
        let stored: Message = MessageRepository::new(&world.connection)
            .get(id)
            .await
            .expect("a read")
            .expect("the message");
        let filed = FiledMessage {
            message: &stored,
            thread: None,
            role: folder.role,
        };

        FocusFiling::default()
            .file(&world.connection as &Connection, &[filed])
            .await
            .expect("filed");
        seen.push((folder.role, world.on_the_way(9, 8).await.len()));
    }

    assert_eq!(
        seen,
        [
            (MailboxRole::Sent, 0),
            (MailboxRole::Junk, 0),
            (MailboxRole::Regular, 1)
        ]
    );
}
