use postio_core::Command;
use postio_core::bridge::event_channel;
use postio_core::state::SharedState;
use postio_model::{AccountId, Mailbox, MailboxId, MailboxRole, Message, Operation};
use postio_session::actions::Actions;
use postio_storage::repository::{MailboxRepository, MessageRepository, OperationQueueRepository};
use postio_storage::test_support;

struct World {
    database: postio_storage::Store,
    actions: Actions,
    account: AccountId,
    inbox: MailboxId,
}

async fn world() -> World {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("a connection");
    let account = test_support::account(&connection).await;
    let mut inbox = Mailbox::new(account.id, "INBOX", Some('/'));
    inbox.role = MailboxRole::Inbox;
    let inbox = MailboxRepository::new(&connection)
        .create(&mut inbox)
        .await
        .expect("the inbox");
    World {
        actions: Actions::new(database.clone(), SharedState::default()),
        database,
        account: account.id,
        inbox,
    }
}

impl World {
    async fn run(&self, command: Command) -> Result<(), String> {
        let (sink, _events) = event_channel();
        self.actions
            .run(&command, &sink)
            .await
            .map_err(|error| error.to_string())
    }

    async fn delete(&self, folder: MailboxId) -> Result<(), String> {
        self.run(Command::DeleteFolder {
            mailbox: Some(folder),
        })
        .await
    }

    async fn synced(&self, path: &str) -> MailboxId {
        let connection = self.database.connect().await.expect("a connection");
        let mut folder = Mailbox::new(self.account, path, Some('/'));
        folder.role = MailboxRole::Regular;
        if let Some((parent, _)) = path.rsplit_once('/') {
            folder.parent_id = MailboxRepository::new(&connection)
                .by_path(self.account, parent)
                .await
                .expect("read")
                .map(|parent| parent.id);
        }
        MailboxRepository::new(&connection)
            .create(&mut folder)
            .await
            .expect("the folder")
    }

    async fn row(&self, folder: MailboxId) -> Option<Mailbox> {
        let connection = self.database.connect().await.expect("a connection");
        MailboxRepository::new(&connection)
            .get(folder)
            .await
            .expect("read")
    }

    async fn listed(&self) -> Vec<String> {
        let connection = self.database.connect().await.expect("a connection");
        MailboxRepository::new(&connection)
            .list_for_account(self.account)
            .await
            .expect("list")
            .into_iter()
            .map(|folder| folder.path)
            .collect()
    }

    async fn queued(&self) -> Vec<Operation> {
        let connection = self.database.connect().await.expect("a connection");
        OperationQueueRepository::new(&connection)
            .pending(
                self.account,
                jiff::Timestamp::now() + jiff::SignedDuration::from_hours(24),
            )
            .await
            .expect("the queue")
            .into_iter()
            .map(|row| row.operation)
            .collect()
    }

    async fn server_agreed(&self, folder: MailboxId) {
        let connection = self.database.connect().await.expect("a connection");
        MailboxRepository::new(&connection)
            .delete(folder)
            .await
            .expect("drop the row");
    }

    async fn put_mail_in(&self, folder: MailboxId) {
        let connection = self.database.connect().await.expect("a connection");
        let mut message = Message::new(self.account, folder, jiff::Timestamp::now());
        MessageRepository::new(&connection)
            .create(&mut message)
            .await
            .expect("a message");
    }

    async fn server_agreed_create(&self) {
        let connection = self.database.connect().await.expect("a connection");
        let queue = OperationQueueRepository::new(&connection);
        for row in queue
            .pending(
                self.account,
                jiff::Timestamp::now() + jiff::SignedDuration::from_hours(24),
            )
            .await
            .expect("the queue")
        {
            queue
                .mark_done(row.id, jiff::Timestamp::now())
                .await
                .expect("settled");
        }
    }
}

#[tokio::test]
async fn an_empty_folder_is_hidden_at_once_and_its_delete_is_queued() {
    let world = world().await;
    let folder = world.synced("Receipts").await;

    world.delete(folder).await.expect("deleted");

    let row = world.row(folder).await.expect("hidden, not dropped");
    assert!(row.pending_delete);
    assert!(
        !world.listed().await.contains(&"Receipts".to_owned()),
        "a folder being deleted is gone from every listing"
    );
    assert_eq!(
        world.queued().await,
        vec![Operation::DeleteMailbox { mailbox: folder }]
    );
}

#[tokio::test]
async fn a_folder_that_is_not_empty_is_refused_and_nothing_is_written() {
    let world = world().await;
    let with_mail = world.synced("Receipts").await;
    world.put_mail_in(with_mail).await;
    let parent = world.synced("Projects").await;
    world.synced("Projects/Harbour").await;
    let moved_into = world.synced("Taxes").await;
    let connection = world.database.connect().await.expect("a connection");
    OperationQueueRepository::new(&connection)
        .enqueue(
            world.account,
            postio_model::OperationTarget::Mailbox(world.inbox),
            &Operation::Move {
                from: world.inbox,
                to: moved_into,
            },
            jiff::Timestamp::now(),
        )
        .await
        .expect("a move on its way in");
    let before = world.queued().await;

    for (folder, why) in [
        (with_mail, "a message"),
        (parent, "a subfolder"),
        (moved_into, "a move queued into it"),
    ] {
        assert_eq!(
            world.delete(folder).await,
            Err("Folder isn't empty".to_owned()),
            "a folder holding {why}"
        );
        assert!(!world.row(folder).await.expect("kept").pending_delete);
    }
    assert_eq!(world.queued().await, before, "a refusal queues nothing");
}

#[tokio::test]
async fn the_inbox_and_role_folders_are_not_deleted() {
    let world = world().await;
    assert!(world.delete(world.inbox).await.is_err());
    assert!(!world.row(world.inbox).await.expect("kept").pending_delete);
}

#[tokio::test]
async fn undo_while_queued_drops_the_delete_and_shows_the_folder() {
    let world = world().await;
    let folder = world.synced("Receipts").await;
    world.delete(folder).await.expect("deleted");

    world.run(Command::Undo).await.expect("undone");

    let row = world.row(folder).await.expect("the same row");
    assert!(!row.pending_delete);
    assert!(world.listed().await.contains(&"Receipts".to_owned()));
    assert!(world.queued().await.is_empty(), "the delete never runs");
}

#[tokio::test]
async fn undo_after_the_sync_creates_the_folder_again_under_its_id() {
    let world = world().await;
    let parent = world.synced("Projects").await;
    let folder = world.synced("Projects/Harbour").await;
    world.delete(folder).await.expect("deleted");
    world.server_agreed(folder).await;

    world.run(Command::Undo).await.expect("undone");

    let row = world.row(folder).await.expect("back under the same id");
    assert_eq!(row.path, "Projects/Harbour");
    assert_eq!(row.parent_id, Some(parent));
    assert!(row.pending_create && !row.pending_delete);
    assert_eq!(
        world.queued().await,
        vec![Operation::CreateMailbox { mailbox: folder }]
    );
}

#[tokio::test]
async fn undoing_a_synced_create_deletes_the_folder_on_the_server() {
    let world = world().await;
    world
        .run(Command::CreateFolder {
            account: Some(world.account),
            parent: None,
            name: Some("Receipts".to_owned()),
        })
        .await
        .expect("created");
    let connection = world.database.connect().await.expect("a connection");
    let mut row = MailboxRepository::new(&connection)
        .by_path(world.account, "Receipts")
        .await
        .expect("read")
        .expect("the folder");
    row.pending_create = false;
    MailboxRepository::new(&connection)
        .update(&row)
        .await
        .expect("the create landed");
    world.server_agreed_create().await;

    world.run(Command::Undo).await.expect("undone");

    assert!(world.row(row.id).await.expect("hidden").pending_delete);
    assert_eq!(
        world.queued().await,
        vec![Operation::DeleteMailbox { mailbox: row.id }]
    );
}

#[tokio::test]
async fn a_folder_whose_rename_is_still_queued_is_not_deleted_yet() {
    let world = world().await;
    let folder = world.synced("Receipts").await;
    world
        .run(Command::RenameFolder {
            mailbox: Some(folder),
            name: Some("Bills".to_owned()),
        })
        .await
        .expect("renamed");

    assert!(
        world.delete(folder).await.is_err(),
        "discovery finds a renaming folder by its old path only while it is listed"
    );
    assert!(!world.row(folder).await.expect("kept").pending_delete);
}
