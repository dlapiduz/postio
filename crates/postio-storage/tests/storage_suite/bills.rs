use postio_model::{AccountId, BillEvent, BillKind, Found, MailboxId, Message, MessageId, Part};
use postio_storage::Connection;
use postio_storage::repository::{BillRepository, MessageRepository};
use postio_storage::test_support;
use postio_storage::test_support::counting::scans;

fn at(day: i8) -> jiff::Timestamp {
    jiff::civil::datetime(2026, 6, day, 9, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .unwrap()
        .timestamp()
}

struct Desk {
    account: AccountId,
    inbox: MailboxId,
}

async fn desk(connection: &Connection) -> Desk {
    let (account, inbox) = test_support::account_with_inbox(connection).await;
    Desk {
        account: account.id,
        inbox,
    }
}

async fn mail(connection: &Connection, desk: &Desk, sent: jiff::Timestamp) -> MessageId {
    let mut message = Message::new(desk.account, desk.inbox, sent);
    MessageRepository::new(connection)
        .create(&mut message)
        .await
        .expect("a message")
}

async fn record(
    connection: &Connection,
    desk: &Desk,
    domain: &str,
    kind: BillKind,
    due: Option<jiff::civil::Date>,
    sent: jiff::Timestamp,
) -> MessageId {
    let message = mail(connection, desk, sent).await;
    BillRepository::new(connection)
        .record(&BillEvent {
            account: desk.account,
            message,
            domain: domain.to_owned(),
            sent_at: sent,
            kind,
            due,
            amount: None,
            at: Found {
                part: Part::Text,
                span: 3..20,
            },
        })
        .await
        .expect("recorded");
    message
}

fn on(day: i8) -> Option<jiff::civil::Date> {
    Some(jiff::civil::date(2026, 7, day))
}

#[tokio::test]
async fn unpaid_bills_come_soonest_due_first_with_their_dates() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let desk = desk(&connection).await;
    let later = record(
        &connection,
        &desk,
        "power.example.test",
        BillKind::Due,
        on(20),
        at(2),
    )
    .await;
    let sooner = record(
        &connection,
        &desk,
        "water.example.test",
        BillKind::Due,
        on(3),
        at(3),
    )
    .await;

    let bills = BillRepository::new(&connection)
        .unpaid(jiff::civil::date(2026, 5, 1), 10)
        .await
        .unwrap();

    assert_eq!(
        bills.iter().map(|bill| bill.message).collect::<Vec<_>>(),
        [sooner, later]
    );
    assert_eq!(bills[0].due, jiff::civil::date(2026, 7, 3));
    assert_eq!(bills[0].domain, "water.example.test");
}

#[tokio::test]
async fn a_later_paid_notice_from_the_same_sender_settles_its_bills_and_no_other() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let desk = desk(&connection).await;
    record(
        &connection,
        &desk,
        "power.example.test",
        BillKind::Due,
        on(20),
        at(2),
    )
    .await;
    let other = record(
        &connection,
        &desk,
        "water.example.test",
        BillKind::Due,
        on(3),
        at(2),
    )
    .await;
    let bills = BillRepository::new(&connection);

    record(
        &connection,
        &desk,
        "power.example.test",
        BillKind::Paid,
        None,
        at(1),
    )
    .await;
    assert_eq!(
        bills
            .unpaid(jiff::civil::date(2026, 5, 1), 10)
            .await
            .unwrap()
            .len(),
        2,
        "a notice from before is no payment"
    );

    record(
        &connection,
        &desk,
        "power.example.test",
        BillKind::Paid,
        None,
        at(5),
    )
    .await;
    assert_eq!(
        bills
            .unpaid(jiff::civil::date(2026, 5, 1), 10)
            .await
            .unwrap()
            .iter()
            .map(|bill| bill.message)
            .collect::<Vec<_>>(),
        [other]
    );
}

#[tokio::test]
async fn a_dismissed_bill_leaves_and_comes_back_and_recording_it_again_keeps_the_dismissal() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let desk = desk(&connection).await;
    let message = record(
        &connection,
        &desk,
        "power.example.test",
        BillKind::Due,
        on(20),
        at(2),
    )
    .await;
    let bills = BillRepository::new(&connection);

    bills.dismiss(message, at(4)).await.unwrap();
    assert!(
        bills
            .unpaid(jiff::civil::date(2026, 5, 1), 10)
            .await
            .unwrap()
            .is_empty()
    );

    bills
        .record(&BillEvent {
            account: desk.account,
            message,
            domain: "power.example.test".to_owned(),
            sent_at: at(2),
            kind: BillKind::Due,
            due: on(21),
            amount: None,
            at: Found {
                part: Part::Text,
                span: 3..20,
            },
        })
        .await
        .unwrap();
    assert!(
        bills
            .unpaid(jiff::civil::date(2026, 5, 1), 10)
            .await
            .unwrap()
            .is_empty(),
        "still dismissed"
    );

    bills.restore(message).await.unwrap();
    let back = bills
        .unpaid(jiff::civil::date(2026, 5, 1), 10)
        .await
        .unwrap();
    assert_eq!(back.len(), 1);
    assert_eq!(
        back[0].due,
        jiff::civil::date(2026, 7, 21),
        "with what it now says"
    );
}

#[tokio::test]
async fn deleting_the_message_takes_the_bill_off_the_list() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let desk = desk(&connection).await;
    let message = record(
        &connection,
        &desk,
        "power.example.test",
        BillKind::Due,
        on(20),
        at(2),
    )
    .await;
    postio_storage::sql::execute(
        &connection,
        "DELETE FROM messages WHERE id = ?1",
        [message.get()],
    )
    .await
    .unwrap();

    assert!(
        BillRepository::new(&connection)
            .unpaid(jiff::civil::date(2026, 5, 1), 10)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn unpaid_since_excludes_stale_overdue_bills() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let desk = desk(&connection).await;
    let _ancient = record(
        &connection,
        &desk,
        "old.example.test",
        BillKind::Due,
        Some(jiff::civil::date(2026, 4, 1)),
        at(1),
    )
    .await;
    let boundary = record(
        &connection,
        &desk,
        "edge.example.test",
        BillKind::Due,
        Some(jiff::civil::date(2026, 5, 2)),
        at(2),
    )
    .await;
    let current = record(
        &connection,
        &desk,
        "power.example.test",
        BillKind::Due,
        on(20),
        at(3),
    )
    .await;

    let bills = BillRepository::new(&connection)
        .unpaid(jiff::civil::date(2026, 5, 2), 10)
        .await
        .unwrap();

    assert_eq!(
        bills.iter().map(|bill| bill.message).collect::<Vec<_>>(),
        [boundary, current]
    );
}

#[tokio::test]
async fn the_paid_lookup_per_bill_seeks_an_index_and_never_scans() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let sql = "SELECT 1 FROM bill_events p
                WHERE p.account_id = ?1 AND p.domain = ?2 AND p.kind = 'paid' AND p.sent_at > ?3";
    assert_eq!(scans(&connection, sql).await, Vec::<String>::new());
}
