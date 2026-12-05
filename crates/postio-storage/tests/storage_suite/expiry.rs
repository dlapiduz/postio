use postio_model::{AccountId, Flag, MailboxId, MailboxRole, Message, MessageId, Operation};
use postio_storage::Connection;
use postio_storage::repository::{
    ExpiryRepository, MailboxRepository, MessageRepository, OperationQueueRepository,
};
use postio_storage::test_support;
use postio_storage::test_support::counting::{counted_async, unbounded};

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

fn at(minutes_ago: i64) -> jiff::Timestamp {
    now() - jiff::SignedDuration::from_mins(minutes_ago)
}

/// A code message received `minutes_ago`, with its code already detected.
async fn coded(
    connection: &Connection,
    account: &postio_model::Account,
    mailbox: MailboxId,
    minutes_ago: i64,
) -> MessageId {
    let mut message = Message::new(account.id, mailbox, at(minutes_ago));
    let id = MessageRepository::new(connection)
        .create(&mut message)
        .await
        .expect("filed");
    MessageRepository::new(connection)
        .set_validation_code(id, Some("483920"), at(minutes_ago))
        .await
        .expect("code");
    id
}

async fn due(
    connection: &Connection,
    account: AccountId,
    trash: MailboxId,
    cutoff: jiff::Timestamp,
    limit: u32,
) -> postio_storage::repository::Expired {
    ExpiryRepository::new(connection)
        .validation_codes_due(account, trash, cutoff, limit)
        .await
        .expect("read")
}

/// Exactly 30 minutes is due; a millisecond younger is not. The feature's timer is the received
/// time, so a code detected late does not move the boundary.
#[tokio::test]
async fn a_code_is_due_at_exactly_thirty_minutes() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let trash = folder(&connection, &account, "Trash", MailboxRole::Trash).await;
    let edge = coded(&connection, &account, inbox, 30).await;
    coded(&connection, &account, inbox, 29).await;
    let mut younger = Message::new(
        account.id,
        inbox,
        at(30) + jiff::SignedDuration::from_millis(1),
    );
    let younger = {
        let id = MessageRepository::new(&connection)
            .create(&mut younger)
            .await
            .expect("filed");
        MessageRepository::new(&connection)
            .set_validation_code(id, Some("483920"), at(0))
            .await
            .expect("code");
        id
    };

    let found = due(&connection, account.id, trash, at(30), 100).await;
    assert_eq!(found.messages, vec![(inbox, edge)]);
    assert!(!found.more);

    let all = due(&connection, account.id, trash, at(0), 100).await;
    assert!(
        all.messages.iter().any(|(_, id)| *id == younger),
        "a later cutoff includes it"
    );
}

#[tokio::test]
async fn only_coded_mail_outside_trash_drafts_sent_and_outbox_is_due() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let archive = folder(&connection, &account, "Archive", MailboxRole::Archive).await;
    let junk = folder(&connection, &account, "Junk", MailboxRole::Junk).await;
    let trash = folder(&connection, &account, "Trash", MailboxRole::Trash).await;
    let drafts = folder(&connection, &account, "Drafts", MailboxRole::Drafts).await;
    let sent = folder(&connection, &account, "Sent", MailboxRole::Sent).await;
    let inbox_code = coded(&connection, &account, inbox, 60).await;
    let archive_code = coded(&connection, &account, archive, 60).await;
    let junk_code = coded(&connection, &account, junk, 60).await;
    coded(&connection, &account, trash, 60).await;
    coded(&connection, &account, drafts, 60).await;
    coded(&connection, &account, sent, 60).await;
    let mut plain = Message::new(account.id, inbox, at(600));
    MessageRepository::new(&connection)
        .create(&mut plain)
        .await
        .expect("non-code");
    // On its way out, wherever it is filed: the Outbox is a `send_state`, not a folder (ADR 0036).
    let outbox_id = coded(&connection, &account, inbox, 60).await;
    connection
        .execute(
            "UPDATE messages SET send_state = 'queued' WHERE id = ?1",
            [outbox_id.get()],
        )
        .await
        .expect("queued send");
    let deleted = coded(&connection, &account, inbox, 60).await;
    MessageRepository::new(&connection)
        .set_deleted_locally(&[deleted], true)
        .await
        .expect("deleted");

    let found = due(&connection, account.id, trash, at(30), 100).await;
    assert_eq!(
        found.messages,
        vec![
            (inbox, inbox_code),
            (archive, archive_code),
            (junk, junk_code)
        ],
        "Trash/Drafts/Sent/Outbox, non-code and deleted rows are not expiry's"
    );
    assert!(!found.more);
}

#[tokio::test]
async fn a_code_the_person_moved_out_of_the_inbox_is_not_due() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let archive = folder(&connection, &account, "Archive", MailboxRole::Archive).await;
    let trash = folder(&connection, &account, "Trash", MailboxRole::Trash).await;
    let receipts = folder(&connection, &account, "Receipts", MailboxRole::Regular).await;
    let kept = coded(&connection, &account, inbox, 60).await;
    let moved = coded(&connection, &account, archive, 60).await;
    let explicit = coded(&connection, &account, receipts, 60).await;
    let messages = MessageRepository::new(&connection);
    messages
        .set_validation_user_moved(moved, true)
        .await
        .expect("user moved");

    let found = due(&connection, account.id, trash, at(30), 100).await;
    assert_eq!(
        found.messages,
        vec![(inbox, kept), (receipts, explicit)],
        "a person's own move is left alone; an explicitly ruled folder still expires"
    );
}

/// The account's Trash is named by id, not only by the `trash` role: a folder the server never
/// marked is still where its coded mail is left alone.
#[tokio::test]
async fn a_message_already_in_the_accounts_trash_is_not_due() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let bin = folder(&connection, &account, "Bin", MailboxRole::Regular).await;
    coded(&connection, &account, bin, 60).await;
    let elsewhere = coded(&connection, &account, inbox, 60).await;

    let found = due(&connection, account.id, bin, at(30), 100).await;
    assert_eq!(found.messages, vec![(inbox, elsewhere)]);
}

#[tokio::test]
async fn due_pages_are_one_statement_and_bounded() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let trash = folder(&connection, &account, "Trash", MailboxRole::Trash).await;
    let mut oldest = MessageId::UNASSIGNED;
    for n in 0..7 {
        let id = coded(&connection, &account, inbox, 60 + n).await;
        if n == 6 {
            oldest = id;
        }
    }
    let expiry = ExpiryRepository::new(&connection);
    let counts = counted_async(|| async {
        let found = expiry
            .validation_codes_due(account.id, trash, at(30), 3)
            .await
            .expect("read");
        assert_eq!(found.messages.len(), 3, "a page, not every due row");
        assert!(found.more);
        assert_eq!(found.messages[0].1, oldest, "oldest first");
    })
    .await;
    assert_eq!(counts.statements, 1);
    assert_eq!(counts.rows, 4, "a page and one to know there is more");
}

/// The plan seeks the code index rather than walking the account's mail, and a page is one
/// statement. The partial index is named explicitly because this engine will not choose a partial
/// index on its own.
#[tokio::test]
async fn the_due_read_uses_the_code_index() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    coded(&connection, &account, inbox, 60).await;
    let query = postio_storage::repository::ExpiryRepository::validation_codes_query();
    assert!(
        query.contains("idx_messages_validation_expiry"),
        "the read must name the index the planner will not choose: {query}"
    );
    let plan = test_support::plan(&connection, query).await;
    assert!(
        plan.contains("idx_messages_validation_expiry"),
        "the due read seeks the code index. It plans as:\n{plan}"
    );
    let scans = unbounded(
        &connection,
        query,
        postio_storage::test_support::counting::GROWING_TABLES,
    )
    .await;
    assert!(
        scans.is_empty(),
        "the due read must not walk a growing table: {scans:?}\n{plan}"
    );
}
