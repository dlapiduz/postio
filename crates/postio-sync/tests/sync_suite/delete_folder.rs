use postio_account::backend::{MailBackend, MailboxFilter, MockBackend, MockMailbox, MockMessage};
use postio_model::{AccountId, Mailbox, MailboxId, MailboxRole, Operation, OperationTarget};
use postio_storage::Connection;
use postio_storage::repository::{MailboxRepository, OperationQueueRepository};
use postio_storage::test_support;
use postio_sync::Drainer;

fn at(hour: u32) -> jiff::Timestamp {
    jiff::civil::datetime(2026, 11, 30, hour as i8, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .unwrap()
        .timestamp()
}

async fn server(folder: MockMailbox) -> MockBackend {
    let backend = MockBackend::builder()
        .mailbox(MockMailbox::new("INBOX"))
        .mailbox(folder)
        .build();
    backend.connect().await.expect("connect");
    backend
}

async fn on_server(backend: &MockBackend, path: &str) -> bool {
    backend
        .list_mailboxes(&MailboxFilter::all())
        .await
        .expect("list")
        .iter()
        .any(|summary| summary.path == path)
}

async fn a_folder_being_deleted(connection: &Connection, path: &str) -> (AccountId, MailboxId) {
    let account = test_support::account(connection).await;
    test_support::mailbox(connection, &account, "INBOX").await;
    let mut folder = Mailbox::new(account.id, path, Some('/'));
    folder.role = MailboxRole::Regular;
    folder.pending_delete = true;
    let folder = MailboxRepository::new(connection)
        .create(&mut folder)
        .await
        .expect("the hidden folder");
    OperationQueueRepository::new(connection)
        .enqueue(
            account.id,
            OperationTarget::Mailbox(folder),
            &Operation::DeleteMailbox { mailbox: folder },
            at(9),
        )
        .await
        .expect("enqueue the delete");
    (account.id, folder)
}

async fn row(connection: &Connection, folder: MailboxId) -> Option<Mailbox> {
    MailboxRepository::new(connection)
        .get(folder)
        .await
        .expect("read the folder")
}

#[tokio::test]
async fn an_empty_folder_is_deleted_on_the_server_and_its_row_goes() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, folder) = a_folder_being_deleted(&connection, "Receipts").await;
    let backend = server(MockMailbox::new("Receipts")).await;

    let report = Drainer::new(&backend)
        .drain(&connection, account, at(10))
        .await
        .expect("drain");

    assert_eq!(report.applied, 1, "{report:?}");
    assert!(!on_server(&backend, "Receipts").await);
    assert!(row(&connection, folder).await.is_none());
    assert!(report.mailboxes_changed);
}

#[tokio::test]
async fn a_folder_with_mail_on_the_server_is_kept_and_comes_back() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, folder) = a_folder_being_deleted(&connection, "Receipts").await;
    let backend = server(MockMailbox::new("Receipts").message(MockMessage::new(
        "Subject: kept\r\nFrom: ada@example.com\r\n\r\nbody\r\n",
    )))
    .await;

    let report = Drainer::new(&backend)
        .drain(&connection, account, at(10))
        .await
        .expect("drain");

    assert!(on_server(&backend, "Receipts").await, "nothing deleted");
    assert!(
        !row(&connection, folder)
            .await
            .expect("the row is kept")
            .pending_delete,
        "the folder is listed again"
    );
    assert_eq!(report.failed.len(), 1, "{report:?}");
    assert_eq!(
        report.failed[0].said(),
        "Folder not deleted \u{2014} it has mail on the server"
    );
    assert!(report.mailboxes_changed);
}

#[tokio::test]
async fn a_folder_already_gone_from_the_server_counts_as_deleted() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, folder) = a_folder_being_deleted(&connection, "Receipts").await;
    let backend = server(MockMailbox::new("Elsewhere")).await;

    let report = Drainer::new(&backend)
        .drain(&connection, account, at(10))
        .await
        .expect("drain");

    assert!(report.failed.is_empty(), "{report:?}");
    assert!(row(&connection, folder).await.is_none());
}
