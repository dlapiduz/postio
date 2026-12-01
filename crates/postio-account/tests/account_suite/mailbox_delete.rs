use std::sync::Arc;

use postio_account::backend::{BackendError, MailBackend, MailboxFilter, MockBackend, MockMailbox};
use postio_account::imap::{ImapBackend, PoolConfig, RustlsConnector};
use postio_account::secret::{AccountKey, MemorySecretStore, Password, SecretStore};
use postio_account::test_server::{TestMailbox, TestServer};

async fn listed(backend: &dyn MailBackend) -> Vec<String> {
    backend
        .list_mailboxes(&MailboxFilter::all())
        .await
        .expect("list")
        .into_iter()
        .map(|summary| summary.path)
        .collect()
}

async fn counts_then_deletes_the_empty_folder(backend: &dyn MailBackend) {
    backend.connect().await.expect("connect");

    assert_eq!(
        backend
            .mailbox_message_count("Projects")
            .await
            .expect("count"),
        0
    );
    assert_eq!(
        backend
            .mailbox_message_count("Receipts")
            .await
            .expect("count"),
        1
    );

    backend.delete_mailbox("Projects").await.expect("delete");

    let paths = listed(backend).await;
    assert!(!paths.contains(&"Projects".to_owned()), "{paths:?}");
    assert!(paths.contains(&"Receipts".to_owned()), "{paths:?}");

    backend
        .delete_mailbox("Projects")
        .await
        .expect("a folder already gone is what the caller asked for");
}

#[tokio::test]
async fn the_mock_counts_and_deletes_an_empty_folder() {
    let backend = MockBackend::builder()
        .mailbox(MockMailbox::new("INBOX"))
        .mailbox(MockMailbox::new("Projects"))
        .mailbox(MockMailbox::new("Receipts").corpus(["plain-text-simple"]))
        .build();

    counts_then_deletes_the_empty_folder(&backend).await;
}

#[tokio::test]
#[should_panic(expected = "count first")]
async fn the_mock_refuses_to_take_mail_with_a_deleted_folder() {
    let backend = MockBackend::builder()
        .mailbox(MockMailbox::new("INBOX"))
        .mailbox(MockMailbox::new("Receipts").corpus(["plain-text-simple"]))
        .build();
    backend.connect().await.expect("connect");

    let _ = backend.delete_mailbox("Receipts").await;
}

async fn imap_over(server: &TestServer) -> ImapBackend {
    let store = MemorySecretStore::new();
    let key = AccountKey::new(server.account());
    store
        .store(&key, &Password::new(server.password()))
        .await
        .expect("seed the keyring");
    ImapBackend::new(
        server.settings(),
        key,
        Arc::new(store),
        Arc::new(RustlsConnector::new().expect("a connector")),
        PoolConfig::default(),
    )
}

#[tokio::test]
async fn imap_counts_and_deletes_an_empty_folder() {
    let server = TestServer::builder()
        .mailbox(TestMailbox::new("INBOX"))
        .mailbox(TestMailbox::new("Projects"))
        .mailbox(TestMailbox::new("Receipts").corpus(["plain-text-simple"]))
        .start()
        .await;
    let backend = imap_over(&server).await;

    counts_then_deletes_the_empty_folder(&backend).await;
}

#[tokio::test]
async fn an_imap_delete_the_server_refuses_is_a_rejection() {
    let server = TestServer::builder()
        .mailbox(TestMailbox::new("INBOX"))
        .start()
        .await;
    let backend = imap_over(&server).await;
    backend.connect().await.expect("connect");

    let error = backend
        .delete_mailbox("INBOX")
        .await
        .expect_err("the inbox cannot be deleted");

    assert!(matches!(error, BackendError::Rejected { .. }), "{error:?}");
    assert!(listed(&backend).await.contains(&"INBOX".to_owned()));
}
