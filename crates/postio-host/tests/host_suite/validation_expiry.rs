//! A code message whose deadline passed while the app was closed moves when idle passes start.

use std::time::{Duration, Instant};

use postio_host::Host;
use postio_model::{MailboxRole, Message, Operation};
use postio_storage::repository::{MailboxRepository, MessageRepository, OperationQueueRepository};
use postio_storage::{BlobStore, test_support};

#[test]
fn an_overdue_code_moves_to_trash_when_idle_passes_start_after_downtime() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a test runtime");
    let database = rt.block_on(test_support::memory());
    let (account, inbox, trash, message) = rt.block_on(async {
        let connection = database.connect().await.expect("checkout");
        let (account, inbox) = test_support::account_with_inbox(&connection).await;
        let mut trash = test_support::mailbox(&connection, &account, "Trash").await;
        trash.role = MailboxRole::Trash;
        MailboxRepository::new(&connection)
            .update(&trash)
            .await
            .expect("role");
        let received = jiff::Timestamp::now() - jiff::SignedDuration::from_hours(2);
        let mut message = Message::new(account.id, inbox, received);
        let messages = MessageRepository::new(&connection);
        let id = messages.create(&mut message).await.expect("a message");
        messages
            .set_validation_code(id, Some("483920"), received)
            .await
            .expect("code");
        (account.id, inbox, trash.id, id)
    });
    let directory = tempfile::tempdir().expect("a blob directory");
    let blobs = BlobStore::open(directory.path().to_path_buf(), &test_support::blob_keys())
        .expect("a blob store");
    let host = Host::start(database.clone(), blobs, |wiring| wiring).expect("a host");

    host.start_idle_passes();

    let deadline = Instant::now() + postio_test_support::scaled(Duration::from_secs(60));
    loop {
        let mailbox = rt.block_on(async {
            let connection = database.connect().await.expect("checkout");
            MessageRepository::new(&connection)
                .get(message)
                .await
                .expect("read")
                .expect("stored")
                .mailbox_id
        });
        if mailbox == trash {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the overdue code never reached Trash"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let queued = rt.block_on(async {
        let connection = database.connect().await.expect("checkout");
        OperationQueueRepository::new(&connection)
            .pending(account, jiff::Timestamp::now())
            .await
            .expect("queue")
    });
    assert!(
        queued.iter().any(|row| matches!(
            row.operation,
            Operation::Delete { from, trash: to } if from == inbox && to == trash
        )),
        "the move is a normal delete to Trash: {queued:?}"
    );
    assert!(
        !queued
            .iter()
            .any(|row| matches!(row.operation, Operation::Purge { .. })),
        "expiry never purges"
    );
}
