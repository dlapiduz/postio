use postio_model::{AccountId, MailboxId, MailboxRole, Message, MessageId, Operation};
use postio_storage::Store;
use postio_storage::repository::{
    MailboxRepository, MessageRepository, OperationQueueRepository, QueuedOperation,
};
use postio_storage::test_support;

fn now() -> jiff::Timestamp {
    jiff::civil::datetime(2026, 10, 19, 12, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .unwrap()
        .timestamp()
}

struct World {
    database: Store,
    account: postio_model::Account,
    inbox: MailboxId,
    trash: MailboxId,
}

async fn world() -> World {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let trash = folder(&connection, &account, "Trash", MailboxRole::Trash).await;
    drop(connection);
    World {
        database,
        account,
        inbox,
        trash,
    }
}

async fn folder(
    connection: &postio_storage::Connection,
    account: &postio_model::Account,
    path: &str,
    role: MailboxRole,
) -> MailboxId {
    let mut mailbox = test_support::mailbox(connection, account, path).await;
    mailbox.role = role;
    MailboxRepository::new(connection)
        .update(&mailbox)
        .await
        .expect("role");
    mailbox.id
}

async fn file(
    database: &Store,
    account: AccountId,
    mailbox: MailboxId,
    received: jiff::Timestamp,
) -> MessageId {
    let connection = database.connect().await.expect("checkout");
    let mut message = Message::new(account, mailbox, received);
    MessageRepository::new(&connection)
        .create(&mut message)
        .await
        .expect("filed")
}

async fn coded(
    database: &Store,
    account: AccountId,
    mailbox: MailboxId,
    received: jiff::Timestamp,
) -> MessageId {
    let id = file(database, account, mailbox, received).await;
    let connection = database.connect().await.expect("checkout");
    MessageRepository::new(&connection)
        .set_validation_code(id, Some("483920"), received)
        .await
        .expect("code");
    id
}

async fn mailbox_of(database: &Store, id: MessageId) -> MailboxId {
    let connection = database.connect().await.expect("checkout");
    MessageRepository::new(&connection)
        .get(id)
        .await
        .expect("read")
        .expect("stored")
        .mailbox_id
}

async fn pending(database: &Store, account: AccountId) -> Vec<QueuedOperation> {
    let connection = database.connect().await.expect("checkout");
    OperationQueueRepository::new(&connection)
        .pending(account, now() + jiff::SignedDuration::from_hours(24))
        .await
        .expect("queue")
}

#[tokio::test]
async fn a_code_moves_to_trash_at_exactly_thirty_minutes() {
    let world = world().await;
    let message = coded(&world.database, world.account.id, world.inbox, now()).await;

    let early = now() + jiff::SignedDuration::from_mins(30) - jiff::SignedDuration::from_secs(1);
    let report = postio_session::validation_expiry::run(&world.database, early)
        .await
        .expect("pass");
    assert_eq!(report.moved, 0);
    assert_eq!(
        mailbox_of(&world.database, message).await,
        world.inbox,
        "a second before thirty minutes is kept"
    );

    let due = now() + jiff::SignedDuration::from_mins(30);
    let report = postio_session::validation_expiry::run(&world.database, due)
        .await
        .expect("pass");
    assert_eq!(report.moved, 1);
    assert!(!report.more);
    assert_eq!(mailbox_of(&world.database, message).await, world.trash);
}

#[tokio::test]
async fn a_moved_code_queues_a_delete_never_a_purge() {
    let world = world().await;
    let message = coded(
        &world.database,
        world.account.id,
        world.inbox,
        now() - jiff::SignedDuration::from_hours(1),
    )
    .await;

    let report = postio_session::validation_expiry::run(&world.database, now())
        .await
        .expect("pass");
    assert_eq!(report.moved, 1);

    let queued = pending(&world.database, world.account.id).await;
    assert_eq!(queued.len(), 1, "one operation for the one move");
    assert!(
        matches!(
            queued[0].operation,
            Operation::Delete { from, trash } if from == world.inbox && trash == world.trash
        ),
        "expected a Delete carrying the trash mailbox, got {:?}",
        queued[0].operation
    );
    let connection = world.database.connect().await.expect("checkout");
    let stored = MessageRepository::new(&connection)
        .get(message)
        .await
        .expect("read")
        .expect("stored");
    assert_eq!(stored.mailbox_id, world.trash);
    assert!(
        !stored.sync.deleted_locally,
        "normal Trash retention: the row shows in Trash, a purge would hide it"
    );
}

#[tokio::test]
async fn trash_drafts_and_sent_are_not_expiry() {
    let world = world().await;
    let connection = world.database.connect().await.expect("checkout");
    let drafts = folder(&connection, &world.account, "Drafts", MailboxRole::Drafts).await;
    let sent = folder(&connection, &world.account, "Sent", MailboxRole::Sent).await;
    drop(connection);
    let old = now() - jiff::SignedDuration::from_hours(1);
    let in_trash = coded(&world.database, world.account.id, world.trash, old).await;
    let in_drafts = coded(&world.database, world.account.id, drafts, old).await;
    let in_sent = coded(&world.database, world.account.id, sent, old).await;

    let report = postio_session::validation_expiry::run(&world.database, now())
        .await
        .expect("pass");
    assert_eq!(report.moved, 0);
    assert!(pending(&world.database, world.account.id).await.is_empty());
    for (id, mailbox) in [
        (in_trash, world.trash),
        (in_drafts, drafts),
        (in_sent, sent),
    ] {
        assert_eq!(mailbox_of(&world.database, id).await, mailbox);
    }
}

#[tokio::test]
async fn mail_without_a_code_never_expires() {
    let world = world().await;
    let old = now() - jiff::SignedDuration::from_hours(10);
    let plain = file(&world.database, world.account.id, world.inbox, old).await;
    let checked = file(&world.database, world.account.id, world.inbox, old).await;
    let connection = world.database.connect().await.expect("checkout");
    MessageRepository::new(&connection)
        .set_validation_code(checked, None, old)
        .await
        .expect("checked, no code");
    drop(connection);

    let report = postio_session::validation_expiry::run(&world.database, now())
        .await
        .expect("pass");
    assert_eq!(report.moved, 0);
    assert_eq!(mailbox_of(&world.database, plain).await, world.inbox);
    assert_eq!(mailbox_of(&world.database, checked).await, world.inbox);
}

#[tokio::test]
async fn a_second_pass_at_the_same_time_moves_nothing() {
    let world = world().await;
    coded(
        &world.database,
        world.account.id,
        world.inbox,
        now() - jiff::SignedDuration::from_hours(1),
    )
    .await;
    let first = postio_session::validation_expiry::run(&world.database, now())
        .await
        .expect("pass");
    assert_eq!(first.moved, 1);

    let again = postio_session::validation_expiry::run(&world.database, now())
        .await
        .expect("pass");
    assert_eq!(again.moved, 0);
    assert!(!again.more);
    assert_eq!(
        pending(&world.database, world.account.id).await.len(),
        1,
        "no second delete is queued"
    );
}

/// The app was closed at the deadline: the next pass catches everything overdue, across accounts
/// and across pages, and each account's mail lands in its own Trash.
#[tokio::test]
async fn downtime_catches_up_across_accounts_and_pages() {
    let world = world().await;
    let old = now() - jiff::SignedDuration::from_hours(3);
    let pages = postio_session::validation_expiry::PAGE as usize + 5;
    for _ in 0..pages {
        coded(&world.database, world.account.id, world.inbox, old).await;
    }
    let connection = world.database.connect().await.expect("checkout");
    let receipts = folder(
        &connection,
        &world.account,
        "Receipts",
        MailboxRole::Regular,
    )
    .await;
    let (other, other_inbox) = test_support::account_with_inbox(&connection).await;
    let other_trash = folder(&connection, &other, "Trash", MailboxRole::Trash).await;
    drop(connection);
    let ruled = coded(&world.database, world.account.id, receipts, old).await;
    let foreign = coded(
        &world.database,
        other.id,
        other_inbox,
        now() - jiff::SignedDuration::from_mins(45),
    )
    .await;

    let report = postio_session::validation_expiry::run(&world.database, now())
        .await
        .expect("pass");
    assert_eq!(report.moved, pages + 2, "two pages and the second account");
    assert!(!report.more, "the pass finished");

    let own = pending(&world.database, world.account.id).await;
    assert_eq!(own.len(), pages + 1);
    assert!(
        own.iter().all(|row| matches!(
            row.operation,
            Operation::Delete { trash, .. } if trash == world.trash
        )),
        "every delete names the account's own Trash"
    );
    assert_eq!(mailbox_of(&world.database, ruled).await, world.trash);
    let theirs = pending(&world.database, other.id).await;
    assert_eq!(theirs.len(), 1);
    assert!(
        matches!(theirs[0].operation, Operation::Delete { trash, .. } if trash == other_trash),
        "the other account's delete names its own Trash"
    );
    assert_eq!(mailbox_of(&world.database, foreign).await, other_trash);
}

#[tokio::test]
async fn without_a_trash_nothing_moves_and_nothing_fails() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    drop(connection);
    let message = coded(
        &database,
        account.id,
        inbox,
        now() - jiff::SignedDuration::from_hours(1),
    )
    .await;

    let report = postio_session::validation_expiry::run(&database, now())
        .await
        .expect("no Trash is not an error");
    assert_eq!(report.moved, 0);
    assert_eq!(mailbox_of(&database, message).await, inbox);
    assert!(pending(&database, account.id).await.is_empty());
}
