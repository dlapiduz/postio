use postio_model::{MailboxId, Message, MessageId};
use postio_storage::Connection;
use postio_storage::repository::{MessageRepository, TodayWhyRepository, WhyLine};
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

fn line(why: &str) -> WhyLine {
    WhyLine {
        why: why.to_owned(),
        quote: "Could you send me the slides?".to_owned(),
    }
}

#[tokio::test]
async fn a_why_is_kept_per_message_and_model_so_asking_twice_asks_once() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let one = mail(&connection, inbox, account.id).await;
    let two = mail(&connection, inbox, account.id).await;
    let whys = TodayWhyRepository::new(&connection);

    whys.record(one, "small-model", &line("Asks for the slides"))
        .await
        .expect("recorded");

    assert_eq!(
        whys.missing(&[one, two], "small-model")
            .await
            .expect("read"),
        [two]
    );
    assert_eq!(
        whys.found(&[one, two], "small-model").await.expect("read"),
        [(one, line("Asks for the slides"))]
    );
    assert_eq!(
        whys.missing(&[one], "another-model").await.expect("read"),
        [one],
        "another model's answer is not this one's"
    );
}

#[tokio::test]
async fn recording_again_replaces_and_clearing_forgets_every_why() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let one = mail(&connection, inbox, account.id).await;
    let whys = TodayWhyRepository::new(&connection);
    whys.record(one, "m", &line("First"))
        .await
        .expect("recorded");
    whys.record(one, "m", &line("Second"))
        .await
        .expect("recorded");
    assert_eq!(
        whys.found(&[one], "m").await.expect("read"),
        [(one, line("Second"))]
    );

    whys.clear().await.expect("cleared");
    assert_eq!(whys.missing(&[one], "m").await.expect("read"), [one]);
}

#[tokio::test]
async fn a_deleted_message_takes_its_why_with_it() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let one = mail(&connection, inbox, account.id).await;
    TodayWhyRepository::new(&connection)
        .record(one, "m", &line("Asks"))
        .await
        .expect("recorded");
    postio_storage::sql::execute(
        &connection,
        "DELETE FROM messages WHERE id = ?1",
        [one.get()],
    )
    .await
    .expect("deleted");
    let rows =
        postio_storage::sql::all(&connection, "SELECT message_id FROM today_why", (), |row| {
            use postio_storage::sql::RowExt as _;
            row.col::<i64>(0)
        })
        .await
        .expect("read");
    assert!(rows.is_empty());
}

#[tokio::test]
async fn found_batches_in_requested_order_and_negative_cache_skips_reasking() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let one = mail(&connection, inbox, account.id).await;
    let two = mail(&connection, inbox, account.id).await;
    let three = mail(&connection, inbox, account.id).await;
    let whys = TodayWhyRepository::new(&connection);

    assert!(!whys.any().await.expect("any"));
    assert!(whys.found(&[], "m").await.expect("empty").is_empty());
    assert!(whys.missing(&[], "m").await.expect("empty").is_empty());

    whys.record(one, "m", &line("First")).await.expect("record");
    whys.record_none(two, "m").await.expect("record_none");
    whys.record(three, "m", &line("Third"))
        .await
        .expect("record");

    assert!(whys.any().await.expect("any"));
    assert_eq!(
        whys.found(&[three, two, one], "m").await.expect("found"),
        [(three, line("Third")), (one, line("First"))]
    );
    assert!(
        whys.missing(&[one, two, three], "m")
            .await
            .expect("missing")
            .is_empty(),
        "negative-cached messages are not missing"
    );

    whys.record(two, "m", &line("Second"))
        .await
        .expect("overwrite");
    assert_eq!(
        whys.found(&[two], "m").await.expect("found"),
        [(two, line("Second"))]
    );

    whys.clear().await.expect("clear");
    assert!(!whys.any().await.expect("empty after clear"));
    whys.record_none(one, "m").await.expect("record_none");
    assert!(whys.any().await.expect("any sees negative entry"));
}
