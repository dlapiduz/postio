use postio_core::Command;
use postio_core::bridge::event_channel;
use postio_core::state::SharedState;
use postio_model::{Mailbox, MailboxId, MailboxRole, Operation};
use postio_session::actions::Actions;
use postio_storage::repository::{MailboxRepository, OperationQueueRepository};
use postio_storage::test_support;

struct World {
    database: postio_storage::Store,
    actions: Actions,
    account: postio_model::AccountId,
}

async fn world() -> World {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("a connection");
    let account = test_support::account(&connection).await;
    let mailboxes = MailboxRepository::new(&connection);
    let mut inbox = Mailbox::new(account.id, "INBOX", Some('/'));
    inbox.role = MailboxRole::Inbox;
    mailboxes.create(&mut inbox).await.expect("the inbox");
    let mut trash = Mailbox::new(account.id, "Trash", Some('/'));
    trash.role = MailboxRole::Trash;
    let trash = mailboxes.create(&mut trash).await.expect("the trash");
    for (path, parent) in [
        ("Trash/Old", Some(trash)),
        ("Projects", None),
        ("Taxes", None),
    ] {
        let mut folder = Mailbox::new(account.id, path, Some('/'));
        folder.parent_id = parent;
        mailboxes.create(&mut folder).await.expect("a folder");
    }
    let projects = mailboxes
        .by_path(account.id, "Projects")
        .await
        .expect("read")
        .expect("projects")
        .id;
    let mut child = Mailbox::new(account.id, "Projects/Harbour", Some('/'));
    child.parent_id = Some(projects);
    mailboxes.create(&mut child).await.expect("the child");
    World {
        actions: Actions::new(database.clone(), SharedState::default()),
        database,
        account: account.id,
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

    async fn rename(&self, mailbox: MailboxId, name: &str) -> Result<(), String> {
        self.run(Command::RenameFolder {
            mailbox: Some(mailbox),
            name: Some(name.to_owned()),
        })
        .await
    }

    async fn folder(&self, path: &str) -> Option<Mailbox> {
        let connection = self.database.connect().await.expect("a connection");
        MailboxRepository::new(&connection)
            .by_path(self.account, path)
            .await
            .expect("read")
    }

    async fn id(&self, path: &str) -> MailboxId {
        self.folder(path).await.expect(path).id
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

    async fn land_the_queue(&self) {
        let connection = self.database.connect().await.expect("a connection");
        let queue = OperationQueueRepository::new(&connection);
        let mailboxes = MailboxRepository::new(&connection);
        for row in queue
            .pending(
                self.account,
                jiff::Timestamp::now() + jiff::SignedDuration::from_hours(24),
            )
            .await
            .expect("the queue")
        {
            queue.delete(row.id).await.expect("landed");
        }
        for mut mailbox in mailboxes
            .list_for_account(self.account)
            .await
            .expect("the folders")
        {
            mailbox.pending_rename = None;
            mailboxes.update(&mailbox).await.expect("settled");
        }
    }
}

#[tokio::test]
async fn a_renamed_folder_keeps_its_id_and_its_children_follow() {
    let world = world().await;
    let projects = world.id("Projects").await;
    let harbour = world.id("Projects/Harbour").await;

    world.rename(projects, "Work").await.expect("renamed");

    let work = world.folder("Work").await.expect("the new path at once");
    assert_eq!(work.id, projects, "the same row, so its mail stays put");
    assert_eq!(work.name, "Work");
    assert_eq!(work.pending_rename.as_deref(), Some("Projects"));
    let child = world.folder("Work/Harbour").await.expect("the child moved");
    assert_eq!(child.id, harbour);
    assert_eq!(child.pending_rename.as_deref(), Some("Projects/Harbour"));
    assert!(world.folder("Projects").await.is_none());
    assert_eq!(
        world.queued().await,
        vec![Operation::RenameMailbox {
            mailbox: projects,
            from: "Projects".to_owned(),
        }]
    );
}

#[tokio::test]
async fn names_and_folders_that_cannot_be_renamed_are_refused() {
    let world = world().await;
    let projects = world.id("Projects").await;
    for (folder, name, why) in [
        (projects, "   ", "an empty name"),
        (projects, "taxes", "a sibling's name, whatever the case"),
        (projects, "Sent", "a top-level role's name"),
        (projects, "a/b", "a delimiter inside one name"),
        (world.id("Trash").await, "Bin", "a role folder"),
        (world.id("Trash/Old").await, "Older", "a folder under Trash"),
    ] {
        assert!(
            world.rename(folder, name).await.is_err(),
            "{why} was accepted"
        );
    }
    assert!(world.queued().await.is_empty(), "a refusal queues nothing");
}

#[tokio::test]
async fn undo_before_the_sync_collapses_the_rename_to_nothing() {
    let world = world().await;
    let projects = world.id("Projects").await;
    world.rename(projects, "Work").await.expect("renamed");

    world.run(Command::Undo).await.expect("undone");

    let back = world
        .folder("Projects")
        .await
        .expect("the old name is back");
    assert_eq!(back.id, projects);
    assert_eq!(back.pending_rename, None);
    let child = world
        .folder("Projects/Harbour")
        .await
        .expect("the child too");
    assert_eq!(child.pending_rename, None);
    assert!(
        world.queued().await.is_empty(),
        "nothing for the server to do"
    );
}

#[tokio::test]
async fn undo_after_the_sync_renames_it_back_on_the_server() {
    let world = world().await;
    let projects = world.id("Projects").await;
    world.rename(projects, "Work").await.expect("renamed");
    world.land_the_queue().await;

    world.run(Command::Undo).await.expect("undone");

    let back = world
        .folder("Projects")
        .await
        .expect("the old name is back");
    assert_eq!(back.pending_rename.as_deref(), Some("Work"));
    assert_eq!(
        world.queued().await,
        vec![Operation::RenameMailbox {
            mailbox: projects,
            from: "Work".to_owned(),
        }]
    );
}
