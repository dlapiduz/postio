//! The `POLL_INTERVAL` tick wakes a due snooze and tells the list (#493); visibility is
//! self-healing, so nothing fails loudly when it goes unwired.

use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use postio_account::backend::{MockBackend, MockMailbox};
use postio_core::Event;
use postio_core::bridge::{EventStream, event_channel};
use postio_runtime::engine::{Engine, EngineParts, NetworkSource, SystemClock};
use postio_storage::repository::MessageRepository;
use postio_storage::{BlobStore, test_support};

fn drain(events: &EventStream) -> Vec<Event> {
    let mut seen = Vec::new();
    while let Some(event) = events.try_next() {
        seen.push(event);
    }
    seen
}

#[tokio::test(flavor = "multi_thread")]
async fn a_due_snooze_wakes_and_repaints_without_being_asked() {
    let database = test_support::memory().await;
    let (account, inbox, message_id) = {
        let connection = database.connect().await.expect("a connection");
        let account = test_support::account(&connection).await;
        let inbox = test_support::mailbox(&connection, &account, "INBOX")
            .await
            .id;
        let mut message = postio_model::Message::new(
            account.id,
            inbox,
            postio_model::chrono_bridge::to_timestamp(Utc::now()),
        );
        let message_id = MessageRepository::new(&connection)
            .create(&mut message)
            .await
            .expect("insert a message");
        MessageRepository::new(&connection)
            .snooze(
                &[message_id],
                postio_model::chrono_bridge::to_timestamp(Utc::now() - Duration::from_secs(1)),
            )
            .await
            .expect("snooze it into the past, so it is already due");
        (account, inbox, message_id)
    };

    let directory = tempfile::tempdir().expect("a blob directory");
    let blobs = BlobStore::open(
        directory.path().to_path_buf(),
        &postio_storage::test_support::blob_keys(),
    )
    .expect("a blob store");
    let (sink, events) = event_channel();

    let engine = Engine::spawn(EngineParts {
        account: account.id,
        database: database.clone(),
        blobs,
        backend: Arc::new(
            MockBackend::builder()
                .mailbox(MockMailbox::new("INBOX"))
                .build(),
        ),
        smtp: Arc::new(postio_smtp::transport::RustlsConnector::new().expect("a connector")),
        tokens: Arc::new(postio_account::auth::StoredPasswordSource::new(Arc::new(
            postio_account::secret::MemorySecretStore::default(),
        ))),
        events: sink,
        retry: Default::default(),
        backfill: Default::default(),
        reconnect: Default::default(),
        watch: Default::default(),
        network: NetworkSource::Ignored,
        mailbox_roles: Default::default(),
        clock: Arc::new(SystemClock),
    })
    .expect("the engine starts");

    let deadline = std::time::Instant::now() + postio_test_support::scaled(Duration::from_secs(10));
    let mut told = false;
    while std::time::Instant::now() < deadline && !told {
        for event in drain(&events) {
            if let Event::MessageListChanged {
                account: a,
                mailbox,
            } = event
                && a == account.id
                && mailbox == inbox
            {
                told = true;
            }
        }
        if !told {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    assert!(
        told,
        "no MessageListChanged arrived for the mailbox holding the due message; \
         the engine's tick never woke it"
    );

    let connection = database.connect().await.expect("a connection");
    assert_eq!(
        MessageRepository::new(&connection)
            .get(message_id)
            .await
            .expect("a read")
            .expect("still there")
            .snoozed_until,
        None,
        "the sweep must clear the snooze, not just report it"
    );

    let _ = engine;
}
