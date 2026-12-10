use postio_config::FocusConfig;
use postio_model::{AccountId, Flag, MailboxId, MailboxRole, MessageId};
use postio_storage::Connection;
use postio_storage::repository::{
    FilingWaitRepository, FilterDecisionRepository, MailboxRepository, MessageRepository,
    ThreadingRepository,
};
use postio_storage::test_support;

fn at(hour: i8) -> jiff::Timestamp {
    jiff::civil::datetime(2026, 12, 6, hour, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .unwrap()
        .timestamp()
}

async fn shipped(
    connection: &Connection,
    account: AccountId,
    mailbox: MailboxId,
    n: u32,
    flagged: bool,
) -> MessageId {
    let raw = format!(
        "From: Shop <no-reply@shop.example>\r\nTo: Test User <test@example.com>\r\n\
         Message-ID: <shipped-{n}@shop.example>\r\nSubject: Your order {n} has shipped\r\n\r\n\
         On its way.\r\n"
    );
    let mut message =
        postio_model::mime::parse(raw.as_bytes()).into_message(account, mailbox, at(0));
    if flagged {
        message.flags.insert(Flag::Flagged);
    }
    let messages = MessageRepository::new(connection);
    message.id = messages.create(&mut message).await.expect("a message");
    messages
        .set_validation_code(message.id, None, at(0))
        .await
        .expect("checked");
    ThreadingRepository::new(connection, account)
        .thread(&message)
        .await
        .expect("threaded");
    message.id
}

#[tokio::test(flavor = "multi_thread")]
async fn a_due_wait_files_what_is_still_in_the_inbox_and_settles_the_rest() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let mut archive = test_support::mailbox(&connection, &account, "Archive").await;
    archive.role = MailboxRole::Archive;
    MailboxRepository::new(&connection)
        .update(&archive)
        .await
        .expect("archive role");
    let due = shipped(&connection, account.id, inbox, 1, false).await;
    let flagged = shipped(&connection, account.id, inbox, 2, true).await;
    let moved = shipped(&connection, account.id, archive.id, 3, false).await;
    let later = shipped(&connection, account.id, inbox, 4, false).await;
    let waits = FilingWaitRepository::new(&connection);
    for message in [due, flagged, moved] {
        waits
            .wait(message, at(0) + jiff::SignedDuration::from_hours(24))
            .await
            .expect("waits");
    }
    waits
        .wait(later, at(23) + jiff::SignedDuration::from_hours(24))
        .await
        .expect("waits");

    let filed = postio_session::focus::file_waiting(
        &database,
        &FocusConfig::default(),
        at(0) + jiff::SignedDuration::from_hours(25),
    )
    .await
    .expect("a pass");

    assert_eq!(
        filed,
        vec![postio_session::focus::WaitedFiling {
            account: account.id,
            inbox,
            archive: Some(archive.id),
            messages: vec![due],
        }]
    );
    let messages = MessageRepository::new(&connection);
    let mailbox_of = async |id| {
        messages
            .get(id)
            .await
            .expect("a read")
            .expect("it")
            .mailbox_id
    };
    assert_eq!(mailbox_of(due).await, archive.id, "filed");
    assert!(
        FilterDecisionRepository::new(&connection)
            .get(due)
            .await
            .expect("a read")
            .is_some(),
        "with its reason"
    );
    assert_eq!(mailbox_of(flagged).await, inbox, "a flagged message stays");
    assert_eq!(mailbox_of(later).await, inbox, "one not yet due stays");
    assert_eq!(
        waits.next_due().await.expect("a read"),
        Some(at(23) + jiff::SignedDuration::from_hours(24)),
        "only the wait not yet due is left"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pass_with_nothing_due_opens_no_connection() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let later = shipped(&connection, account.id, inbox, 1, false).await;
    FilingWaitRepository::new(&connection)
        .wait(later, at(23))
        .await
        .expect("waits");
    drop(database.read().await.expect("a warm reader"));
    let before = test_support::counting::checkouts();

    let filed = postio_session::focus::file_waiting(&database, &FocusConfig::default(), at(1))
        .await
        .expect("a pass");

    assert!(filed.is_empty());
    assert_eq!(test_support::counting::checkouts(), before);
}
