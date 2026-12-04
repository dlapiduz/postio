use postio_account::backend::{MailBackend, MailboxFilter, MockBackend, MockMailbox};
use postio_model::{
    AccountId, Mailbox, MailboxId, Message, Operation, OperationTarget, RoleOverrides,
};
use postio_storage::Connection;
use postio_storage::repository::{MailboxRepository, MessageRepository, OperationQueueRepository};
use postio_storage::test_support;
use postio_sync::Drainer;

fn at(hour: u32) -> jiff::Timestamp {
    jiff::civil::datetime(2026, 11, 30, hour as i8, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .unwrap()
        .timestamp()
}

async fn server(also: &[&str]) -> MockBackend {
    let mut builder = MockBackend::builder()
        .mailbox(MockMailbox::new("INBOX").delimiter('/'))
        .mailbox(MockMailbox::new("Projects").delimiter('/'))
        .mailbox(MockMailbox::new("Projects/Harbour").delimiter('/'));
    for path in also {
        builder = builder.mailbox(MockMailbox::new(*path).delimiter('/'));
    }
    let backend = builder.build();
    backend.connect().await.expect("connect");
    backend
}

struct Local {
    account: AccountId,
    inbox: MailboxId,
    folder: MailboxId,
    child: MailboxId,
}

async fn renamed_locally(connection: &Connection) -> Local {
    let account = test_support::account(connection).await;
    let inbox = test_support::mailbox(connection, &account, "INBOX")
        .await
        .id;
    let mailboxes = MailboxRepository::new(connection);
    let mut folder = Mailbox::new(account.id, "Work", Some('/'));
    folder.pending_rename = Some("Projects".to_owned());
    let folder = mailboxes.create(&mut folder).await.expect("the folder");
    let mut child = Mailbox::new(account.id, "Work/Harbour", Some('/'));
    child.parent_id = Some(folder);
    child.pending_rename = Some("Projects/Harbour".to_owned());
    let child = mailboxes.create(&mut child).await.expect("the child");
    OperationQueueRepository::new(connection)
        .enqueue(
            account.id,
            OperationTarget::Mailbox(folder),
            &Operation::RenameMailbox {
                mailbox: folder,
                from: "Projects".to_owned(),
            },
            at(9),
        )
        .await
        .expect("enqueue the rename");
    Local {
        account: account.id,
        inbox,
        folder,
        child,
    }
}

async fn row(connection: &Connection, id: MailboxId) -> Mailbox {
    MailboxRepository::new(connection)
        .get(id)
        .await
        .expect("read the folder")
        .expect("the folder is still here")
}

async fn server_paths(backend: &MockBackend) -> Vec<String> {
    let mut paths: Vec<String> = backend
        .list_mailboxes(&MailboxFilter::all())
        .await
        .expect("list")
        .into_iter()
        .map(|summary| summary.path)
        .collect();
    paths.sort();
    paths
}

#[tokio::test]
async fn a_queued_rename_lands_on_the_server_and_stops_being_pending() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let local = renamed_locally(&connection).await;
    let backend = server(&[]).await;

    let report = Drainer::new(&backend)
        .drain(&connection, local.account, at(10))
        .await
        .expect("drain");

    assert_eq!(report.applied, 1, "{report:?}");
    assert_eq!(
        server_paths(&backend).await,
        ["INBOX", "Work", "Work/Harbour"]
    );
    assert_eq!(row(&connection, local.folder).await.pending_rename, None);
    assert_eq!(row(&connection, local.child).await.pending_rename, None);
    assert!(
        report.mailboxes_changed,
        "the folder list changed, so the sidebar must hear it"
    );
}

#[tokio::test]
async fn a_refused_rename_restores_the_old_name_and_is_said() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let local = renamed_locally(&connection).await;
    let backend = server(&["Work"]).await;

    let report = Drainer::new(&backend)
        .drain(&connection, local.account, at(10))
        .await
        .expect("drain");

    assert_eq!(report.failed.len(), 1, "{report:?}");
    let said = report.failed[0].said();
    assert!(
        said.starts_with("Folder not renamed") && said.contains("already exists"),
        "what did not happen, then the server's own why: {said}"
    );
    let folder = row(&connection, local.folder).await;
    assert_eq!(
        (folder.path.as_str(), folder.name.as_str()),
        ("Projects", "Projects")
    );
    assert_eq!(folder.pending_rename, None);
    let child = row(&connection, local.child).await;
    assert_eq!(child.path, "Projects/Harbour");
    assert_eq!(child.pending_rename, None);
    assert!(report.mailboxes_changed);
}

#[tokio::test]
async fn a_reconnect_that_lists_only_the_old_path_keeps_the_renamed_row() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let local = renamed_locally(&connection).await;
    let backend = server(&[]).await;

    let listed = backend
        .list_mailboxes(&MailboxFilter::all())
        .await
        .expect("list");
    postio_sync::discover::reconcile(
        &connection,
        local.account,
        &listed,
        &RoleOverrides::default(),
    )
    .await
    .expect("reconcile");

    let folder = row(&connection, local.folder).await;
    assert_eq!(folder.path, "Work", "the person's name stands");
    assert!(folder.selectable, "not retired for being unlisted");
    assert!(row(&connection, local.child).await.selectable);
    let paths: Vec<String> = MailboxRepository::new(&connection)
        .list_for_account(local.account)
        .await
        .expect("the folders")
        .into_iter()
        .map(|mailbox| mailbox.path)
        .collect();
    assert!(
        !paths.iter().any(|path| path.starts_with("Projects")),
        "the old path is the same folder, not a new one: {paths:?}"
    );
}

#[tokio::test]
async fn a_move_into_a_folder_still_being_renamed_waits_for_the_rename() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let local = renamed_locally(&connection).await;
    let backend = server(&["Work"]).await;

    let mut message = Message::new(local.account, local.inbox, at(8));
    message.server.remote_id = Some(postio_model::RemoteId::new("1:1"));
    let message = MessageRepository::new(&connection)
        .create(&mut message)
        .await
        .expect("a message");
    let queue = OperationQueueRepository::new(&connection);
    let rename = queue
        .pending(local.account, at(10))
        .await
        .expect("the queue")[0]
        .id;
    queue.delete(rename).await.expect("only the move is left");
    queue
        .enqueue(
            local.account,
            OperationTarget::Message(message),
            &Operation::Move {
                from: local.inbox,
                to: local.folder,
            },
            at(9),
        )
        .await
        .expect("enqueue the move");

    let report = Drainer::new(&backend)
        .drain(&connection, local.account, at(10))
        .await
        .expect("drain");

    assert!(
        report.failed.is_empty(),
        "its folder's server name is not settled yet: {report:?}"
    );
    assert_eq!(report.deferred, 1, "{report:?}");
}
