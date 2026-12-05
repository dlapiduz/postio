use postio_model::{Flag, MailboxRole, Message, MessageId, Operation};
use postio_storage::Connection;
use postio_storage::repository::{
    ExpiryRepository, MailboxRepository, MessageRepository, OperationQueueRepository,
};
use postio_storage::test_support;
use postio_storage::test_support::counting::counted_async;

fn now() -> jiff::Timestamp {
    jiff::civil::datetime(2026, 10, 19, 12, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .unwrap()
        .timestamp()
}

async fn folder(
    connection: &Connection,
    account: &postio_model::Account,
    path: &str,
    role: MailboxRole,
) -> postio_model::MailboxId {
    let mut mailbox = test_support::mailbox(connection, account, path).await;
    mailbox.role = role;
    MailboxRepository::new(connection)
        .update(&mailbox)
        .await
        .expect("role");
    mailbox.id
}

async fn file(
    connection: &Connection,
    account: &postio_model::Account,
    mailbox: postio_model::MailboxId,
    days_old: i64,
    flagged: bool,
) -> MessageId {
    let mut message = Message::new(
        account.id,
        mailbox,
        now() - jiff::SignedDuration::from_hours(24 * days_old),
    );
    if flagged {
        message.flags.insert(Flag::Flagged);
    }
    MessageRepository::new(connection)
        .create(&mut message)
        .await
        .expect("filed")
}

#[tokio::test]
async fn only_old_unflagged_mail_in_the_asked_folder_kind_is_found() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let junk = folder(&connection, &account, "Junk", MailboxRole::Junk).await;
    let trash = folder(&connection, &account, "Trash", MailboxRole::Trash).await;
    let old_junk = file(&connection, &account, junk, 40, false).await;
    file(&connection, &account, junk, 5, false).await;
    file(&connection, &account, junk, 400, true).await;
    file(&connection, &account, trash, 40, false).await;
    file(&connection, &account, inbox, 400, false).await;

    let found = ExpiryRepository::new(&connection)
        .expired_in(
            account.id,
            MailboxRole::Junk,
            now() - jiff::SignedDuration::from_hours(24 * 30),
            100,
        )
        .await
        .expect("read");
    assert_eq!(found.messages, vec![(junk, old_junk)]);
    assert!(!found.more);
}

#[tokio::test]
async fn a_pass_reads_a_page_in_one_statement_oldest_first() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, _) = test_support::account_with_inbox(&connection).await;
    let trash = folder(&connection, &account, "Trash", MailboxRole::Trash).await;
    let oldest = file(&connection, &account, trash, 90, false).await;
    for days in 40..46 {
        file(&connection, &account, trash, days, false).await;
    }
    let expiry = ExpiryRepository::new(&connection);
    let counts = counted_async(|| async {
        let found = expiry
            .expired_in(
                account.id,
                MailboxRole::Trash,
                now() - jiff::SignedDuration::from_hours(24 * 30),
                3,
            )
            .await
            .expect("read");
        assert_eq!(found.messages.len(), 3, "a page, not the folder");
        assert!(found.more);
        assert_eq!(found.messages[0].1, oldest, "oldest first");
    })
    .await;
    assert_eq!(counts.statements, 1);
    assert_eq!(counts.rows, 4, "a page and one to know there is more");
}

#[tokio::test]
async fn purging_hides_the_mail_and_queues_one_purge_each() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, _) = test_support::account_with_inbox(&connection).await;
    let trash = folder(&connection, &account, "Trash", MailboxRole::Trash).await;
    let one = file(&connection, &account, trash, 40, false).await;
    let two = file(&connection, &account, trash, 41, false).await;

    postio_storage::actions::purge(&connection, account.id, trash, &[one, two], now())
        .await
        .expect("purged");

    let found = ExpiryRepository::new(&connection)
        .expired_in(account.id, MailboxRole::Trash, now(), 100)
        .await
        .expect("read");
    assert!(found.messages.is_empty(), "hidden, so not found again");
    let pending = OperationQueueRepository::new(&connection)
        .pending(account.id, now())
        .await
        .expect("queue");
    let purges = pending
        .iter()
        .filter(|row| row.operation == Operation::Purge { mailbox: trash })
        .count();
    assert_eq!(purges, 2);
}

async fn coded(
    connection: &Connection,
    account: &postio_model::Account,
    mailbox: postio_model::MailboxId,
    received_at: jiff::Timestamp,
) -> MessageId {
    let mut message = Message::new(account.id, mailbox, received_at);
    let id = MessageRepository::new(connection)
        .create(&mut message)
        .await
        .expect("filed");
    MessageRepository::new(connection)
        .set_validation(id, Some("483920"), received_at)
        .await
        .expect("checked");
    id
}

#[tokio::test]
async fn only_a_code_at_or_past_the_cutoff_outside_trash_drafts_and_sent_is_due() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let trash = folder(&connection, &account, "Trash", MailboxRole::Trash).await;
    let drafts = folder(&connection, &account, "Drafts", MailboxRole::Drafts).await;
    let sent = folder(&connection, &account, "Sent", MailboxRole::Sent).await;
    let cutoff = now() - jiff::SignedDuration::from_mins(30);
    let due = coded(&connection, &account, inbox, cutoff).await;
    let newer = coded(
        &connection,
        &account,
        inbox,
        cutoff + jiff::SignedDuration::from_secs(1),
    )
    .await;
    let ordinary = {
        let mut message = Message::new(account.id, inbox, cutoff);
        MessageRepository::new(&connection)
            .create(&mut message)
            .await
            .expect("ordinary")
    };
    let already_deleted = coded(&connection, &account, inbox, cutoff).await;
    MessageRepository::new(&connection)
        .set_deleted_locally(&[already_deleted], true)
        .await
        .expect("deleted");
    coded(&connection, &account, trash, cutoff).await;
    coded(&connection, &account, drafts, cutoff).await;
    coded(&connection, &account, sent, cutoff).await;

    let found = ExpiryRepository::new(&connection)
        .validation_codes_due(account.id, cutoff, None, 100)
        .await
        .expect("read");
    let ids: Vec<MessageId> = found
        .by_mailbox
        .iter()
        .flat_map(|(_, ids)| ids.iter().copied())
        .collect();
    assert_eq!(
        ids,
        vec![due],
        "only the code at the boundary, not newer or ordinary"
    );
    assert!(!found.more);
    assert_ne!(due, newer);
    assert_ne!(due, ordinary);
}

#[tokio::test]
async fn a_due_page_is_one_statement_and_pages_by_its_cursor() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let cutoff = now() - jiff::SignedDuration::from_mins(30);
    for second in 0..5 {
        coded(
            &connection,
            &account,
            inbox,
            cutoff - jiff::SignedDuration::from_secs(10 - second),
        )
        .await;
    }
    let expiry = ExpiryRepository::new(&connection);
    let first = counted_async(|| async {
        let page = expiry
            .validation_codes_due(account.id, cutoff, None, 2)
            .await
            .expect("first");
        assert_eq!(page.by_mailbox[0].1.len(), 2);
    })
    .await;
    assert_eq!(first.statements, 1);
    assert_eq!(first.rows, 3, "a page and one to know there is more");
    let page = expiry
        .validation_codes_due(account.id, cutoff, None, 2)
        .await
        .expect("first");
    assert_eq!(page.by_mailbox[0].1.len(), 2);
    assert!(page.more);
    let next = expiry
        .validation_codes_due(account.id, cutoff, page.next_after, 2)
        .await
        .expect("next");
    let first_ids: Vec<MessageId> = page
        .by_mailbox
        .iter()
        .flat_map(|(_, ids)| ids.iter().copied())
        .collect();
    let next_ids: Vec<MessageId> = next
        .by_mailbox
        .iter()
        .flat_map(|(_, ids)| ids.iter().copied())
        .collect();
    assert!(
        first_ids.iter().all(|id| !next_ids.contains(id)),
        "no overlap"
    );
}
