use std::time::{Duration, Instant};

use postio_host::{FocusSetup, Host};
use postio_model::{MailboxRole, Operation};
use postio_storage::repository::{MailboxRepository, MessageRepository, ThreadingRepository};
use postio_storage::{BlobStore, test_support};

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a test runtime")
}

#[test]
fn the_idle_passes_resume_an_arrival_whose_body_check_completed() {
    let rt = runtime();
    let database = rt.block_on(test_support::memory());
    let (account, inbox, archive, message) = rt.block_on(async {
        let connection = database.connect().await.expect("checkout");
        let (account, inbox) = test_support::account_with_inbox(&connection).await;
        let mut archive = test_support::mailbox(&connection, &account, "Archive").await;
        archive.role = MailboxRole::Archive;
        MailboxRepository::new(&connection)
            .update(&archive)
            .await
            .expect("archive role");
        let raw = "Message-ID: <arrival@example.com>\r\n\
                   From: Forge <notifications@forge.example>\r\n\
                   To: Test User <test@example.com>\r\n\
                   Subject: Build 2231 passed\r\n\
                   Auto-Submitted: auto-generated\r\n\
                   Content-Type: text/plain; charset=utf-8\r\n\r\nGreen.\r\n";
        let mut message = postio_model::mime::parse(raw.as_bytes()).into_message(
            account.id,
            inbox,
            jiff::Timestamp::now(),
        );
        let messages = MessageRepository::new(&connection);
        let id = messages.create(&mut message).await.expect("a message");
        message.id = id;
        ThreadingRepository::new(&connection, account.id)
            .thread(&message)
            .await
            .expect("threaded");
        messages
            .set_auto_filing_pending(id, true)
            .await
            .expect("deferred");
        messages
            .set_validation_code(id, None, jiff::Timestamp::now())
            .await
            .expect("checked");
        (account.id, inbox, archive.id, id)
    });
    let directory = tempfile::tempdir().expect("a blob directory");
    let blobs = BlobStore::open(directory.path().to_path_buf(), &test_support::blob_keys())
        .expect("a blob store");
    let host = Host::start(database.clone(), blobs, |wiring| wiring).expect("a host");
    host.enable_focus(FocusSetup::default());
    host.start_idle_passes();

    let deadline = Instant::now() + postio_test_support::scaled(Duration::from_secs(60));
    loop {
        let (mailbox, pending, queued) = rt.block_on(async {
            let connection = database.connect().await.expect("checkout");
            let stored = MessageRepository::new(&connection)
                .get(message)
                .await
                .expect("a read")
                .expect("stored");
            let pending = postio_storage::sql::first(
                &connection,
                "SELECT auto_filing_pending FROM messages WHERE id = ?1",
                [message.get()],
                |row| postio_storage::sql::RowExt::col::<bool>(row, 0),
            )
            .await
            .expect("a read")
            .expect("the flag");
            let queued = postio_storage::repository::OperationQueueRepository::new(&connection)
                .pending(account, jiff::Timestamp::now())
                .await
                .expect("queue")
                .into_iter()
                .map(|row| row.operation)
                .collect::<Vec<_>>();
            (stored.mailbox_id, pending, queued)
        });
        if mailbox == archive {
            assert!(!pending, "the deferral is cleared");
            assert!(
                queued.iter().any(|operation| matches!(
                    operation,
                    Operation::Move { from, to } if *from == inbox && *to == archive
                )),
                "the ordinary move is queued: {queued:?}"
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the deferred arrival was never filed"
        );
        std::thread::yield_now();
    }
}

#[test]
fn a_resumed_arrival_that_stays_in_the_inbox_is_announced() {
    let rt = runtime();
    let database = rt.block_on(test_support::memory());
    let (message, inbox) = rt.block_on(async {
        let connection = database.connect().await.expect("checkout");
        let (account, inbox) = test_support::account_with_inbox(&connection).await;
        let raw = "Message-ID: <code@example.com>\r\n\
                   From: Forge <notifications@forge.example>\r\n\
                   To: Test User <test@example.com>\r\n\
                   Subject: Build 2231 passed\r\n\
                   Auto-Submitted: auto-generated\r\n\
                   Content-Type: text/plain; charset=utf-8\r\n\r\nGreen.\r\n";
        let mut message = postio_model::mime::parse(raw.as_bytes()).into_message(
            account.id,
            inbox,
            jiff::Timestamp::now(),
        );
        let messages = MessageRepository::new(&connection);
        let id = messages.create(&mut message).await.expect("a message");
        message.id = id;
        ThreadingRepository::new(&connection, account.id)
            .thread(&message)
            .await
            .expect("threaded");
        messages
            .set_auto_filing_pending(id, true)
            .await
            .expect("deferred");
        messages
            .set_validation_code(id, Some("483920"), jiff::Timestamp::now())
            .await
            .expect("checked");
        (id, inbox)
    });
    let directory = tempfile::tempdir().expect("a blob directory");
    let blobs = BlobStore::open(directory.path().to_path_buf(), &test_support::blob_keys())
        .expect("a blob store");
    let host = Host::start(database.clone(), blobs, |wiring| wiring).expect("a host");
    let events = host.wiring().events.subscribe("test").expect("a hub");
    host.enable_focus(FocusSetup::default());

    let wiring = host.wiring();
    rt.block_on(postio_host::maintenance::resume_deferred(
        &wiring.database,
        &wiring.filing,
        &wiring.events,
    ));

    let mut announced = Vec::new();
    while let Some(event) = events.try_next() {
        if let postio_core::Event::NewMail { messages, .. } = event {
            announced.extend(messages);
        }
    }
    assert_eq!(announced, vec![message], "the person hears about the code");
    let (mailbox, pending) = rt.block_on(async {
        let connection = database.connect().await.expect("checkout");
        let stored = MessageRepository::new(&connection)
            .get(message)
            .await
            .expect("a read")
            .expect("stored");
        let pending = postio_storage::sql::first(
            &connection,
            "SELECT auto_filing_pending FROM messages WHERE id = ?1",
            [message.get()],
            |row| postio_storage::sql::RowExt::col::<bool>(row, 0),
        )
        .await
        .expect("a read")
        .expect("the flag");
        (stored.mailbox_id, pending)
    });
    assert_eq!(mailbox, inbox);
    assert!(!pending);
}

#[test]
fn the_idle_passes_leave_a_code_in_the_inbox_after_its_check() {
    let rt = runtime();
    let database = rt.block_on(test_support::memory());
    let (inbox, message) = rt.block_on(async {
        let connection = database.connect().await.expect("checkout");
        let (account, inbox) = test_support::account_with_inbox(&connection).await;
        let mut archive = test_support::mailbox(&connection, &account, "Archive").await;
        archive.role = MailboxRole::Archive;
        MailboxRepository::new(&connection)
            .update(&archive)
            .await
            .expect("archive role");
        let raw = "Message-ID: <code@example.com>\r\n\
                   From: Forge <notifications@forge.example>\r\n\
                   To: Test User <test@example.com>\r\n\
                   Subject: Build 2231 passed\r\n\
                   Auto-Submitted: auto-generated\r\n\
                   Content-Type: text/plain; charset=utf-8\r\n\r\nGreen.\r\n";
        let mut message = postio_model::mime::parse(raw.as_bytes()).into_message(
            account.id,
            inbox,
            jiff::Timestamp::now(),
        );
        let messages = MessageRepository::new(&connection);
        let id = messages.create(&mut message).await.expect("a message");
        message.id = id;
        ThreadingRepository::new(&connection, account.id)
            .thread(&message)
            .await
            .expect("threaded");
        messages
            .set_auto_filing_pending(id, true)
            .await
            .expect("deferred");
        messages
            .set_validation_code(id, Some("483920"), jiff::Timestamp::now())
            .await
            .expect("checked");
        (inbox, id)
    });
    let directory = tempfile::tempdir().expect("a blob directory");
    let blobs = BlobStore::open(directory.path().to_path_buf(), &test_support::blob_keys())
        .expect("a blob store");
    let host = Host::start(database.clone(), blobs, |wiring| wiring).expect("a host");
    host.enable_focus(FocusSetup::default());
    host.start_idle_passes();

    let deadline = Instant::now() + postio_test_support::scaled(Duration::from_secs(60));
    loop {
        let (mailbox, pending) = rt.block_on(async {
            let connection = database.connect().await.expect("checkout");
            let stored = MessageRepository::new(&connection)
                .get(message)
                .await
                .expect("a read")
                .expect("stored");
            let pending = postio_storage::sql::first(
                &connection,
                "SELECT auto_filing_pending FROM messages WHERE id = ?1",
                [message.get()],
                |row| postio_storage::sql::RowExt::col::<bool>(row, 0),
            )
            .await
            .expect("a read")
            .expect("the flag");
            (stored.mailbox_id, pending)
        });
        if !pending {
            assert_eq!(mailbox, inbox, "the code stays in the inbox");
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the deferral was never settled even though nothing moved (mailbox={mailbox:?})"
        );
        std::thread::yield_now();
    }
}
