use postio_core::Command;
use postio_core::bridge::event_channel;
use postio_core::state::SharedState;
use postio_model::{AccountId, Mailbox, MailboxId, MailboxRole, Message};
use postio_session::actions::Actions;
use postio_storage::repository::{MailboxRepository, MessageRepository};
use postio_storage::test_support;
use postio_storage::test_support::counting::{counted_async, plan_steps};

struct Store {
    database: postio_storage::Store,
    actions: Actions,
    account: AccountId,
    inbox: MailboxId,
}

/// `messages` in the inbox and `folders` siblings beside it: what a long-lived account grows.
async fn store(messages: usize, folders: usize) -> Store {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("a connection");
    let account = test_support::account(&connection).await;
    let mailboxes = MailboxRepository::new(&connection);
    let mut inbox = Mailbox::new(account.id, "INBOX", Some('/'));
    inbox.role = MailboxRole::Inbox;
    let inbox = mailboxes.create(&mut inbox).await.expect("the inbox");
    for n in 0..folders {
        let mut folder = Mailbox::new(account.id, &format!("Folder {n:03}"), Some('/'));
        folder.role = MailboxRole::Regular;
        mailboxes.create(&mut folder).await.expect("a folder");
    }
    let repository = MessageRepository::new(&connection);
    for _ in 0..messages {
        let mut message = Message::new(account.id, inbox, jiff::Timestamp::now());
        repository.create(&mut message).await.expect("a message");
    }
    Store {
        actions: Actions::new(database.clone(), SharedState::default()),
        database,
        account: account.id,
        inbox,
    }
}

impl Store {
    async fn folder(&self, path: &str) -> MailboxId {
        let connection = self.database.connect().await.expect("a connection");
        MailboxRepository::new(&connection)
            .by_path(self.account, path)
            .await
            .expect("read")
            .unwrap_or_else(|| panic!("no folder {path}"))
            .id
    }

    /// What `command` costs in statements, which counts its writes along with its reads.
    async fn statements(&self, command: Command) -> usize {
        let (sink, _events) = event_channel();
        let mut outcome = Ok(());
        let counts = counted_async(async || {
            outcome = self.actions.run(&command, &sink).await;
        })
        .await;
        outcome.unwrap_or_else(|error| panic!("{command:?} was refused: {error}"));
        counts.statements
    }
}

async fn costs(messages: usize, folders: usize) -> [usize; 3] {
    let store = store(messages, folders).await;
    let create = store
        .statements(Command::CreateFolder {
            account: Some(store.account),
            parent: None,
            name: Some("Projects".to_owned()),
        })
        .await;
    let projects = store.folder("Projects").await;
    let rename = store
        .statements(Command::RenameFolder {
            mailbox: Some(projects),
            name: Some("Plans".to_owned()),
        })
        .await;
    let delete = store
        .statements(Command::DeleteFolder {
            mailbox: Some(projects),
        })
        .await;
    assert_ne!(store.inbox, projects);
    [create, rename, delete]
}

#[tokio::test]
async fn a_folder_verb_costs_the_same_statements_whatever_the_mailbox_holds() {
    let few = costs(5, 3).await;
    let many = costs(120, 3).await;
    assert!(
        few.iter().all(|&cost| cost > 0),
        "nothing was counted: {few:?}"
    );
    assert_eq!(
        few, many,
        "(create, rename, delete) over 5 messages, then 120: a folder verb must not read per message"
    );
}

#[tokio::test]
async fn a_folder_verb_costs_the_same_statements_however_many_folders_there_are() {
    let few = costs(5, 3).await;
    let many = costs(5, 60).await;
    assert_eq!(
        few, many,
        "(create, rename, delete) beside 3 folders, then 60: one list read, not one per folder"
    );
}

#[tokio::test]
async fn the_folder_list_is_one_read_that_scans_nothing_that_grows() {
    for folders in [3, 60] {
        let store = store(40, folders).await;
        let connection = store.database.connect().await.expect("a connection");
        let mut listed = 0;
        let counts = counted_async(async || {
            listed = MailboxRepository::new(&connection)
                .list_for_account(store.account)
                .await
                .expect("the folders")
                .len();
        })
        .await;
        assert_eq!(listed, folders + 1);
        assert_eq!(
            counts.statements, 1,
            "the places and the move picker read {folders} folders in one statement"
        );
    }
    let store = store(40, 3).await;
    let connection = store.database.connect().await.expect("a connection");
    let plan = plan_steps(
        &connection,
        "SELECT 1 FROM mailboxes m WHERE m.account_id = ?1 AND m.pending_delete = 0 ORDER BY m.path",
    )
    .await
    .expect("a plan")
    .join("\n");
    for table in postio_storage::test_support::counting::GROWING_TABLES {
        assert!(
            !plan.contains(&format!("SCAN {table}")),
            "the folder list scans {table}: {plan}"
        );
    }
}
