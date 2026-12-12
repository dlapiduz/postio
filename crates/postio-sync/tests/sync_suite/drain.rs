use postio_account::backend::{Fault, MailBackend, MockBackend, MockMailbox, MockMessage, UidSet};
use postio_model::{
    AccountId, Flag, FlagSet, MailboxId, Message, MessageId, Operation, OperationState,
    OperationTarget, Uid, UidValidity,
};
use postio_storage::Connection;
use postio_storage::repository::{
    MailboxRepository, MessageRepository, OperationQueueRepository, QueuedOperation,
};
use postio_storage::test_support;
use postio_sync::{DrainReport, Drainer, FailedOperation, RetryPolicy};

const INBOX: &str = "INBOX";
const ARCHIVE: &str = "Archive";
const TRASH: &str = "Deleted Messages";

fn at(hour: u32) -> jiff::Timestamp {
    jiff::civil::datetime(2026, 3, 1, hour as i8, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .unwrap()
        .timestamp()
}

fn flags(raw: &str) -> FlagSet {
    raw.split_whitespace().map(Flag::parse).collect()
}

const RAW: &[u8] = b"From: Ada Lovelace <ada@example.com>\r\n\
                      Subject: Analytical engine\r\n\r\nNotes.\r\n";

async fn server() -> MockBackend {
    let backend = MockBackend::builder()
        .mailbox(
            MockMailbox::new(INBOX)
                .uid_validity(UidValidity::new(1_707_000_000))
                .message(MockMessage::new(
                    b"From: Ada Lovelace <ada@example.com>\r\n\
                      Subject: Analytical engine\r\n\r\nNotes.\r\n"
                        .to_vec(),
                )),
        )
        .mailbox(MockMailbox::new(ARCHIVE))
        .mailbox(MockMailbox::new(TRASH))
        .build();
    backend.connect().await.expect("connect");
    backend
}

struct Local {
    account: AccountId,
    inbox: MailboxId,
    archive: MailboxId,
    trash: MailboxId,
    message: MessageId,
}

async fn local(connection: &Connection) -> Local {
    let account = test_support::account(connection).await;
    let inbox = test_support::mailbox(connection, &account, INBOX).await.id;
    let archive = test_support::mailbox(connection, &account, ARCHIVE)
        .await
        .id;
    let trash = test_support::mailbox(connection, &account, TRASH).await.id;

    let mut message = Message::new(account.id, inbox, at(8));
    message.size = RAW.len() as u64;
    message.server.uid = Some(Uid::new(1));
    message.server.uid_validity = Some(UidValidity::new(1_707_000_000));
    message.server.remote_id = Some(postio_model::RemoteId::new("1707000000:1"));
    let message = MessageRepository::new(connection)
        .create(&mut message)
        .await
        .expect("create the message");

    Local {
        account: account.id,
        inbox,
        archive,
        trash,
        message,
    }
}

async fn enqueue(
    connection: &Connection,
    local: &Local,
    operation: Operation,
    when: jiff::Timestamp,
) {
    OperationQueueRepository::new(connection)
        .enqueue(
            local.account,
            OperationTarget::Message(local.message),
            &operation,
            when,
        )
        .await
        .expect("enqueue");
}

async fn rows(connection: &Connection, account: AccountId) -> Vec<QueuedOperation> {
    let queue = OperationQueueRepository::new(connection);
    let mut all = Vec::new();
    let mut id = 1;
    while let Some(row) = queue
        .get(postio_model::OperationId::new(id))
        .await
        .expect("get")
    {
        all.push(row);
        id += 1;
    }
    all.retain(|row| row.account_id == account);
    all
}

async fn server_flags(backend: &MockBackend, mailbox: &str, uid: u32) -> Option<FlagSet> {
    backend
        .fetch_headers(
            mailbox,
            &UidSet::single(Uid::new(uid)),
            None,
            &postio_account::cancel::CancelToken::new(),
        )
        .await
        .expect("fetch")
        .into_iter()
        .next()
        .map(|message| message.flags)
}

async fn count(backend: &MockBackend, mailbox: &str) -> usize {
    backend.status(mailbox).await.expect("status").exists as usize
}

#[tokio::test]
async fn an_empty_queue_is_an_idle_pass() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let local = local(&connection).await;
    let backend = server().await;

    let report = Drainer::new(&backend)
        .drain(&connection, local.account, at(9))
        .await
        .expect("drain");

    assert!(report.is_idle());
    assert_eq!(report, DrainReport::default());
}

#[tokio::test]
async fn a_flag_change_queued_offline_reaches_the_server_on_the_next_pass() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let local = local(&connection).await;
    let backend = server().await;

    enqueue(
        &connection,
        &local,
        Operation::SetFlags {
            flags: flags("\\Seen"),
        },
        at(9),
    )
    .await;

    let report = Drainer::new(&backend)
        .drain(&connection, local.account, at(10))
        .await
        .expect("drain");

    assert_eq!(report.applied, 1);
    assert!(report.failed.is_empty());
    assert!(
        server_flags(&backend, INBOX, 1)
            .await
            .expect("the message")
            .is_seen()
    );
    assert_eq!(
        rows(&connection, local.account).await[0].state,
        OperationState::Done
    );
}

#[tokio::test]
async fn a_queue_of_offline_actions_applies_in_order() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let local = local(&connection).await;
    let backend = server().await;

    enqueue(
        &connection,
        &local,
        Operation::SetFlags {
            flags: flags("\\Seen"),
        },
        at(9),
    )
    .await;
    enqueue(
        &connection,
        &local,
        Operation::SetFlags {
            flags: flags("\\Flagged"),
        },
        at(9),
    )
    .await;
    enqueue(
        &connection,
        &local,
        Operation::Move {
            from: local.inbox,
            to: local.archive,
        },
        at(9),
    )
    .await;

    let report = Drainer::new(&backend)
        .drain(&connection, local.account, at(10))
        .await
        .expect("drain");

    assert_eq!(report.applied, 3, "all three rows settled");
    assert_eq!(report.settled(), 3);
    assert_eq!(count(&backend, INBOX).await, 0);
    assert_eq!(count(&backend, ARCHIVE).await, 1);

    let archived = server_flags(&backend, ARCHIVE, 1)
        .await
        .expect("the message");
    assert!(
        archived.is_seen() && archived.is_flagged(),
        "the flags were applied before the move, as the user did them"
    );
}

#[tokio::test]
async fn a_flag_set_before_an_archive_reaches_the_server_with_the_message() {
    // Through the app's verbs: the archive clears the row's server coordinates, so a flag change
    // queued ahead must address the message where it was queued.
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let local = local(&connection).await;
    let backend = server().await;
    let row = MessageRepository::new(&connection)
        .get(local.message)
        .await
        .expect("a read")
        .expect("the message");

    postio_storage::actions::set_flag(
        &connection,
        local.account,
        &[&row],
        &Flag::Seen,
        true,
        at(9),
    )
    .await
    .expect("read");
    postio_storage::actions::relocate(
        &connection,
        local.account,
        &[(local.inbox, vec![local.message])].into_iter().collect(),
        local.archive,
        postio_storage::actions::Relocation::Move,
        at(9),
    )
    .await
    .expect("archived");

    let report = Drainer::new(&backend)
        .drain(&connection, local.account, at(10))
        .await
        .expect("drain");

    assert_eq!(report.applied, 2, "both reached the server: {report:?}");
    let archived = server_flags(&backend, ARCHIVE, 1)
        .await
        .expect("the message, archived");
    assert!(archived.is_seen(), "and it arrived read");
}

#[tokio::test]
async fn redundant_work_never_reaches_the_server() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let local = local(&connection).await;
    let backend = server().await;

    enqueue(
        &connection,
        &local,
        Operation::Move {
            from: local.inbox,
            to: local.archive,
        },
        at(9),
    )
    .await;
    enqueue(
        &connection,
        &local,
        Operation::Move {
            from: local.archive,
            to: local.inbox,
        },
        at(9),
    )
    .await;

    let before = backend.calls();
    let report = Drainer::new(&backend)
        .drain(&connection, local.account, at(10))
        .await
        .expect("drain");

    assert_eq!(report.coalesced, 2);
    assert_eq!(report.applied, 0);
    assert_eq!(
        count(&backend, ARCHIVE).await,
        0,
        "the message never visited the archive on the server"
    );
    assert!(
        backend.calls() - before <= 2,
        "one CAPABILITY and one STATUS, no MOVE"
    );
    for row in rows(&connection, local.account).await {
        assert_eq!(row.state, OperationState::Done, "and both rows are settled");
    }
}

#[tokio::test]
async fn a_delete_moves_the_message_to_the_trash() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let local = local(&connection).await;
    let backend = server().await;

    enqueue(
        &connection,
        &local,
        Operation::Delete {
            from: local.inbox,
            trash: local.trash,
        },
        at(9),
    )
    .await;

    let report = Drainer::new(&backend)
        .drain(&connection, local.account, at(10))
        .await
        .expect("drain");

    assert_eq!(report.applied, 1);
    assert_eq!(count(&backend, TRASH).await, 1);
    assert_eq!(count(&backend, INBOX).await, 0);
}

#[tokio::test]
async fn a_message_deleted_remotely_settles_the_operation_and_asks_for_a_resync() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let local = local(&connection).await;
    let backend = server().await;

    backend
        .move_messages(
            INBOX,
            &[postio_model::RemoteId::new("1707000000:1")],
            ARCHIVE,
        )
        .await
        .expect("the other client's move");

    enqueue(
        &connection,
        &local,
        Operation::SetFlags {
            flags: flags("\\Seen"),
        },
        at(9),
    )
    .await;

    let report = Drainer::new(&backend)
        .drain(&connection, local.account, at(10))
        .await
        .expect("drain");

    assert_eq!(report.obsolete, 1, "there was nothing there to flag");
    assert_eq!(report.applied, 0);
    assert!(
        report.failed.is_empty(),
        "the user did nothing wrong; this is not an error to show them"
    );
    assert_eq!(
        report.needs_resync,
        vec![local.inbox],
        "the local row disagrees with the server, so the mailbox is stale"
    );

    let row = &rows(&connection, local.account).await[0];
    assert_eq!(row.state, OperationState::Done);
    assert!(
        row.last_error
            .as_deref()
            .is_some_and(|note| note.contains("no longer in that mailbox")),
        "and why, for the bug report: {:?}",
        row.last_error
    );
}

#[tokio::test]
async fn a_move_confirmed_without_copyuid_is_applied_and_the_destination_resynced() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let local = local(&connection).await;
    let backend = server().await;
    backend.omit_uid_mappings();

    enqueue(
        &connection,
        &local,
        Operation::Move {
            from: local.inbox,
            to: local.archive,
        },
        at(9),
    )
    .await;

    let report = Drainer::new(&backend)
        .drain(&connection, local.account, at(10))
        .await
        .expect("drain");

    assert_eq!(
        report.applied, 1,
        "the server moved the message; a missing COPYUID is not a missing message"
    );
    assert_eq!(report.obsolete, 0, "nothing was obsolete: {report:?}");
    assert_eq!(count(&backend, INBOX).await, 0);
    assert_eq!(count(&backend, ARCHIVE).await, 1);
    assert_eq!(
        report.needs_resync,
        vec![local.archive],
        "the destination is where the UIDs can be discovered, so it is what gets resynced"
    );
}

#[tokio::test]
async fn a_moved_message_with_no_message_id_keeps_one_row_with_the_servers_identity() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let local = local(&connection).await;
    let backend = server().await;

    enqueue(
        &connection,
        &local,
        Operation::Move {
            from: local.inbox,
            to: local.archive,
        },
        at(9),
    )
    .await;
    MessageRepository::new(&connection)
        .move_to(&[local.message], local.archive)
        .await
        .expect("the local half of the move");

    let report = Drainer::new(&backend)
        .drain(&connection, local.account, at(10))
        .await
        .expect("drain");
    assert_eq!(report.applied, 1, "{report:?}");

    let archive = MailboxRepository::new(&connection)
        .get(local.archive)
        .await
        .expect("read")
        .expect("the archive");
    postio_sync::sync_mailbox(
        &connection,
        &backend,
        &archive,
        &postio_account::cancel::CancelToken::new(),
        |_| {},
    )
    .await
    .expect("sync the destination");

    let messages = MessageRepository::new(&connection);
    assert_eq!(
        messages
            .count(&postio_storage::repository::ListQuery::account(
                local.account
            ))
            .await
            .expect("count"),
        1,
        "the server's copy is the row the person already has, not a second one"
    );
    let row = messages
        .get(local.message)
        .await
        .expect("read")
        .expect("the row the person is looking at survives");
    assert!(
        row.server.uid.is_some() && row.server.remote_id.is_some(),
        "and it has the server's identity, so its body can be fetched"
    );
}

#[tokio::test]
async fn a_moved_message_with_no_message_id_and_no_copyuid_keeps_one_row() {
    let raw = RAW.to_vec();
    let backend = MockBackend::builder()
        .mailbox(
            MockMailbox::new(INBOX)
                .uid_validity(UidValidity::new(1_707_000_000))
                .message(MockMessage::new(raw.clone()).with_internal_date(at(8))),
        )
        .mailbox(MockMailbox::new(ARCHIVE))
        .mailbox(MockMailbox::new(TRASH))
        .build();
    backend.connect().await.expect("connect");
    backend.omit_uid_mappings();

    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let local = local(&connection).await;

    enqueue(
        &connection,
        &local,
        Operation::Move {
            from: local.inbox,
            to: local.archive,
        },
        at(9),
    )
    .await;
    MessageRepository::new(&connection)
        .move_to(&[local.message], local.archive)
        .await
        .expect("the local half of the move");

    let report = Drainer::new(&backend)
        .drain(&connection, local.account, at(10))
        .await
        .expect("drain");
    assert_eq!(report.applied, 1, "{report:?}");

    let archive = MailboxRepository::new(&connection)
        .get(local.archive)
        .await
        .expect("read")
        .expect("the archive");
    postio_sync::sync_mailbox(
        &connection,
        &backend,
        &archive,
        &postio_account::cancel::CancelToken::new(),
        |_| {},
    )
    .await
    .expect("sync the destination");

    let messages = MessageRepository::new(&connection);
    assert_eq!(
        messages
            .count(&postio_storage::repository::ListQuery::account(
                local.account
            ))
            .await
            .expect("count"),
        1,
        "the server's copy is the row the person already has, not a second one"
    );
    let row = messages
        .get(local.message)
        .await
        .expect("read")
        .expect("the row the person is looking at survives");
    assert!(
        row.server.uid.is_some() && row.server.remote_id.is_some(),
        "and it has the server's identity, so its body can be fetched"
    );
}

#[tokio::test]
async fn a_bulk_moved_message_with_no_message_id_and_no_copyuid_keeps_one_row() {
    let raw = RAW.to_vec();
    let backend = MockBackend::builder()
        .mailbox(
            MockMailbox::new(INBOX)
                .uid_validity(UidValidity::new(1_707_000_000))
                .message(MockMessage::new(raw.clone()).with_internal_date(at(8))),
        )
        .mailbox(MockMailbox::new(ARCHIVE))
        .mailbox(MockMailbox::new(TRASH))
        .build();
    backend.connect().await.expect("connect");
    backend.omit_uid_mappings();

    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let local = local(&connection).await;

    enqueue(
        &connection,
        &local,
        Operation::Move {
            from: local.inbox,
            to: local.archive,
        },
        at(9),
    )
    .await;
    MessageRepository::new(&connection)
        .move_set(
            &postio_storage::repository::MessageSet::in_mailbox(local.inbox),
            local.archive,
        )
        .await
        .expect("the local half of the move");

    let report = Drainer::new(&backend)
        .drain(&connection, local.account, at(10))
        .await
        .expect("drain");
    assert_eq!(report.applied, 1, "{report:?}");

    let archive = MailboxRepository::new(&connection)
        .get(local.archive)
        .await
        .expect("read")
        .expect("the archive");
    postio_sync::sync_mailbox(
        &connection,
        &backend,
        &archive,
        &postio_account::cancel::CancelToken::new(),
        |_| {},
    )
    .await
    .expect("sync the destination");

    let messages = MessageRepository::new(&connection);
    assert_eq!(
        messages
            .count(&postio_storage::repository::ListQuery::account(
                local.account
            ))
            .await
            .expect("count"),
        1,
        "the server's copy is the row the person already has, not a second one"
    );
    let row = messages
        .get(local.message)
        .await
        .expect("read")
        .expect("the row the person is looking at survives");
    assert!(
        row.server.uid.is_some() && row.server.remote_id.is_some(),
        "and it has the server's identity, so its body can be fetched"
    );
}

#[tokio::test]
async fn a_message_moved_on_both_sides_does_not_move_twice() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let local = local(&connection).await;
    let backend = server().await;

    backend
        .move_messages(
            INBOX,
            &[postio_model::RemoteId::new("1707000000:1")],
            ARCHIVE,
        )
        .await
        .expect("the other client's move");

    enqueue(
        &connection,
        &local,
        Operation::Move {
            from: local.inbox,
            to: local.archive,
        },
        at(9),
    )
    .await;

    let report = Drainer::new(&backend)
        .drain(&connection, local.account, at(10))
        .await
        .expect("drain");

    assert_eq!(report.applied, 1);
    assert_eq!(report.obsolete, 0);
    assert_eq!(
        count(&backend, ARCHIVE).await,
        1,
        "one copy, not two: the message is not duplicated by replaying our intent"
    );
    assert_eq!(report.needs_resync, vec![local.archive]);
}

#[tokio::test]
async fn a_renumbered_mailbox_fails_the_operation_rather_than_acting_on_the_wrong_message() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let local = local(&connection).await;
    let backend = server().await;

    backend.change_uid_validity(INBOX, UidValidity::new(1_900_000_000));

    enqueue(
        &connection,
        &local,
        Operation::SetFlags {
            flags: flags("\\Seen"),
        },
        at(9),
    )
    .await;

    let report = Drainer::new(&backend)
        .drain(&connection, local.account, at(10))
        .await
        .expect("drain");

    assert_eq!(report.failed.len(), 1);
    assert!(
        report.failed[0].reason.contains("UIDVALIDITY"),
        "{}",
        report.failed[0].reason
    );
    assert_eq!(
        report.needs_resync,
        vec![local.inbox],
        "the whole mailbox has to be refetched before the UID means anything"
    );
    assert_eq!(report.deferred, 0, "retrying would flag the wrong message");
}

#[tokio::test]
async fn a_message_that_was_never_uploaded_has_nothing_to_send() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let local = local(&connection).await;
    let backend = server().await;

    let mut composed = Message::new(local.account, local.inbox, at(8));
    let composed = MessageRepository::new(&connection)
        .create(&mut composed)
        .await
        .expect("create");

    OperationQueueRepository::new(&connection)
        .enqueue(
            local.account,
            OperationTarget::Message(composed),
            &Operation::SetFlags {
                flags: flags("\\Seen"),
            },
            at(9),
        )
        .await
        .expect("enqueue");

    let report = Drainer::new(&backend)
        .drain(&connection, local.account, at(10))
        .await
        .expect("drain");

    assert_eq!(report.obsolete, 1);
    assert!(report.failed.is_empty());
    assert!(
        report.needs_resync.is_empty(),
        "nothing about the server is stale; the message was simply never there"
    );
}

#[tokio::test]
async fn a_missing_destination_mailbox_is_a_permanent_failure() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let local = local(&connection).await;
    let backend = server().await;

    enqueue(
        &connection,
        &local,
        Operation::Move {
            from: local.inbox,
            to: local.archive,
        },
        at(9),
    )
    .await;
    MailboxRepository::new(&connection)
        .delete(local.archive)
        .await
        .expect("delete the destination");

    let report = Drainer::new(&backend)
        .drain(&connection, local.account, at(10))
        .await
        .expect("drain");

    assert_eq!(report.failed.len(), 1);
    assert!(report.failed[0].reason.contains("destination"));
    assert_eq!(report.deferred, 0);
}

#[tokio::test]
async fn a_transient_failure_comes_back_with_a_backoff() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let local = local(&connection).await;
    let backend = server().await;

    enqueue(
        &connection,
        &local,
        Operation::SetFlags {
            flags: flags("\\Seen"),
        },
        at(9),
    )
    .await;
    backend.inject_after(1, Fault::Io("network is unreachable".to_owned()));

    let report = Drainer::new(&backend)
        .drain(&connection, local.account, at(10))
        .await
        .expect("drain");

    assert_eq!(report.deferred, 1);
    assert!(report.failed.is_empty(), "one failure is not a lost cause");

    let row = &rows(&connection, local.account).await[0];
    assert_eq!(row.state, OperationState::Pending, "still queued");
    assert_eq!(row.attempts, 1);
    assert_eq!(
        row.next_attempt_at,
        Some(at(10) + jiff::SignedDuration::from_secs(2)),
        "the base backoff"
    );

    let idle = Drainer::new(&backend)
        .drain(
            &connection,
            local.account,
            at(10) + jiff::SignedDuration::from_secs(1),
        )
        .await
        .expect("drain");
    assert!(idle.is_idle());

    let recovered = Drainer::new(&backend)
        .drain(
            &connection,
            local.account,
            at(10) + jiff::SignedDuration::from_secs(3),
        )
        .await
        .expect("drain");
    assert_eq!(recovered.applied, 1);
    assert!(
        server_flags(&backend, INBOX, 1)
            .await
            .expect("the message")
            .is_seen()
    );
}

#[tokio::test]
async fn a_server_that_asks_us_to_slow_down_is_obeyed() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let local = local(&connection).await;
    let backend = server().await;

    enqueue(
        &connection,
        &local,
        Operation::SetFlags {
            flags: flags("\\Seen"),
        },
        at(9),
    )
    .await;
    backend.inject_after(
        1,
        Fault::RateLimited(Some(std::time::Duration::from_secs(600))),
    );

    let report = Drainer::new(&backend)
        .drain(&connection, local.account, at(10))
        .await
        .expect("drain");

    assert_eq!(report.deferred, 1);
    assert_eq!(
        rows(&connection, local.account).await[0].next_attempt_at,
        Some(at(10) + jiff::SignedDuration::from_secs(600)),
        "ten minutes, because that is what the server asked for"
    );
}

#[tokio::test]
async fn an_operation_that_keeps_failing_is_reported_rather_than_retried_forever() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let local = local(&connection).await;
    let backend = server().await;

    enqueue(
        &connection,
        &local,
        Operation::SetFlags {
            flags: flags("\\Seen"),
        },
        at(9),
    )
    .await;

    let policy = RetryPolicy {
        max_attempts: 3,
        ..RetryPolicy::default()
    };
    let mut when = at(10);
    let mut last = DrainReport::default();

    for _ in 0..3 {
        backend.inject_after(1, Fault::Io("network is unreachable".to_owned()));
        last = Drainer::with_policy(&backend, policy)
            .drain(&connection, local.account, when)
            .await
            .expect("drain");
        when += jiff::SignedDuration::from_hours(1);
    }

    assert_eq!(last.failed.len(), 1, "it is reported, not dropped");
    assert!(last.failed[0].reason.contains("gave up after 3 attempts"));
    assert_eq!(last.failed[0].op_type, "set_flags");
    assert_eq!(
        last.failed[0].target,
        OperationTarget::Message(local.message)
    );

    let row = &rows(&connection, local.account).await[0];
    assert_eq!(
        row.state,
        OperationState::Failed,
        "and it stays on the row so the user can see it"
    );
    assert!(row.last_error.is_some());

    let after = Drainer::with_policy(&backend, policy)
        .drain(&connection, local.account, when)
        .await
        .expect("drain");
    assert!(
        after.is_idle(),
        "a failed operation is not silently retried behind the user's back"
    );
}

#[tokio::test]
async fn a_permanent_refusal_is_not_retried() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let local = local(&connection).await;
    let backend = server().await;

    enqueue(
        &connection,
        &local,
        Operation::SetFlags {
            flags: flags("\\Seen"),
        },
        at(9),
    )
    .await;
    backend.inject_after(1, Fault::Rejected("permission denied".to_owned()));

    let report = Drainer::new(&backend)
        .drain(&connection, local.account, at(10))
        .await
        .expect("drain");

    assert_eq!(report.deferred, 0, "retrying a refusal just wastes battery");
    assert_eq!(report.failed.len(), 1);
    assert!(report.failed[0].reason.contains("permission denied"));
}

#[tokio::test]
async fn a_folded_step_defers_every_row_behind_it_together() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let local = local(&connection).await;
    let backend = server().await;

    enqueue(
        &connection,
        &local,
        Operation::SetFlags {
            flags: flags("\\Seen"),
        },
        at(9),
    )
    .await;
    enqueue(
        &connection,
        &local,
        Operation::SetFlags {
            flags: flags("\\Flagged"),
        },
        at(9),
    )
    .await;
    backend.inject_after(1, Fault::Io("network is unreachable".to_owned()));

    let report = Drainer::new(&backend)
        .drain(&connection, local.account, at(10))
        .await
        .expect("drain");

    assert_eq!(report.deferred, 2, "both rows, not just the one that led");
    for row in rows(&connection, local.account).await {
        assert_eq!(row.state, OperationState::Pending);
        assert_eq!(row.attempts, 1);
    }

    let recovered = Drainer::new(&backend)
        .drain(
            &connection,
            local.account,
            at(10) + jiff::SignedDuration::from_secs(3),
        )
        .await
        .expect("drain");
    assert_eq!(recovered.applied, 2);

    let stored = server_flags(&backend, INBOX, 1).await.expect("the message");
    assert!(
        stored.is_seen() && stored.is_flagged(),
        "and the fold still carried both flags"
    );
}

#[tokio::test]
async fn a_queued_send_is_reported_rather_than_left_pending_forever() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let local = local(&connection).await;
    let backend = server().await;

    OperationQueueRepository::new(&connection)
        .enqueue(
            local.account,
            OperationTarget::Draft(postio_model::DraftId::new(1)),
            &Operation::Send {
                draft: postio_model::DraftId::new(1),
            },
            at(9),
        )
        .await
        .expect("enqueue");

    let report = Drainer::new(&backend)
        .drain(&connection, local.account, at(10))
        .await
        .expect("drain");

    assert_eq!(report.failed.len(), 1);
    assert_eq!(report.failed[0].op_type, "send");
    assert!(report.failed[0].reason.contains("SMTP"));
}

#[test]
fn a_failed_operation_says_what_did_not_happen_then_why() {
    let failed = FailedOperation {
        rows: Vec::new(),
        target: postio_model::operation::OperationTarget::Message(
            postio_model::ids::MessageId::new(7),
        ),
        op_type: "send",
        reason: "550 mailbox unavailable".to_owned(),
    };
    assert_eq!(failed.said(), "Not sent \u{2014} 550 mailbox unavailable");

    let moved = FailedOperation {
        op_type: "move",
        reason: "the message is no longer in the local store".to_owned(),
        ..failed
    };
    assert_eq!(
        moved.said(),
        "Not moved \u{2014} the message is no longer in the local store"
    );
}

async fn read(connection: &Connection, local: &Local, seen: bool, when: jiff::Timestamp) {
    let row = MessageRepository::new(connection)
        .get(local.message)
        .await
        .expect("a read")
        .expect("the message");
    postio_storage::actions::set_flag(connection, local.account, &[&row], &Flag::Seen, seen, when)
        .await
        .expect("flagged");
}

async fn relocate(
    connection: &Connection,
    local: &Local,
    from: MailboxId,
    to: MailboxId,
    when: jiff::Timestamp,
) {
    postio_storage::actions::relocate(
        connection,
        local.account,
        &[(from, vec![local.message])].into_iter().collect(),
        to,
        postio_storage::actions::Relocation::Move,
        when,
    )
    .await
    .expect("moved");
}

fn later(seconds: i64) -> jiff::Timestamp {
    at(10) + jiff::SignedDuration::from_secs(seconds)
}

#[tokio::test]
async fn a_change_waits_behind_an_earlier_one_of_its_message_that_is_backing_off() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let local = local(&connection).await;
    let backend = server().await;

    read(&connection, &local, true, at(9)).await;
    backend.inject_after(1, Fault::Io("network is unreachable".to_owned()));
    let first = Drainer::new(&backend)
        .drain(&connection, local.account, at(10))
        .await
        .expect("drain");
    assert_eq!(first.deferred, 1);

    // Taken back inside the backoff.
    read(&connection, &local, false, later(1)).await;
    let inside = Drainer::new(&backend)
        .drain(&connection, local.account, later(1))
        .await
        .expect("drain");
    assert!(inside.is_idle(), "it must not run ahead: {inside:?}");

    Drainer::new(&backend)
        .drain(&connection, local.account, later(3))
        .await
        .expect("drain");
    assert!(
        !server_flags(&backend, INBOX, 1)
            .await
            .expect("the message")
            .is_seen(),
        "the server ends where the person left it"
    );
}

#[tokio::test]
async fn a_move_taken_back_inside_its_backoff_never_reaches_the_server() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let local = local(&connection).await;
    let backend = server().await;

    relocate(&connection, &local, local.inbox, local.archive, at(9)).await;
    backend.inject_after(1, Fault::Io("network is unreachable".to_owned()));
    let first = Drainer::new(&backend)
        .drain(&connection, local.account, at(10))
        .await
        .expect("drain");
    assert_eq!(first.deferred, 1);

    relocate(&connection, &local, local.archive, local.inbox, later(1)).await;
    for when in [later(1), later(3)] {
        Drainer::new(&backend)
            .drain(&connection, local.account, when)
            .await
            .expect("drain");
    }

    assert_eq!(count(&backend, ARCHIVE).await, 0);
    assert_eq!(count(&backend, INBOX).await, 1);
}

#[tokio::test]
async fn a_move_and_its_undo_leave_the_message_able_to_carry_what_follows() {
    // The two moves cancel, so the server never hears of either, and the local row must still
    // name the message it has had all along.
    enum Then {
        ReadBefore,
        ReadAfter,
        FileAgain,
    }
    for (name, then) in [
        ("a flag before", Then::ReadBefore),
        ("a flag after", Then::ReadAfter),
        ("a second move after", Then::FileAgain),
    ] {
        let database = test_support::memory().await;
        let connection = database.connect().await.expect("checkout");
        let local = local(&connection).await;
        let backend = server().await;

        if let Then::ReadBefore = then {
            read(&connection, &local, true, at(9)).await;
        }
        relocate(&connection, &local, local.inbox, local.archive, at(9)).await;
        relocate(&connection, &local, local.archive, local.inbox, at(9)).await;
        match then {
            Then::ReadBefore => {}
            Then::ReadAfter => read(&connection, &local, true, at(9)).await,
            Then::FileAgain => {
                relocate(&connection, &local, local.inbox, local.trash, at(9)).await;
            }
        }

        let report = Drainer::new(&backend)
            .drain(&connection, local.account, at(10))
            .await
            .expect("drain");

        assert!(report.failed.is_empty(), "{name}: {report:?}");
        match then {
            Then::FileAgain => {
                assert_eq!(
                    count(&backend, TRASH).await,
                    1,
                    "{name}: it reached the trash"
                );
            }
            _ => assert!(
                server_flags(&backend, INBOX, 1)
                    .await
                    .expect("the message")
                    .is_seen(),
                "{name}: the flag reached the server"
            ),
        }
    }
}

#[tokio::test(start_paused = true)]
async fn an_undo_made_while_the_move_is_on_the_wire_moves_it_back() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let person = database.connect().await.expect("a second checkout");
    let local = local(&connection).await;
    let backend = server().await;
    backend.set_latency(std::time::Duration::from_secs(5));

    relocate(&connection, &local, local.inbox, local.archive, at(9)).await;
    let drainer = Drainer::new(&backend);
    let drained = drainer.drain(&connection, local.account, at(10));
    let undone = async {
        tokio::time::sleep(std::time::Duration::from_secs(7)).await;
        relocate(&person, &local, local.archive, local.inbox, at(10)).await;
    };
    let (first, ()) = tokio::join!(drained, undone);
    assert_eq!(first.expect("drain").applied, 1);

    Drainer::new(&backend)
        .drain(&connection, local.account, later(60))
        .await
        .expect("drain");

    assert_eq!(
        count(&backend, INBOX).await,
        1,
        "back where the person put it"
    );
    assert_eq!(count(&backend, ARCHIVE).await, 0);
}

#[tokio::test]
async fn an_undo_after_an_answer_that_never_came_is_not_folded_into_the_original() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let local = local(&connection).await;
    let backend = server().await;

    read(&connection, &local, true, at(9)).await;
    backend.inject_after(1, Fault::Timeout);
    let first = Drainer::new(&backend)
        .drain(&connection, local.account, at(10))
        .await
        .expect("drain");
    assert_eq!(first.deferred, 1);
    // The server had taken it before the answer was lost.
    backend
        .store_flags(
            INBOX,
            &[postio_model::RemoteId::new("1707000000:1")],
            &postio_account::backend::FlagChange::Add(flags("\\Seen")),
        )
        .await
        .expect("applied");

    read(&connection, &local, false, later(1)).await;
    Drainer::new(&backend)
        .drain(&connection, local.account, later(3))
        .await
        .expect("drain");

    assert!(
        !server_flags(&backend, INBOX, 1)
            .await
            .expect("the message")
            .is_seen(),
        "the undo reached a server that had applied the original"
    );
}

#[tokio::test(start_paused = true)]
async fn a_row_is_marked_before_its_operation_goes_on_the_wire() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let watcher = database.connect().await.expect("a second checkout");
    let local = local(&connection).await;
    let backend = server().await;
    backend.set_latency(std::time::Duration::from_secs(5));

    read(&connection, &local, true, at(9)).await;
    let drainer = Drainer::new(&backend);
    let drained = drainer.drain(&connection, local.account, at(10));
    let watched = async {
        tokio::time::sleep(std::time::Duration::from_secs(7)).await;
        OperationQueueRepository::new(&watcher)
            .get(postio_model::OperationId::new(1))
            .await
            .expect("get")
            .expect("the row")
            .state
    };
    let (_, state) = tokio::join!(drained, watched);

    assert_eq!(state, OperationState::InFlight);
}

#[tokio::test]
async fn a_flag_queued_behind_a_move_that_backs_off_waits_for_it() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let local = local(&connection).await;
    let backend = server().await;

    relocate(&connection, &local, local.inbox, local.archive, at(9)).await;
    read(&connection, &local, true, at(9)).await;
    backend.inject_after(1, Fault::Io("network is unreachable".to_owned()));

    let first = Drainer::new(&backend)
        .drain(&connection, local.account, at(10))
        .await
        .expect("drain");
    assert_eq!(
        first.obsolete, 0,
        "the flag is not settled as a vanished message"
    );

    Drainer::new(&backend)
        .drain(&connection, local.account, later(3))
        .await
        .expect("drain");
    assert!(
        server_flags(&backend, ARCHIVE, 1)
            .await
            .expect("the message, archived")
            .is_seen(),
        "and it arrived read"
    );
}
