use std::time::{Duration, Instant};

use postio_host::Host;
use postio_model::{MailboxRole, Message, Operation};
use postio_storage::repository::{MailboxRepository, MessageRepository, OperationQueueRepository};
use postio_storage::{BlobStore, test_support};

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a test runtime")
}

#[test]
fn the_idle_passes_move_an_overdue_code_to_trash_after_downtime() {
    let rt = runtime();
    let database = rt.block_on(test_support::memory());
    let (account, inbox, trash, code) = rt.block_on(async {
        let connection = database.connect().await.expect("checkout");
        let (account, inbox) = test_support::account_with_inbox(&connection).await;
        let mut trash = test_support::mailbox(&connection, &account, "Trash").await;
        trash.role = MailboxRole::Trash;
        MailboxRepository::new(&connection)
            .update(&trash)
            .await
            .expect("role");
        let arrived = jiff::Timestamp::now() - jiff::SignedDuration::from_mins(45);
        let mut message = Message::new(account.id, inbox, arrived);
        let messages = MessageRepository::new(&connection);
        let id = messages.create(&mut message).await.expect("a message");
        messages
            .set_validation(id, Some("483920"), arrived)
            .await
            .expect("checked");
        (account.id, inbox, trash.id, id)
    });
    let directory = tempfile::tempdir().expect("a blob directory");
    let blobs = BlobStore::open(directory.path().to_path_buf(), &test_support::blob_keys())
        .expect("a blob store");
    let host = Host::start(database.clone(), blobs, |wiring| wiring).expect("a host");
    host.start_idle_passes();

    let deadline = Instant::now() + postio_test_support::scaled(Duration::from_secs(60));
    loop {
        let (mailbox, queued) = rt.block_on(async {
            let connection = database.connect().await.expect("checkout");
            let mailbox = MessageRepository::new(&connection)
                .get(code)
                .await
                .expect("a read")
                .expect("stored")
                .mailbox_id;
            let queued = OperationQueueRepository::new(&connection)
                .pending(account, jiff::Timestamp::now())
                .await
                .expect("queue")
                .into_iter()
                .map(|row| row.operation)
                .collect::<Vec<_>>();
            (mailbox, queued)
        });
        if mailbox == trash {
            assert!(
                queued.iter().any(|operation| matches!(
                    operation,
                    Operation::Delete { from, trash: to } if *from == inbox && *to == trash
                )),
                "queued as a normal delete: {queued:?}"
            );
            assert!(
                !queued
                    .iter()
                    .any(|operation| matches!(operation, Operation::Purge { .. })),
                "never purged"
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the overdue code never reached Trash"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}
