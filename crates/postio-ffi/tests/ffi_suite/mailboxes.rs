use postio_ffi::{MailboxRoleFfi, Session, SessionOptions};
use postio_model::Message;
use postio_storage::repository::MessageRepository;
use postio_storage::test_support;

async fn seeded() -> std::sync::Arc<Session> {
    let database = test_support::memory().await;
    {
        let connection = database.connect().await.expect("a connection");
        let (account, inbox) = test_support::account_with_inbox(&connection).await;
        test_support::mailbox(&connection, &account, "Archive").await;
        let mut message = Message::new(account.id, inbox, jiff::Timestamp::now());
        MessageRepository::new(&connection)
            .create(&mut message)
            .await
            .expect("a message");
    }
    Session::open(SessionOptions::in_memory_with(database)).expect("a session")
}

#[tokio::test(flavor = "multi_thread")]
async fn the_folder_tree_crosses() {
    let session = seeded().await;
    let folders = session.mailboxes().await;
    assert!(
        folders.len() >= 2,
        "expected at least the inbox and the archive, got {}",
        folders.len()
    );
    let inbox = folders
        .iter()
        .find(|folder| folder.role == MailboxRoleFfi::Inbox)
        .expect("the inbox is in the tree, by role rather than by name");
    assert!(!inbox.name.is_empty());
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_with_no_account_has_no_folders() {
    let session = Session::open(SessionOptions::in_memory()).expect("a session");
    assert!(session.mailboxes().await.is_empty());
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_sidebars_view_rows_cross_the_boundary() {
    let session = seeded().await;
    let folders = session.mailboxes().await;

    for role in [MailboxRoleFfi::Flagged, MailboxRoleFfi::Snoozed] {
        let row = folders
            .iter()
            .find(|folder| folder.role == role)
            .unwrap_or_else(|| panic!("{role:?} never reached the frontend"));
        assert!(
            row.special,
            "{role:?} belongs in the special section, not among the folders"
        );
        assert!(row.selectable, "{role:?} is a row a person can open");
        assert!(
            !row.name.is_empty(),
            "{role:?} has nothing to draw as a label"
        );
    }

    assert!(
        !folders
            .iter()
            .any(|folder| folder.role == MailboxRoleFfi::Outbox),
        "an empty Outbox was drawn"
    );
    session.shutdown();
}
