const OPEN_PHASES: &[postio_storage::repository::MovePhase] = &[
    postio_storage::repository::MovePhase::Copying,
    postio_storage::repository::MovePhase::Unconfirmed,
    postio_storage::repository::MovePhase::Confirmed,
];

use jiff::{SignedDuration, Timestamp};
use postio_core::bridge::EventSink;
use postio_core::dispatch::DispatcherBuilder;
use postio_core::state::{SharedState, ViewScope};
use postio_core::{Command, CommandError, CommandId, Event, MessageTarget};
use postio_model::{AccountId, DraftState, ThreadId};
use postio_session::actions::{Actions, WIRED, wire};
use postio_storage::Store;
use postio_storage::repository::{FlagSource, MessageSet};

async fn dispatcher(actions: Actions) -> postio_core::Dispatcher {
    wire(DispatcherBuilder::new(), actions).build()
}

use postio_core::bridge::{EventStream, event_channel};
use postio_core::state::AppState;
use postio_model::mailbox::MailboxRole;
use postio_model::{Account, Flag, MailboxId, Message, MessageId, Operation, OperationTarget};
use postio_storage::repository::{
    AccountRepository, MailboxRepository, MessageRepository, OperationQueueRepository,
    ThreadRepository,
};
use postio_storage::test_support;

struct World {
    database: Store,
    account: Account,
    inbox: MailboxId,
    archive: MailboxId,
    trash: MailboxId,
    actions: Actions,
    state: SharedState,
    sink: EventSink,
    events: EventStream,
    quiet: EventSink,
}

struct Elsewhere {
    account: Account,
    inbox: MailboxId,
    archive: MailboxId,
}

async fn world() -> World {
    let database = test_support::memory().await;
    let (account, inbox, archive, trash) = {
        let connection = database.connect().await.expect("a connection");
        let (account, inbox) = test_support::account_with_inbox(&connection).await;
        let archive = test_support::mailbox(&connection, &account, "Archive")
            .await
            .id;
        let trash = test_support::mailbox(&connection, &account, "Trash")
            .await
            .id;
        (account, inbox, archive, trash)
    };
    let state = SharedState::default();
    let (sink, events) = event_channel();
    let (quiet, _) = event_channel();
    World {
        actions: Actions::new(database.clone(), state.clone()),
        database,
        account,
        inbox,
        archive,
        trash,
        state,
        sink,
        events,
        quiet,
    }
}

impl World {
    async fn message(&self, mailbox: MailboxId, flags: &[Flag]) -> MessageId {
        let connection = self.database.connect().await.expect("a connection");
        let mut message = Message::new(self.account.id, mailbox, Timestamp::now());
        for flag in flags {
            message.flags.insert(flag.clone());
        }
        MessageRepository::new(&connection)
            .create(&mut message)
            .await
            .expect("a message")
    }

    async fn looking_at(
        &self,
        mailbox: MailboxId,
        selected: &[MessageId],
        focus: Option<MessageId>,
    ) {
        self.state
            .update(&self.quiet, |app: &mut AppState| app.open_mailbox(mailbox));
        self.state.update(&self.quiet, |app: &mut AppState| {
            app.select(selected.to_vec(), focus)
        });
    }

    async fn everything_in(&self, mailbox: MailboxId) {
        self.state
            .update(&self.quiet, |app: &mut AppState| app.open_mailbox(mailbox));
        self.state
            .update(&self.quiet, |app: &mut AppState| app.select_all());
    }

    async fn second_account(&self) -> Elsewhere {
        let connection = self.database.connect().await.expect("a connection");
        let mut account = Account::new(
            "Away",
            postio_model::EmailAddress::new(Some("Away User"), "away@example.com"),
        );
        account.incoming.host = "imap.example.com".to_owned();
        account.outgoing.host = "smtp.example.com".to_owned();
        AccountRepository::new(&connection)
            .create(&mut account)
            .await
            .expect("a second account");
        let inbox = test_support::mailbox(&connection, &account, "INBOX")
            .await
            .id;
        let archive = test_support::mailbox(&connection, &account, "Archive")
            .await
            .id;
        Elsewhere {
            account,
            inbox,
            archive,
        }
    }

    async fn message_for(
        &self,
        account: &Account,
        mailbox: MailboxId,
        flags: &[Flag],
    ) -> MessageId {
        let connection = self.database.connect().await.expect("a connection");
        let mut message = Message::new(account.id, mailbox, Timestamp::now());
        for flag in flags {
            message.flags.insert(flag.clone());
        }
        MessageRepository::new(&connection)
            .create(&mut message)
            .await
            .expect("a message")
    }

    async fn everything_unified(&self, accounts: &[AccountId]) {
        let accounts = accounts.to_vec();
        self.state.update(&self.quiet, |app: &mut AppState| {
            app.open_view(ViewScope::Unified {
                accounts: accounts.clone(),
            })
        });
        self.state
            .update(&self.quiet, |app: &mut AppState| app.select_all());
    }

    async fn everything_flagged(&self) {
        let account = self.account.id;
        self.state.update(&self.quiet, |app: &mut AppState| {
            app.open_view(postio_core::state::ViewScope::Flagged(account))
        });
        self.state
            .update(&self.quiet, |app: &mut AppState| app.select_all());
    }

    async fn flag(&self, message: MessageId, flag: Flag) {
        let connection = self.database.connect().await.expect("a connection");
        let repository = MessageRepository::new(&connection);
        let mut flags = repository
            .get(message)
            .await
            .expect("a read")
            .expect("the message is still there")
            .flags;
        flags.insert(flag);
        repository
            .set_flags(message, &flags, FlagSource::Server)
            .await
            .expect("dress the message");
    }

    async fn count_in(&self, mailbox: MailboxId) -> u32 {
        let connection = self.database.connect().await.expect("a connection");
        MessageRepository::new(&connection)
            .count_set(&MessageSet::in_mailbox(mailbox))
            .await
            .expect("a count")
    }

    async fn run(&self, command: Command) -> Result<(), CommandError> {
        self.actions.run(&command, &self.sink).await
    }

    async fn drained(&self) -> Vec<Event> {
        let mut events = Vec::new();
        while let Some(event) = self.events.try_next() {
            events.push(event);
        }
        events
    }

    async fn two_sent_folders(&self) -> (MailboxId, MailboxId) {
        let connection = self.database.connect().await.expect("a connection");
        let sent = test_support::mailbox(&connection, &self.account, "Sent").await;
        let sent_messages =
            test_support::mailbox(&connection, &self.account, "Sent Messages").await;
        (sent.id, sent_messages.id)
    }

    async fn wearing(&self, role: postio_model::MailboxRole) -> Vec<MailboxId> {
        let connection = self.database.connect().await.expect("a connection");
        MailboxRepository::new(&connection)
            .list_for_account(self.account.id)
            .await
            .expect("a read")
            .into_iter()
            .filter(|mailbox| mailbox.role == role && mailbox.selectable)
            .map(|mailbox| mailbox.id)
            .collect()
    }

    async fn mapped(&self, role: postio_model::MailboxRole) -> Option<String> {
        let connection = self.database.connect().await.expect("a connection");
        postio_storage::repository::MailboxRoleRepository::new(&connection)
            .for_account(self.account.id)
            .await
            .expect("a read")
            .into_iter()
            .find(|(mapped, _)| *mapped == role)
            .map(|(_, path)| path)
    }

    async fn map_sent_to(&self, path: Option<&str>) -> Result<(), CommandError> {
        self.run(Command::MapMailboxRole {
            account: Some(self.account.id),
            role: Some(postio_model::MailboxRole::Sent),
            path: path.map(str::to_owned),
        })
        .await
    }

    async fn mailbox_of(&self, message: MessageId) -> MailboxId {
        let connection = self.database.connect().await.expect("a connection");
        MessageRepository::new(&connection)
            .get(message)
            .await
            .expect("a read")
            .expect("the message is still there")
            .mailbox_id
    }

    async fn label(&self, name: &str) -> postio_model::LabelId {
        let connection = self.database.connect().await.expect("a connection");
        let mut label = postio_model::Label::new(self.account.id, name);
        postio_storage::repository::LabelRepository::new(&connection)
            .create(&mut label)
            .await
            .expect("create a label")
    }

    async fn labels_of(&self, message: MessageId) -> Vec<postio_model::LabelId> {
        let connection = self.database.connect().await.expect("a connection");
        postio_storage::repository::LabelRepository::new(&connection)
            .for_message(message)
            .await
            .expect("a read")
    }

    async fn flags_of(&self, message: MessageId) -> postio_model::FlagSet {
        let connection = self.database.connect().await.expect("a connection");
        MessageRepository::new(&connection)
            .get(message)
            .await
            .expect("a read")
            .expect("the message is still there")
            .flags
    }

    async fn snoozed_until_of(&self, message: MessageId) -> Option<Timestamp> {
        let connection = self.database.connect().await.expect("a connection");
        MessageRepository::new(&connection)
            .get(message)
            .await
            .expect("a read")
            .expect("the message is still there")
            .snoozed_until
    }

    async fn queued(&self) -> Vec<(OperationTarget, Operation)> {
        let connection = self.database.connect().await.expect("a connection");
        OperationQueueRepository::new(&connection)
            .pending(self.account.id, Timestamp::now())
            .await
            .expect("a read")
            .into_iter()
            .map(|row| (row.target, row.operation))
            .collect()
    }
}

async fn completion(events: &[Event]) -> Option<(&str, bool)> {
    events.iter().find_map(|event| match event {
        Event::ActionCompleted {
            description,
            undoable,
        } => Some((description.as_str(), *undoable)),
        _ => None,
    })
}

fn undone(events: &[Event]) -> Option<String> {
    events.iter().find_map(|event| match event {
        Event::UndoPerformed { description } => Some(description.clone()),
        _ => None,
    })
}

/// ADR 0005 Q4 (#182): each message of a unified selection must land in its own account's
/// Archive, or the queued `Move` hits the wrong server.
#[tokio::test]
async fn archiving_across_accounts_files_each_message_in_its_own_archive() {
    let world = world().await;

    let (other_account, other_inbox, other_archive) = {
        let connection = world.database.connect().await.expect("a connection");
        let mut account = postio_model::Account::new(
            "Other",
            postio_model::EmailAddress::new(Some("Other"), "other@example.net"),
        );
        AccountRepository::new(&connection)
            .create(&mut account)
            .await
            .expect("the second account");
        let inbox = test_support::mailbox(&connection, &account, "INBOX").await;
        let archive = test_support::mailbox(&connection, &account, "Archive").await;
        (account, inbox.id, archive.id)
    };

    let mine = world.message(world.inbox, &[]).await;
    let theirs = {
        let connection = world.database.connect().await.expect("a connection");
        let mut message = Message::new(other_account.id, other_inbox, Timestamp::now());
        MessageRepository::new(&connection)
            .create(&mut message)
            .await
            .expect("a message in the other account")
    };

    world
        .looking_at(world.inbox, &[mine, theirs], Some(mine))
        .await;

    world
        .run(Command::Archive {
            target: MessageTarget::Selection,
        })
        .await
        .expect("archive");

    assert_eq!(
        world.mailbox_of(mine).await,
        world.archive,
        "the first account's message goes to its own Archive"
    );
    assert_eq!(
        world.mailbox_of(theirs).await,
        other_archive,
        "and the second account's message goes to *its* Archive — not to \
         whichever account happened to be first in the selection"
    );

    // Read against the other account's queue; `world.queued()` sees only the first's.
    let theirs_queued: Vec<(OperationTarget, Operation)> = {
        let connection = world.database.connect().await.expect("a connection");
        OperationQueueRepository::new(&connection)
            .pending(other_account.id, Timestamp::now())
            .await
            .expect("a read")
            .into_iter()
            .map(|row| (row.target, row.operation))
            .collect()
    };
    assert!(
        theirs_queued.contains(&(
            OperationTarget::Message(theirs),
            Operation::Move {
                from: other_inbox,
                to: other_archive
            }
        )),
        "the queued move must name the other account's own folders, and be \
         filed under that account: {theirs_queued:?}"
    );
}

#[tokio::test]
async fn archiving_the_cursor_row_files_it_and_queues_the_move() {
    let world = world().await;
    let message = world.message(world.inbox, &[]).await;
    world.looking_at(world.inbox, &[], Some(message)).await;

    world
        .run(Command::Archive {
            target: MessageTarget::Selection,
        })
        .await
        .expect("archive");

    assert_eq!(world.mailbox_of(message).await, world.archive);
    assert_eq!(
        world.queued().await,
        vec![(
            OperationTarget::Message(message),
            Operation::Move {
                from: world.inbox,
                to: world.archive
            }
        )]
    );

    let events = world.drained().await;
    assert!(events.contains(&Event::MessagesRemoved {
        account: world.account.id,
        mailbox: world.inbox,
        messages: vec![message],
    }));
    assert!(
        events.contains(&Event::MessageListChanged {
            account: world.account.id,
            mailbox: world.archive
        }),
        "the folder they landed in is longer than it was"
    );
    assert_eq!(
        completion(&events).await,
        Some(("Archived 1 message", true))
    );
}

#[tokio::test]
async fn a_move_says_which_folder_the_mail_went_to() {
    let world = world().await;
    let receipts = {
        let connection = world.database.connect().await.expect("a connection");
        test_support::mailbox(&connection, &world.account, "Receipts")
            .await
            .id
    };
    let message = world.message(world.inbox, &[]).await;
    world.looking_at(world.inbox, &[], Some(message)).await;

    world
        .run(Command::Move {
            target: MessageTarget::Selection,
            to: Some(receipts),
        })
        .await
        .expect("move");

    let events = world.drained().await;
    assert_eq!(
        completion(&events).await,
        Some(("Moved 1 message to Receipts", true))
    );
}

#[tokio::test]
async fn archiving_a_selection_counts_what_was_chosen() {
    let world = world().await;
    let mut messages: Vec<MessageId> = Vec::new();
    for _ in 0..2 {
        messages.push(world.message(world.inbox, &[]).await);
    }
    messages.push(world.message(world.archive, &[]).await);
    world
        .looking_at(world.inbox, &messages, Some(messages[0]))
        .await;
    world
        .run(Command::Archive {
            target: MessageTarget::Selection,
        })
        .await
        .expect("archive");
    assert_eq!(
        completion(&world.drained().await).await,
        Some(("Archived 3 messages", true)),
    );
}

#[tokio::test]
async fn deleting_a_thread_counts_the_thread_and_its_messages() {
    let world = world().await;
    let (_, thread) = threaded(&world, "d1", &[], 1).await;
    let _ = threaded(&world, "d2", &["d1"], 2).await;
    let _ = threaded(&world, "d3", &["d1", "d2"], 3).await;
    world
        .run(Command::Delete {
            target: MessageTarget::Threads(vec![thread]),
        })
        .await
        .expect("delete");
    assert_eq!(
        completion(&world.drained().await).await,
        Some(("Deleted 1 thread (3 messages)", true)),
    );
}

#[tokio::test]
async fn a_multi_select_archive_is_one_coalesced_undo_entry() {
    let world = world().await;
    let mut messages: Vec<MessageId> = Vec::new();
    for _ in 0..3 {
        messages.push(world.message(world.inbox, &[]).await);
    }
    world
        .looking_at(world.inbox, &messages, Some(messages[0]))
        .await;

    world
        .run(Command::Archive {
            target: MessageTarget::Selection,
        })
        .await
        .expect("archive");
    assert_eq!(
        completion(&world.drained().await).await,
        Some(("Archived 3 messages", true)),
        "one gesture, one entry, one sentence"
    );

    world.run(Command::Undo).await.expect("undo");

    for message in &messages {
        assert_eq!(
            world.mailbox_of(*message).await,
            world.inbox,
            "one `u` takes all three back"
        );
    }
}

#[tokio::test]
async fn the_undo_top_is_named_without_taking_it_back() {
    let world = world().await;
    assert_eq!(world.actions.peek_description(), None, "nothing yet");
    let mut messages: Vec<MessageId> = Vec::new();
    for _ in 0..3 {
        messages.push(world.message(world.inbox, &[]).await);
    }
    world
        .looking_at(world.inbox, &messages, Some(messages[0]))
        .await;
    world
        .run(Command::Archive {
            target: MessageTarget::Selection,
        })
        .await
        .expect("archive");
    assert_eq!(
        world.actions.peek_description().as_deref(),
        Some("Archived 3 messages")
    );
    assert_eq!(
        world.actions.peek_description().as_deref(),
        Some("Archived 3 messages"),
        "reading it twice takes nothing back"
    );
    world.run(Command::Undo).await.expect("undo");
    assert_eq!(
        world.actions.peek_description(),
        None,
        "once undone there is nothing left to name"
    );
}

#[tokio::test]
async fn undo_puts_a_message_back_and_queues_the_way_back() {
    let world = world().await;
    let message = world.message(world.inbox, &[]).await;
    world.looking_at(world.inbox, &[], Some(message)).await;
    world
        .run(Command::Archive {
            target: MessageTarget::Selection,
        })
        .await
        .expect("archive");
    let _ = world.drained().await;

    world.run(Command::Undo).await.expect("undo");

    assert_eq!(world.mailbox_of(message).await, world.inbox);
    assert_eq!(
        world.queued().await.last(),
        Some(&(
            OperationTarget::Message(message),
            Operation::Move {
                from: world.archive,
                to: world.inbox
            }
        )),
        "the server has to be told the way back too"
    );
    assert!(world.drained().await.contains(&Event::UndoPerformed {
        description: "Archived 1 message, undone".into(),
    }));
}

#[tokio::test]
async fn archiving_a_thread_takes_every_message_in_it() {
    let world = world().await;
    let first = world.message(world.inbox, &[]).await;
    let second = world.message(world.inbox, &[]).await;
    let thread = {
        let connection = world.database.connect().await.expect("a connection");
        let threads = ThreadRepository::new(&connection);
        let mut thread = postio_model::Thread::new(world.account.id);
        threads.create(&mut thread).await.expect("a thread");
        for message in [first, second] {
            threads
                .add_message(thread.id, message)
                .await
                .expect("membership");
        }
        thread.id
    };
    world.looking_at(world.inbox, &[], Some(first)).await;

    world
        .run(Command::Archive {
            target: MessageTarget::Thread(thread),
        })
        .await
        .expect("archive the thread");

    assert_eq!(world.mailbox_of(first).await, world.archive);
    assert_eq!(
        world.mailbox_of(second).await,
        world.archive,
        "the message the cursor was not on has to move too"
    );
    assert_eq!(world.queued().await.len(), 2);
    assert_eq!(
        completion(&world.drained().await).await,
        Some(("Archived 1 thread (2 messages)", true)),
        "one conversation was chosen, and both its messages went"
    );

    world.run(Command::Undo).await.expect("undo");
    for message in [first, second] {
        assert_eq!(
            world.mailbox_of(message).await,
            world.inbox,
            "the one `u` brings the whole conversation back"
        );
    }
    assert_eq!(
        undone(&world.drained().await),
        Some("Archived 1 thread (2 messages), undone".to_owned()),
        "and says it was undone, not that it was archived"
    );
}

#[tokio::test]
async fn deleting_files_to_trash_as_a_delete_rather_than_a_move() {
    let world = world().await;
    let message = world.message(world.inbox, &[]).await;
    world.looking_at(world.inbox, &[], Some(message)).await;

    world
        .run(Command::Delete {
            target: MessageTarget::Selection,
        })
        .await
        .expect("delete");

    assert_eq!(world.mailbox_of(message).await, world.trash);
    assert_eq!(
        world.queued().await,
        vec![(
            OperationTarget::Message(message),
            Operation::Delete {
                from: world.inbox,
                trash: world.trash
            }
        )]
    );
    assert_eq!(
        completion(&world.drained().await).await,
        Some(("Deleted 1 message", true))
    );
}

#[tokio::test]
async fn flagging_a_mixed_selection_makes_it_agree() {
    let world = world().await;
    let flagged = world.message(world.inbox, &[Flag::Flagged]).await;
    let plain = world.message(world.inbox, &[]).await;
    world
        .looking_at(world.inbox, &[flagged, plain], Some(flagged))
        .await;

    world
        .run(Command::Flag {
            target: MessageTarget::Selection,
            flagged: None,
        })
        .await
        .expect("flag");

    assert!(world.flags_of(flagged).await.is_flagged());
    assert!(world.flags_of(plain).await.is_flagged());
    assert_eq!(
        world.queued().await.len(),
        1,
        "only the row that actually changed is worth telling the server about"
    );
    assert_eq!(
        completion(&world.drained().await).await,
        Some(("Flagged 1 message", true))
    );
}

#[tokio::test]
async fn undoing_a_flag_unflags_exactly_what_it_flagged() {
    let world = world().await;
    let message = world.message(world.inbox, &[]).await;
    world.looking_at(world.inbox, &[], Some(message)).await;
    world
        .run(Command::Flag {
            target: MessageTarget::Selection,
            flagged: None,
        })
        .await
        .expect("flag");
    let _ = world.drained().await;

    let before = postio_storage::test_support::gate_log::interactive_requested_here();
    world.run(Command::Undo).await.expect("undo");
    // #1607: the saga probe took a second permit, so a flag undo waited for the writer twice.
    assert_eq!(
        postio_storage::test_support::gate_log::interactive_requested_here() - before,
        1,
        "a flag undo asked for the writer more than once"
    );

    assert!(!world.flags_of(message).await.is_flagged());
    assert!(matches!(
        world.queued().await.last(),
        Some((_, Operation::ClearFlags { .. }))
    ));
}

#[tokio::test]
async fn marking_unread_clears_seen() {
    let world = world().await;
    let message = world.message(world.inbox, &[Flag::Seen]).await;
    world.looking_at(world.inbox, &[], Some(message)).await;

    world
        .run(Command::ToggleRead {
            target: MessageTarget::Selection,
            unread: None,
        })
        .await
        .expect("mark unread");

    assert!(world.flags_of(message).await.is_unread());
    assert!(matches!(
        world.queued().await.first(),
        Some((_, Operation::ClearFlags { .. }))
    ));
    assert_eq!(
        completion(&world.drained().await).await,
        Some(("Marked 1 message as unread", true))
    );
}

#[tokio::test]
async fn snoozing_the_selection_hides_it_and_tells_the_list_it_left() {
    let world = world().await;
    let message = world.message(world.inbox, &[]).await;
    world.looking_at(world.inbox, &[], Some(message)).await;

    world
        .run(Command::Snooze {
            target: MessageTarget::Selection,
            until: None,
        })
        .await
        .expect("snooze");

    assert!(
        world
            .snoozed_until_of(message)
            .await
            .is_some_and(|at| at > Timestamp::now()),
        "the row must carry a snooze somewhere in the future"
    );
    let events = world.drained().await;
    assert!(events.contains(&Event::MessagesRemoved {
        account: world.account.id,
        mailbox: world.inbox,
        messages: vec![message],
    }));
    assert_eq!(
        completion(&events).await,
        Some(("Snoozed 1 message", true)),
        "an undoable action, the same as every other verb here"
    );
}

#[tokio::test]
async fn undoing_a_snooze_unsnoozes_exactly_what_it_snoozed() {
    let world = world().await;
    let message = world.message(world.inbox, &[]).await;
    world.looking_at(world.inbox, &[], Some(message)).await;
    world
        .run(Command::Snooze {
            target: MessageTarget::Selection,
            until: None,
        })
        .await
        .expect("snooze");
    let _ = world.drained().await;

    world.run(Command::Undo).await.expect("undo");

    assert_eq!(
        world.snoozed_until_of(message).await,
        None,
        "undo is `Unsnooze`, not a second snooze"
    );
}

#[tokio::test]
async fn unsnoozing_clears_it_and_reloads_its_mailbox_rather_than_naming_the_row() {
    let world = world().await;
    let message = world.message(world.inbox, &[]).await;
    world.looking_at(world.inbox, &[], Some(message)).await;
    world
        .run(Command::Snooze {
            target: MessageTarget::Selection,
            until: None,
        })
        .await
        .expect("snooze");
    let _ = world.drained().await;

    world
        .run(Command::Unsnooze {
            target: MessageTarget::Selection,
        })
        .await
        .expect("unsnooze");

    assert_eq!(world.snoozed_until_of(message).await, None);
    let events = world.drained().await;
    assert!(events.contains(&Event::MessageListChanged {
        account: world.account.id,
        mailbox: world.inbox,
    }));
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::MessagesRemoved { .. })),
        "nothing left a mailbox; it came back"
    );
}

#[tokio::test]
async fn snoozing_a_whole_mailbox_is_refused() {
    let world = world().await;
    world.message(world.inbox, &[]).await;
    world.everything_in(world.inbox).await;

    let error = world
        .run(Command::Snooze {
            target: MessageTarget::Selection,
            until: None,
        })
        .await
        .expect_err("a whole-mailbox snooze is not offered");

    assert!(matches!(error, CommandError::Rejected(_)));
}

#[tokio::test]
async fn marking_an_unconfirmed_send_as_sent_settles_the_draft() {
    let world = world().await;
    let id = {
        let connection = world.database.connect().await.expect("a connection");
        let drafts = postio_storage::repository::DraftRepository::new(&connection);
        let mut draft = postio_model::Draft::new(world.account.id);
        draft.to = vec![postio_model::EmailAddress::new(
            None::<String>,
            "grace@example.net",
        )];
        let id = drafts.save(&mut draft).await.expect("save");
        drafts
            .set_state(id, DraftState::Unconfirmed)
            .await
            .expect("the state an interrupted submission leaves");
        id
    };

    world
        .run(Command::MarkSent { draft: Some(id) })
        .await
        .expect("marking it sent applies");

    let connection = world.database.connect().await.expect("a connection");
    assert_eq!(
        postio_storage::repository::DraftRepository::new(&connection)
            .get(id)
            .await
            .expect("read")
            .expect("still there")
            .state,
        DraftState::Sent,
        "the question is settled, so it stops being offered as unsent"
    );
}

#[tokio::test]
async fn send_again_works_on_the_row_in_view_without_naming_a_draft() {
    let world = world().await;
    let (id, ()) = {
        let connection = world.database.connect().await.expect("a connection");
        let drafts = postio_storage::repository::DraftRepository::new(&connection);
        let mut draft = postio_model::Draft::new(world.account.id);
        draft.to = vec![postio_model::EmailAddress::new(
            None::<String>,
            "quinn@example.net",
        )];
        let id = drafts.save(&mut draft).await.expect("save");
        drafts
            .set_state(id, DraftState::Failed)
            .await
            .expect("a send that stopped");
        (id, ())
    };

    let message = world.message(world.inbox, &[]).await;
    {
        let connection = world.database.connect().await.expect("a connection");
        postio_storage::repository::DraftRepository::new(&connection)
            .set_synced_message(id, message)
            .await
            .expect("link the draft to the row that lists it");
    }

    world
        .looking_at(world.inbox, &[message], Some(message))
        .await;

    world
        .run(Command::RetrySend { draft: None })
        .await
        .expect("the button names no draft and must still retry the send");

    let connection = world.database.connect().await.expect("a connection");
    let drafts = postio_storage::repository::DraftRepository::new(&connection);
    assert_eq!(
        drafts.get(id).await.expect("read").expect("there").state,
        DraftState::Queued,
        "the send is back on the queue"
    );
}

#[tokio::test]
async fn a_failed_send_can_be_put_back_on_the_queue() {
    let world = world().await;
    let id = {
        let connection = world.database.connect().await.expect("a connection");
        let drafts = postio_storage::repository::DraftRepository::new(&connection);
        let mut draft = postio_model::Draft::new(world.account.id);
        draft.to = vec![postio_model::EmailAddress::new(
            None::<String>,
            "quinn@example.net",
        )];
        let id = drafts.save(&mut draft).await.expect("save");
        drafts
            .set_state(id, DraftState::Failed)
            .await
            .expect("a send that stopped");
        id
    };

    world
        .run(Command::RetrySend { draft: Some(id) })
        .await
        .expect("retrying applies");

    let connection = world.database.connect().await.expect("a connection");
    let drafts = postio_storage::repository::DraftRepository::new(&connection);
    assert_eq!(
        drafts
            .get(id)
            .await
            .expect("read")
            .expect("still there")
            .state,
        DraftState::Queued,
        "a retried send is on its way again, which is what the Outbox lists"
    );
    let sends = world
        .queued()
        .await
        .into_iter()
        .filter(|(_, operation)| matches!(operation, Operation::Send { draft } if *draft == id))
        .count();
    assert_eq!(sends, 1, "retrying enqueued nothing, so nothing will send");
}

#[tokio::test]
async fn a_draft_being_written_is_not_something_to_retry() {
    let world = world().await;
    let id = {
        let connection = world.database.connect().await.expect("a connection");
        let drafts = postio_storage::repository::DraftRepository::new(&connection);
        let mut draft = postio_model::Draft::new(world.account.id);
        drafts.save(&mut draft).await.expect("save")
    };

    let error = world
        .run(Command::RetrySend { draft: Some(id) })
        .await
        .expect_err("an editable draft is not a stopped send");
    assert!(matches!(error, CommandError::Rejected(_)), "{error:?}");
}

#[tokio::test]
async fn a_queued_send_can_be_taken_back_off_the_queue() {
    let world = world().await;
    let id = {
        let connection = world.database.connect().await.expect("a connection");
        let drafts = postio_storage::repository::DraftRepository::new(&connection);
        let mut draft = postio_model::Draft::new(world.account.id);
        draft.to = vec![postio_model::EmailAddress::new(
            None::<String>,
            "quinn@example.net",
        )];
        drafts.save(&mut draft).await.expect("save");
        drafts
            .queue_send(&mut draft, Timestamp::now())
            .await
            .expect("queue it");
        draft.id
    };

    world
        .run(Command::CancelSend { draft: Some(id) })
        .await
        .expect("cancelling applies");

    let connection = world.database.connect().await.expect("a connection");
    let drafts = postio_storage::repository::DraftRepository::new(&connection);
    assert_eq!(
        drafts
            .get(id)
            .await
            .expect("read")
            .expect("still there")
            .state,
        DraftState::Editing,
        "a cancelled send is editable again, not lost"
    );
    let sends = world
        .queued()
        .await
        .into_iter()
        .filter(|(_, operation)| matches!(operation, Operation::Send { draft } if *draft == id))
        .count();
    assert_eq!(
        sends, 0,
        "the operation is still queued, so it will still send"
    );
}

#[tokio::test]
async fn only_an_unconfirmed_send_can_be_marked_as_sent() {
    let world = world().await;
    let id = {
        let connection = world.database.connect().await.expect("a connection");
        let drafts = postio_storage::repository::DraftRepository::new(&connection);
        let mut draft = postio_model::Draft::new(world.account.id);
        drafts.save(&mut draft).await.expect("save")
    };

    let error = world
        .run(Command::MarkSent { draft: Some(id) })
        .await
        .expect_err("an editable draft is not something to mark sent");

    assert!(matches!(error, CommandError::Rejected(_)), "{error:?}");
    assert_eq!(
        postio_storage::repository::DraftRepository::new(
            &world.database.connect().await.expect("a connection")
        )
        .get(id)
        .await
        .expect("read")
        .expect("still there")
        .state,
        DraftState::Editing,
        "and it is left exactly as it was"
    );
}

#[tokio::test]
async fn settling_a_send_says_the_drafts_list_changed() {
    // A list hears that its rows moved only from a list event; without one it kept drawing the
    // moved row.
    let world = world().await;
    let drafts_folder = {
        let connection = world.database.connect().await.expect("a connection");
        test_support::mailbox(&connection, &world.account, "Drafts")
            .await
            .id
    };
    let draft = |state: DraftState| {
        let world = &world;
        async move {
            let connection = world.database.connect().await.expect("a connection");
            let drafts = postio_storage::repository::DraftRepository::new(&connection);
            let mut draft = postio_model::Draft::new(world.account.id);
            draft.to = vec![postio_model::EmailAddress::new(
                None::<String>,
                "quinn@example.net",
            )];
            let id = drafts.save(&mut draft).await.expect("save");
            if state == DraftState::Queued {
                drafts
                    .queue_send(&mut draft, Timestamp::now())
                    .await
                    .expect("queue it");
            } else {
                drafts.set_state(id, state).await.expect("the state");
            }
            id
        }
    };
    let listed = Event::MessageListChanged {
        account: world.account.id,
        mailbox: drafts_folder,
    };
    for (state, command) in [
        (DraftState::Failed, CommandId::RetrySend),
        (DraftState::Queued, CommandId::CancelSend),
        (DraftState::Unconfirmed, CommandId::MarkSent),
    ] {
        let id = draft(state).await;
        world.drained().await;
        let command = match command {
            CommandId::RetrySend => Command::RetrySend { draft: Some(id) },
            CommandId::CancelSend => Command::CancelSend { draft: Some(id) },
            _ => Command::MarkSent { draft: Some(id) },
        };
        world.run(command.clone()).await.expect("it applies");
        assert!(
            world.drained().await.contains(&listed),
            "{command:?} moved a draft and said nothing to the lists over Drafts"
        );
    }
}

#[tokio::test]
async fn a_dwell_mark_reads_the_message_and_tells_the_server() {
    let world = world().await;
    let message = world.message(world.inbox, &[]).await;

    world
        .run(Command::MarkReadOnDwell { message })
        .await
        .expect("the dwell mark applies");

    assert!(world.flags_of(message).await.is_seen());
    assert!(
        matches!(
            world.queued().await.first(),
            Some((_, Operation::SetFlags { .. }))
        ),
        "the server has to hear about it, or the message is unread again \
         on the next device"
    );
}

#[tokio::test]
async fn a_dwell_mark_changes_the_row_and_leaves_the_authenticity_alone() {
    let world = world().await;
    let message = world.message(world.inbox, &[]).await;
    world.drained().await;

    world
        .run(Command::MarkReadOnDwell { message })
        .await
        .expect("the dwell mark applies");

    let heard = world.drained().await;
    assert!(
        heard.iter().any(|event| matches!(
            event,
            Event::MessagesChanged { messages, .. } if messages == &vec![message]
        )),
        "the row is told: {heard:?}"
    );
    assert!(
        !heard
            .iter()
            .any(|event| matches!(event, Event::AuthenticityChanged { .. })),
        "a flag is not an authenticity change: {heard:?}"
    );
}

#[tokio::test]
async fn a_dwell_mark_on_a_thread_member_recomputes_the_threads_unread_count() {
    // `threads.unread_count` is denormalised and unified pages read it, so a `\Seen` write must
    // recompute it (#754).
    let world = world().await;
    let first = world.message(world.inbox, &[]).await;
    let second = world.message(world.inbox, &[]).await;
    let third = world.message(world.inbox, &[]).await;
    let thread = {
        let connection = world.database.connect().await.expect("a connection");
        let threads = ThreadRepository::new(&connection);
        let mut thread = postio_model::Thread::new(world.account.id);
        threads.create(&mut thread).await.expect("a thread");
        for message in [first, second, third] {
            threads
                .add_message(thread.id, message)
                .await
                .expect("membership");
        }
        thread.id
    };

    world
        .run(Command::MarkReadOnDwell { message: first })
        .await
        .expect("the dwell mark applies");

    let connection = world.database.connect().await.expect("a connection");
    let record = ThreadRepository::new(&connection)
        .get(thread)
        .await
        .expect("a read")
        .expect("the thread is still there");
    assert_eq!(
        record.unread_count, 2,
        "the thread's own aggregate has to follow a local read, or the \
         account-scoped page shows the conversation unread for ever"
    );
}

#[tokio::test]
async fn a_dwell_mark_announces_the_conversations_other_members_for_repaint() {
    // The event must carry siblings: `pages_holding` matches row ids, and the row is the
    // representative (#754).
    let world = world().await;
    let first = world.message(world.inbox, &[]).await;
    let second = world.message(world.inbox, &[]).await;
    let third = world.message(world.inbox, &[]).await;
    {
        let connection = world.database.connect().await.expect("a connection");
        let threads = ThreadRepository::new(&connection);
        let mut thread = postio_model::Thread::new(world.account.id);
        threads.create(&mut thread).await.expect("a thread");
        for message in [first, second, third] {
            threads
                .add_message(thread.id, message)
                .await
                .expect("membership");
        }
    }

    world
        .run(Command::MarkReadOnDwell { message: first })
        .await
        .expect("the dwell mark applies");

    let changed: Vec<MessageId> = world
        .drained()
        .await
        .into_iter()
        .filter_map(|event| match event {
            Event::MessagesChanged { messages, .. } => Some(messages),
            _ => None,
        })
        .flatten()
        .collect();
    for member in [second, third] {
        assert!(
            changed.contains(&member),
            "the repaint announcement has to name the whole conversation, \
             or the row standing for it cannot be found: {changed:?}"
        );
    }
    assert_eq!(
        world.queued().await.len(),
        1,
        "only the marked message goes to the server"
    );
}

#[tokio::test]
async fn a_dwell_mark_leaves_the_undo_stack_alone() {
    let world = world().await;
    let archived = world.message(world.inbox, &[]).await;
    let read = world.message(world.inbox, &[]).await;
    world.looking_at(world.inbox, &[], Some(archived)).await;

    world
        .run(Command::Archive {
            target: MessageTarget::Selection,
        })
        .await
        .expect("archive");
    assert_ne!(world.mailbox_of(archived).await, world.inbox);

    world
        .run(Command::MarkReadOnDwell { message: read })
        .await
        .expect("the dwell mark applies");

    world.run(Command::Undo).await.expect("undo");
    assert_eq!(
        world.mailbox_of(archived).await,
        world.inbox,
        "`u` reached the dwell mark instead of the archive, so reading a \
         mailbox now costs the user their undo"
    );
    assert!(
        world.flags_of(read).await.is_seen(),
        "and the dwell mark itself is not something `u` takes back"
    );
}

#[tokio::test]
async fn a_dwell_mark_raises_no_toast() {
    let world = world().await;
    let message = world.message(world.inbox, &[]).await;

    world
        .run(Command::MarkReadOnDwell { message })
        .await
        .expect("the dwell mark applies");

    let events = world.drained().await;
    assert_eq!(completion(&events).await, None, "{events:?}");
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::MessagesChanged { .. })),
        "the row still has to repaint, or the list goes on showing it unread"
    );
}

#[tokio::test]
async fn a_dwell_mark_on_a_message_already_read_queues_nothing() {
    let world = world().await;
    let message = world.message(world.inbox, &[Flag::Seen]).await;

    world
        .run(Command::MarkReadOnDwell { message })
        .await
        .expect("a no-op is not an error");

    assert!(world.flags_of(message).await.is_seen());
    assert!(
        world.queued().await.is_empty(),
        "an already-read message must not put a redundant \\Seen on the queue"
    );
}

#[tokio::test]
async fn a_move_with_no_destination_asks_rather_than_guessing() {
    let world = world().await;
    let message = world.message(world.inbox, &[]).await;
    world.looking_at(world.inbox, &[], Some(message)).await;

    let outcome = world
        .run(Command::Move {
            target: MessageTarget::Selection,
            to: None,
        })
        .await;

    assert!(matches!(outcome, Err(CommandError::Rejected(_))));
    assert_eq!(world.mailbox_of(message).await, world.inbox);
}

#[tokio::test]
async fn ctrl_a_then_archive_files_the_whole_mailbox() {
    let world = world().await;
    let mut messages: Vec<MessageId> = Vec::new();
    for _ in 0..30 {
        messages.push(world.message(world.inbox, &[]).await);
    }
    world.everything_in(world.inbox).await;

    world
        .run(Command::Archive {
            target: MessageTarget::Selection,
        })
        .await
        .expect("archive the mailbox");

    for message in &messages {
        assert_eq!(world.mailbox_of(*message).await, world.archive);
    }
    assert_eq!(
        world.queued().await.len(),
        30,
        "the server has to be told too"
    );
    assert_eq!(
        completion(&world.drained().await).await,
        Some(("Archived 30 messages", true)),
        "one gesture, one sentence, and an undo behind it"
    );
}

#[tokio::test]
async fn ctrl_a_then_unflag_clears_the_whole_flagged_view() {
    let world = world().await;
    let mut flagged: Vec<MessageId> = Vec::new();
    for index in 0..6 {
        let mailbox = if index % 2 == 0 {
            world.inbox
        } else {
            world.archive
        };
        let message = world.message(mailbox, &[]).await;
        world.flag(message, Flag::Flagged).await;
        flagged.push(message);
    }
    let untouched = world.message(world.inbox, &[]).await;
    world.everything_flagged().await;

    world
        .run(Command::Flag {
            target: MessageTarget::Selection,
            flagged: Some(false),
        })
        .await
        .expect("Ctrl+A in Flagged then unflag must not reject");

    for message in &flagged {
        assert!(
            !world.flags_of(*message).await.contains(&Flag::Flagged),
            "every flagged message in the account should have been cleared, \
             across folders"
        );
    }
    assert!(!world.flags_of(untouched).await.contains(&Flag::Flagged));
    assert_eq!(
        world.queued().await.len(),
        6,
        "one queue row per message, written before the write emptied the \
         predicate they were selected by"
    );
}

#[tokio::test]
async fn a_unified_archive_leaves_out_an_account_the_selection_was_not_scoped_to() {
    // The account is not re-consulted at verb time: one that reconnected since would join a
    // selection the user never saw (ADR 0005 Q10, #811).
    let world = world().await;
    let away = world.second_account().await;
    let mine = world.message(world.inbox, &[]).await;
    let theirs = world.message_for(&away.account, away.inbox, &[]).await;
    world.everything_unified(&[world.account.id]).await;

    world
        .run(Command::Archive {
            target: MessageTarget::Selection,
        })
        .await
        .expect("Ctrl+A in the unified view then archive must not reject");

    assert_eq!(world.mailbox_of(mine).await, world.archive);
    assert_eq!(
        world.mailbox_of(theirs).await,
        away.inbox,
        "an account the selection was never scoped to must not be archived"
    );
}

#[tokio::test]
async fn a_unified_archive_files_each_account_in_its_own_archive() {
    let world = world().await;
    let away = world.second_account().await;
    let mine = world.message(world.inbox, &[]).await;
    let theirs = world.message_for(&away.account, away.inbox, &[]).await;
    world
        .everything_unified(&[world.account.id, away.account.id])
        .await;

    world
        .run(Command::Archive {
            target: MessageTarget::Selection,
        })
        .await
        .expect("an archive across both accounts");

    assert_eq!(world.mailbox_of(mine).await, world.archive);
    assert_eq!(
        world.mailbox_of(theirs).await,
        away.archive,
        "each account's mail goes to that account's own Archive"
    );
}

#[tokio::test]
async fn a_unified_flag_write_only_touches_the_accounts_the_scope_names() {
    let world = world().await;
    let away = world.second_account().await;
    let mine = world.message(world.inbox, &[]).await;
    let theirs = world.message_for(&away.account, away.inbox, &[]).await;
    world.everything_unified(&[world.account.id]).await;

    world
        .run(Command::Flag {
            target: MessageTarget::Selection,
            flagged: Some(true),
        })
        .await
        .expect("a bulk flag over the reachable accounts");

    assert!(world.flags_of(mine).await.contains(&Flag::Flagged));
    assert!(
        !world.flags_of(theirs).await.contains(&Flag::Flagged),
        "an account the selection was never scoped to must not be flagged"
    );
}

#[tokio::test]
async fn a_unified_select_all_is_the_inboxes_and_nothing_filed_away() {
    // #1692: Unified is the inboxes, so `Ctrl+A` there must not reach the Archive.
    let world = world().await;
    let away = world.second_account().await;
    let mine = world.message(world.inbox, &[]).await;
    let theirs = world.message_for(&away.account, away.inbox, &[]).await;
    let filed = world.message(world.archive, &[]).await;
    let filed_away = world.message_for(&away.account, away.archive, &[]).await;
    world
        .everything_unified(&[world.account.id, away.account.id])
        .await;

    world
        .run(Command::Flag {
            target: MessageTarget::Selection,
            flagged: Some(true),
        })
        .await
        .expect("a bulk flag over both inboxes");

    assert!(world.flags_of(mine).await.contains(&Flag::Flagged));
    assert!(world.flags_of(theirs).await.contains(&Flag::Flagged));
    for message in [filed, filed_away] {
        assert!(
            !world.flags_of(message).await.contains(&Flag::Flagged),
            "a message filed away is not in Unified, so not in its select-all"
        );
    }
}

#[tokio::test]
async fn a_unified_bulk_action_announces_itself_once_per_account() {
    let world = world().await;
    let away = world.second_account().await;
    world.message(world.inbox, &[]).await;
    world.message_for(&away.account, away.inbox, &[]).await;
    world
        .everything_unified(&[world.account.id, away.account.id])
        .await;

    world
        .run(Command::Archive {
            target: MessageTarget::Selection,
        })
        .await
        .expect("an archive across both accounts");

    let accounts: Vec<AccountId> = world
        .drained()
        .await
        .into_iter()
        .filter_map(|event| match event {
            Event::MessageListChanged { account, .. } => Some(account),
            _ => None,
        })
        .collect();
    assert!(
        accounts.contains(&world.account.id) && accounts.contains(&away.account.id),
        "both accounts' lists have to hear about it: {accounts:?}"
    );
}

#[tokio::test]
async fn one_undo_puts_a_whole_flagged_view_back() {
    // Ordering trap: queue rows written after the flag came off would leave `u` nothing to take
    // back.
    let world = world().await;
    let mut flagged: Vec<MessageId> = Vec::new();
    for index in 0..4 {
        let mailbox = if index % 2 == 0 {
            world.inbox
        } else {
            world.archive
        };
        let message = world.message(mailbox, &[]).await;
        world.flag(message, Flag::Flagged).await;
        flagged.push(message);
    }
    world.everything_flagged().await;
    world
        .run(Command::Flag {
            target: MessageTarget::Selection,
            flagged: Some(false),
        })
        .await
        .expect("unflag everything");
    let _ = world.drained().await;

    world.run(Command::Undo).await.expect("undo");

    for message in &flagged {
        assert!(
            world.flags_of(*message).await.contains(&Flag::Flagged),
            "undo has to reach the rows the action touched, wherever they \
             are filed"
        );
    }
}

#[tokio::test]
async fn ctrl_a_then_archive_in_flagged_files_from_every_folder_it_spans() {
    let world = world().await;
    let from_inbox = world.message(world.inbox, &[]).await;
    let from_trash = world.message(world.trash, &[]).await;
    world.flag(from_inbox, Flag::Flagged).await;
    world.flag(from_trash, Flag::Flagged).await;
    let already_there = world.message(world.archive, &[]).await;
    world.flag(already_there, Flag::Flagged).await;
    world.everything_flagged().await;

    world
        .run(Command::Archive {
            target: MessageTarget::Selection,
        })
        .await
        .expect("archive everything flagged");

    assert_eq!(world.mailbox_of(from_inbox).await, world.archive);
    assert_eq!(world.mailbox_of(from_trash).await, world.archive);
    assert_eq!(
        world.mailbox_of(already_there).await,
        world.archive,
        "it was already there and stayed"
    );

    let queued = world.queued().await;
    assert_eq!(
        queued.len(),
        2,
        "the message already in the destination is not moving, so it gets \
         no queue row telling the server to move it onto itself: {queued:#?}"
    );
    let sources: std::collections::BTreeSet<MailboxId> = queued
        .iter()
        .filter_map(|(_, operation)| match operation {
            Operation::Move { from, .. } => Some(*from),
            _ => None,
        })
        .collect();
    assert_eq!(
        sources,
        [world.inbox, world.trash].into_iter().collect(),
        "each queue row names the folder its own message actually came from"
    );
}

#[tokio::test]
async fn undoing_an_archive_out_of_flagged_returns_each_message_to_its_own_folder() {
    let world = world().await;
    let from_inbox = world.message(world.inbox, &[]).await;
    let from_trash = world.message(world.trash, &[]).await;
    world.flag(from_inbox, Flag::Flagged).await;
    world.flag(from_trash, Flag::Flagged).await;
    world.everything_flagged().await;
    world
        .run(Command::Archive {
            target: MessageTarget::Selection,
        })
        .await
        .expect("archive everything flagged");
    let _ = world.drained().await;

    world.run(Command::Undo).await.expect("undo");

    assert_eq!(
        world.mailbox_of(from_inbox).await,
        world.inbox,
        "back where it came from, not to one folder for all of them"
    );
    assert_eq!(world.mailbox_of(from_trash).await, world.trash);
}

#[tokio::test]
async fn one_undo_takes_a_whole_mailbox_back() {
    let world = world().await;
    let mut messages: Vec<MessageId> = Vec::new();
    for _ in 0..20 {
        messages.push(world.message(world.inbox, &[]).await);
    }
    let elsewhere = world.message(world.archive, &[]).await;
    world.everything_in(world.inbox).await;
    world
        .run(Command::Archive {
            target: MessageTarget::Selection,
        })
        .await
        .expect("archive the mailbox");
    let _ = world.drained().await;

    world.run(Command::Undo).await.expect("undo");

    for message in &messages {
        assert_eq!(
            world.mailbox_of(*message).await,
            world.inbox,
            "all the way back"
        );
    }
    assert_eq!(
        world.mailbox_of(elsewhere).await,
        world.archive,
        "undo puts back what the action moved, not everything that was in \
         the folder it moved things into"
    );
    assert_eq!(
        world.run(Command::Undo).await,
        Err(CommandError::rejected("Nothing to undo")),
        "one entry, not twenty"
    );
}

#[tokio::test]
async fn a_whole_mailbox_archive_is_one_undo_entry_even_beside_its_neighbours() {
    let world = world().await;
    for _ in 0..5 {
        world.message(world.inbox, &[]).await;
    }
    let other = world.message(world.trash, &[]).await;
    world.everything_in(world.inbox).await;
    world
        .run(Command::Archive {
            target: MessageTarget::Selection,
        })
        .await
        .expect("archive the mailbox");
    world.looking_at(world.trash, &[], Some(other)).await;
    world
        .run(Command::Archive {
            target: MessageTarget::Selection,
        })
        .await
        .expect("archive one more");
    let _ = world.drained().await;

    world.run(Command::Undo).await.expect("undo the single one");
    assert_eq!(world.mailbox_of(other).await, world.trash);

    world.run(Command::Undo).await.expect("undo the bulk one");
    assert_eq!(
        world.count_in(world.inbox).await,
        5,
        "the two gestures come back separately"
    );
}

#[tokio::test]
async fn the_rows_taken_back_out_of_a_select_all_stay_where_they_are() {
    let world = world().await;
    let mut messages: Vec<MessageId> = Vec::new();
    for _ in 0..6 {
        messages.push(world.message(world.inbox, &[]).await);
    }
    world.everything_in(world.inbox).await;
    world.state.update(&world.quiet, |app: &mut AppState| {
        app.toggle_selection(messages[2])
    });

    world
        .run(Command::Delete {
            target: MessageTarget::Selection,
        })
        .await
        .expect("delete the rest");

    assert_eq!(world.mailbox_of(messages[2]).await, world.inbox);
    assert_eq!(world.mailbox_of(messages[0]).await, world.trash);
    assert_eq!(
        completion(&world.drained().await).await,
        Some(("Deleted 5 messages", true))
    );
}

#[tokio::test]
async fn a_whole_mailbox_action_tells_both_lists_to_reload() {
    let world = world().await;
    world.message(world.inbox, &[]).await;
    world.everything_in(world.inbox).await;

    world
        .run(Command::Archive {
            target: MessageTarget::Selection,
        })
        .await
        .expect("archive the mailbox");

    let events = world.drained().await;
    assert!(events.contains(&Event::MessageListChanged {
        account: world.account.id,
        mailbox: world.inbox
    }));
    assert!(events.contains(&Event::MessageListChanged {
        account: world.account.id,
        mailbox: world.archive
    }));
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::MessagesRemoved { .. })),
        "naming the rows is exactly what this path must not do"
    );
}

#[tokio::test]
async fn archiving_a_whole_mailbox_that_is_already_the_archive_is_refused() {
    let world = world().await;
    world.message(world.archive, &[]).await;
    world.everything_in(world.archive).await;

    assert_eq!(
        world
            .run(Command::Archive {
                target: MessageTarget::Selection,
            })
            .await,
        Err(CommandError::rejected("Already there"))
    );
}

#[tokio::test]
async fn a_whole_mailbox_selection_over_an_empty_mailbox_says_so() {
    let world = world().await;
    world.everything_in(world.inbox).await;

    assert_eq!(
        world
            .run(Command::Archive {
                target: MessageTarget::Selection,
            })
            .await,
        Err(CommandError::rejected("There is nothing here to move"))
    );
}

#[tokio::test]
async fn ctrl_a_then_mark_read_marks_the_whole_mailbox() {
    let world = world().await;
    let mut messages: Vec<MessageId> = Vec::new();
    for _ in 0..25 {
        messages.push(world.message(world.inbox, &[]).await);
    }
    world.everything_in(world.inbox).await;

    world
        .run(Command::ToggleRead {
            target: MessageTarget::Selection,
            unread: Some(false),
        })
        .await
        .expect("mark the mailbox read");

    for message in &messages {
        assert!(world.flags_of(*message).await.is_seen());
    }
    assert_eq!(
        world.queued().await.len(),
        25,
        "the server has to be told, once per message"
    );
    assert_eq!(
        completion(&world.drained().await).await,
        Some(("Marked 25 messages as read", true))
    );
}

#[tokio::test]
async fn a_whole_mailbox_flag_toggle_makes_them_agree() {
    let world = world().await;
    let mut messages: Vec<MessageId> = Vec::new();
    for _ in 0..6 {
        messages.push(world.message(world.inbox, &[]).await);
    }
    world.flag(messages[0], Flag::Flagged).await;
    world.everything_in(world.inbox).await;

    world
        .run(Command::Flag {
            target: MessageTarget::Selection,
            flagged: None,
        })
        .await
        .expect("toggle the mailbox");
    for message in &messages {
        assert!(
            world.flags_of(*message).await.is_flagged(),
            "they now agree"
        );
    }

    world
        .run(Command::Flag {
            target: MessageTarget::Selection,
            flagged: None,
        })
        .await
        .expect("toggle it back");
    for message in &messages {
        assert!(
            !world.flags_of(*message).await.is_flagged(),
            "agreeing, the toggle takes it off them all"
        );
    }
}

#[tokio::test]
async fn a_whole_mailbox_flag_only_queues_the_rows_it_changed() {
    let world = world().await;
    let already = world.message(world.inbox, &[Flag::Flagged]).await;
    let mut rest: Vec<MessageId> = Vec::new();
    for _ in 0..4 {
        rest.push(world.message(world.inbox, &[]).await);
    }
    world.everything_in(world.inbox).await;

    world
        .run(Command::Flag {
            target: MessageTarget::Selection,
            flagged: Some(true),
        })
        .await
        .expect("flag the mailbox");

    let queued = world.queued().await;
    assert_eq!(queued.len(), 4);
    assert!(
        !queued
            .iter()
            .any(|(target, _)| *target == OperationTarget::Message(already)),
        "it was already flagged; there is nothing to tell the server"
    );
    assert_eq!(
        completion(&world.drained().await).await,
        Some(("Flagged 4 messages", true)),
        "the sentence counts what changed, not what was selected"
    );
    for message in &rest {
        assert!(world.flags_of(*message).await.is_flagged());
    }
}

#[tokio::test]
async fn one_undo_takes_a_whole_mailbox_flag_back() {
    let world = world().await;
    let already = world.message(world.inbox, &[Flag::Flagged]).await;
    let mut rest: Vec<MessageId> = Vec::new();
    for _ in 0..8 {
        rest.push(world.message(world.inbox, &[]).await);
    }
    world.everything_in(world.inbox).await;
    world
        .run(Command::Flag {
            target: MessageTarget::Selection,
            flagged: Some(true),
        })
        .await
        .expect("flag the mailbox");
    let _ = world.drained().await;

    world.run(Command::Undo).await.expect("undo");

    for message in &rest {
        assert!(
            !world.flags_of(*message).await.is_flagged(),
            "all the way back"
        );
    }
    assert!(
        world.flags_of(already).await.is_flagged(),
        "undo takes back what the action flagged, not what was flagged already"
    );
    assert_eq!(
        world.run(Command::Undo).await,
        Err(CommandError::rejected("Nothing to undo")),
        "one entry, not eight"
    );
}

#[tokio::test]
async fn a_whole_mailbox_already_agreeing_with_the_flag_says_so() {
    let world = world().await;
    world.message(world.inbox, &[Flag::Flagged]).await;
    world.message(world.inbox, &[Flag::Flagged]).await;
    world.everything_in(world.inbox).await;

    assert_eq!(
        world
            .run(Command::Flag {
                target: MessageTarget::Selection,
                flagged: Some(true),
            })
            .await,
        Err(CommandError::rejected("Already set"))
    );
}

#[tokio::test]
async fn a_whole_mailbox_flag_over_an_empty_mailbox_says_so() {
    let world = world().await;
    world.everything_in(world.inbox).await;

    assert_eq!(
        world
            .run(Command::Flag {
                target: MessageTarget::Selection,
                flagged: Some(true),
            })
            .await,
        Err(CommandError::rejected("There is nothing here to change"))
    );
}

#[tokio::test]
async fn a_whole_mailbox_flag_tells_the_list_to_reload_rather_than_naming_rows() {
    let world = world().await;
    world.message(world.inbox, &[]).await;
    world.everything_in(world.inbox).await;

    world
        .run(Command::ToggleRead {
            target: MessageTarget::Selection,
            unread: Some(false),
        })
        .await
        .expect("mark the mailbox read");

    let events = world.drained().await;
    assert!(events.contains(&Event::MessageListChanged {
        account: world.account.id,
        mailbox: world.inbox
    }));
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::MessagesChanged { .. })),
        "naming the rows is exactly what this path must not do"
    );
}

#[tokio::test]
async fn archiving_a_thread_group_archives_every_copy_one_unit_per_account() {
    // #184, ADR 0005 Q2: archiving a deduped unified row must hit every copy, one operation per
    // account queue.
    let world = world().await;
    let (second, second_inbox, second_archive) = {
        let connection = world.database.connect().await.expect("a connection");
        let mut account = postio_model::Account::new(
            "Second",
            postio_model::EmailAddress::new(None::<String>, "grace@example.org"),
        );
        postio_storage::repository::AccountRepository::new(&connection)
            .create(&mut account)
            .await
            .expect("second account");
        let inbox = test_support::mailbox(&connection, &account, "INBOX")
            .await
            .id;
        let archive = test_support::mailbox(&connection, &account, "Archive")
            .await
            .id;
        (account.id, inbox, archive)
    };

    let file = async |account: AccountId, mailbox: MailboxId| -> ThreadId {
        let connection = world.database.connect().await.expect("a connection");
        let mut message = Message::new(account, mailbox, Timestamp::now());
        message.rfc_message_id = Some(postio_model::RfcMessageId::new("<pair@example.com>"));
        message.subject = Some("Paired".to_owned());
        MessageRepository::new(&connection)
            .create(&mut message)
            .await
            .expect("a message");
        postio_storage::repository::ThreadingRepository::new(&connection, account)
            .thread(&message)
            .await
            .expect("threaded")
            .thread_id
    };
    let first_thread = file(world.account.id, world.inbox).await;
    let second_thread = file(second, second_inbox).await;

    world
        .run(Command::Archive {
            target: MessageTarget::Threads(vec![first_thread, second_thread]),
        })
        .await
        .expect("the group archives");

    let connection = world.database.connect().await.expect("a connection");
    let messages = MessageRepository::new(&connection);
    let in_archive = async |mailbox: MailboxId| -> u32 {
        messages
            .count(&postio_storage::repository::ListQuery {
                scope: postio_storage::repository::ListScope::Mailbox(mailbox),
                limit: 10,
                after: None,
            })
            .await
            .expect("a count")
    };
    assert_eq!(
        in_archive(world.archive).await,
        1,
        "the first account's copy moved"
    );
    assert_eq!(
        in_archive(second_archive).await,
        1,
        "and the second account's copy moved into *its own* Archive"
    );

    let queue = postio_storage::repository::OperationQueueRepository::new(&connection);
    let first_ops = queue
        .pending(world.account.id, Timestamp::now())
        .await
        .expect("queue");
    let second_ops = queue
        .pending(second, Timestamp::now())
        .await
        .expect("queue");
    assert_eq!(first_ops.len(), 1, "one operation in the first queue");
    assert_eq!(
        second_ops.len(),
        1,
        "one in the second: per-account, always"
    );
}

#[tokio::test]
async fn a_move_to_another_accounts_folder_starts_the_saga_not_a_move() {
    let world = world().await;
    let (second, second_inbox) = {
        let connection = world.database.connect().await.expect("a connection");
        let mut account = postio_model::Account::new(
            "Second",
            postio_model::EmailAddress::new(None::<String>, "grace@example.org"),
        );
        postio_storage::repository::AccountRepository::new(&connection)
            .create(&mut account)
            .await
            .expect("second account");
        let inbox = test_support::mailbox(&connection, &account, "INBOX")
            .await
            .id;
        (account.id, inbox)
    };
    let message = world.message(world.inbox, &[]).await;
    world.looking_at(world.inbox, &[], Some(message)).await;

    world
        .run(Command::Move {
            target: MessageTarget::Messages(vec![message]),
            to: Some(second_inbox),
        })
        .await
        .expect("the move starts");

    let connection = world.database.connect().await.expect("a connection");
    let queue = postio_storage::repository::OperationQueueRepository::new(&connection);
    let source_ops = queue
        .pending(world.account.id, Timestamp::now())
        .await
        .expect("queue");
    let target_ops = queue
        .pending(second, Timestamp::now())
        .await
        .expect("queue");
    assert_eq!(source_ops.len(), 1);
    assert_eq!(
        source_ops[0].operation.op_type(),
        "cross_account_remove",
        "the source queue holds phase 3, and only phase 3"
    );
    assert_eq!(target_ops.len(), 1);
    assert_eq!(target_ops[0].operation.op_type(), "cross_account_copy");

    let messages = MessageRepository::new(&connection);
    let source_row = messages.get(message).await.expect("read").expect("the row");
    assert!(
        source_row.sync.deleted_locally,
        "the source row is hidden at once; the saga reconciles"
    );
    let copies = messages
        .count(&postio_storage::repository::ListQuery {
            scope: postio_storage::repository::ListScope::Mailbox(second_inbox),
            limit: 10,
            after: None,
        })
        .await
        .expect("a count");
    assert_eq!(copies, 1, "the provisional copy is already in the target");
}

async fn second_account(world: &World) -> (postio_model::ids::AccountId, MailboxId) {
    let connection = world.database.connect().await.expect("a connection");
    let mut account = postio_model::Account::new(
        "Second",
        postio_model::EmailAddress::new(None::<String>, "grace@example.org"),
    );
    postio_storage::repository::AccountRepository::new(&connection)
        .create(&mut account)
        .await
        .expect("second account");
    let inbox = test_support::mailbox(&connection, &account, "INBOX")
        .await
        .id;
    (account.id, inbox)
}

/// #940: the provisional copy carries no server identity; asserted on the row as stored, since
/// the struct is correct until `create` persists all four fields.
#[tokio::test]
async fn the_provisional_copy_carries_no_server_identity() {
    let world = world().await;
    let (_second, second_inbox) = second_account(&world).await;

    let source = {
        let connection = world.database.connect().await.expect("a connection");
        let mut message = Message::new(world.account.id, world.inbox, Timestamp::now());
        message.server.uid = Some(4242.into());
        message.server.uid_validity = Some(9.into());
        message.server.mod_seq = Some(777.into());
        message.server.remote_id = Some(postio_model::RemoteId::new("9:4242"));
        MessageRepository::new(&connection)
            .create(&mut message)
            .await
            .expect("a message the source server has seen")
    };
    world.looking_at(world.inbox, &[], Some(source)).await;

    world
        .run(Command::Move {
            target: MessageTarget::Messages(vec![source]),
            to: Some(second_inbox),
        })
        .await
        .expect("the move starts");

    let connection = world.database.connect().await.expect("a connection");
    let messages = MessageRepository::new(&connection);
    let rows = messages
        .page(&postio_storage::repository::ListQuery {
            scope: postio_storage::repository::ListScope::Mailbox(second_inbox),
            limit: 10,
            after: None,
        })
        .await
        .expect("a read");
    let mut stored: Vec<Message> = Vec::new();
    for row in rows {
        stored.push(
            messages
                .get(row.id)
                .await
                .expect("a read")
                .expect("the row the page just listed"),
        );
    }
    let copy = stored
        .first()
        .expect("the provisional copy is in the target mailbox");

    assert!(
        !copy.server.is_known_to_server(),
        "the target server has never seen this row and it says otherwise: \
         uid {:?}, remote_id {:?}",
        copy.server.uid,
        copy.server.remote_id
    );
    assert_eq!(
        copy.server,
        postio_model::ServerIdentifiers::default(),
        "a row no server has seen has no server identity -- and clearing \
         the fields one at a time is exactly how two of the four were \
         missed"
    );

    let source_remote = messages
        .get(source)
        .await
        .expect("a read")
        .expect("the source row")
        .server
        .remote_id
        .expect("the source keeps its own identity");
    assert!(
        stored
            .iter()
            .all(|row| row.server.remote_id.as_ref() != Some(&source_remote)),
        "a row in the target mailbox answers to {source_remote}, which is \
         an id account A's server minted"
    );
}

async fn advance_saga(
    world: &World,
    source: MessageId,
    phase: postio_storage::repository::MovePhase,
) {
    use postio_storage::repository::{CrossAccountMoveRepository, MovePhase};
    let connection = world.database.connect().await.expect("a connection");
    let sagas = CrossAccountMoveRepository::new(&connection);
    let id = sagas
        .for_sources(&[source], OPEN_PHASES)
        .await
        .expect("a read")
        .first()
        .expect("a saga")
        .id;
    let saga = sagas.get(id).await.expect("a read").expect("a saga");
    let queue = OperationQueueRepository::new(&connection);

    if let Some(copy) = saga.target_message {
        while let Some(operation) = queue
            .pending_for(postio_model::OperationTarget::Message(copy))
            .await
            .expect("a read")
        {
            queue
                .delete(operation.id)
                .await
                .expect("the copy operation ran");
        }
    }
    sagas
        .confirm(id, Some(&postio_model::RemoteId::new("77:9")))
        .await
        .expect("the target server proved where it landed");

    if phase == MovePhase::Done {
        if let Some(source) = saga.source_message {
            while let Some(operation) = queue
                .pending_for(postio_model::OperationTarget::Message(source))
                .await
                .expect("a read")
            {
                queue.delete(operation.id).await.expect("the removal ran");
            }
        }
        sagas
            .transition(id, MovePhase::Done)
            .await
            .expect("the source copy went");
    }
}

async fn only_saga(
    world: &World,
    source: MessageId,
) -> postio_storage::repository::CrossAccountMove {
    use postio_storage::repository::MovePhase;
    let connection = world.database.connect().await.expect("a connection");
    let mut all = postio_storage::repository::CrossAccountMoveRepository::new(&connection)
        .for_sources(
            &[source],
            &[
                MovePhase::Copying,
                MovePhase::Unconfirmed,
                MovePhase::Confirmed,
                MovePhase::Done,
                MovePhase::Aborted,
            ],
        )
        .await
        .expect("a read");
    assert_eq!(all.len(), 1, "the fixture makes exactly one saga");
    all.remove(0)
}

/// #531: `u` after a completed cross-account move runs the saga backwards, with source and
/// target exchanged.
#[tokio::test]
async fn undo_after_the_move_completed_starts_the_inverse_saga() {
    use postio_storage::repository::{CrossAccountMoveRepository, MovePhase};
    let world = world().await;
    let (second, second_inbox) = second_account(&world).await;
    let message = world.message(world.inbox, &[]).await;
    world.looking_at(world.inbox, &[], Some(message)).await;

    world
        .run(Command::Move {
            target: MessageTarget::Messages(vec![message]),
            to: Some(second_inbox),
        })
        .await
        .expect("the move starts");
    advance_saga(&world, message, MovePhase::Done).await;
    let forward = only_saga(&world, message).await;
    let copy = forward.target_message.expect("the provisional copy");

    world
        .run(Command::Undo)
        .await
        .expect("undo starts the inverse saga");

    let connection = world.database.connect().await.expect("a connection");
    let messages = MessageRepository::new(&connection);

    assert!(
        !messages
            .get(message)
            .await
            .expect("read")
            .expect("the source row")
            .sync
            .deleted_locally,
        "the message is back in the account it came from, at once"
    );
    assert!(
        messages
            .get(copy)
            .await
            .expect("read")
            .expect("the copy is still a row until its server agrees")
            .sync
            .deleted_locally,
        "and gone from the account it went to"
    );

    let sagas = CrossAccountMoveRepository::new(&connection);
    let inverse = sagas
        .for_sources(&[copy], OPEN_PHASES)
        .await
        .expect("a read")
        .into_iter()
        .find(|saga| saga.id != forward.id)
        .expect("undo started an inverse saga from the copy");

    assert_eq!(
        inverse.source_message,
        Some(copy),
        "the inverse removes the copy account B holds"
    );
    assert_eq!(
        inverse.target_account,
        Some(world.account.id),
        "and restores it to the account the message came from"
    );
    assert_eq!(inverse.target_message, Some(message));
    assert_eq!(inverse.phase, MovePhase::Copying);

    let queue = postio_storage::repository::OperationQueueRepository::new(&connection);
    let on_a: Vec<String> = queue
        .pending(world.account.id, Timestamp::now())
        .await
        .expect("queue")
        .into_iter()
        .map(|row| row.operation.op_type().to_owned())
        .collect();
    let on_b: Vec<String> = queue
        .pending(second, Timestamp::now())
        .await
        .expect("queue")
        .into_iter()
        .map(|row| row.operation.op_type().to_owned())
        .collect();
    assert_eq!(
        on_a,
        vec!["cross_account_copy"],
        "account A is asked to take the message back"
    );
    assert_eq!(
        on_b,
        vec!["cross_account_remove"],
        "account B is asked to give it up -- and only after A confirms"
    );
}

/// #531: nothing has reached either server, so undo is local bookkeeping and can be complete.
#[tokio::test]
async fn undo_of_a_move_that_has_not_reached_a_server_cancels_the_saga() {
    let world = world().await;
    let (second, second_inbox) = second_account(&world).await;
    let message = world.message(world.inbox, &[]).await;
    world.looking_at(world.inbox, &[], Some(message)).await;
    world
        .run(Command::Move {
            target: MessageTarget::Messages(vec![message]),
            to: Some(second_inbox),
        })
        .await
        .expect("the move starts");

    world
        .run(Command::Undo)
        .await
        .expect("undo cancels the saga");

    let connection = world.database.connect().await.expect("a connection");
    let messages = MessageRepository::new(&connection);
    let source_row = messages.get(message).await.expect("read").expect("the row");
    assert!(
        !source_row.sync.deleted_locally,
        "the source row is visible again -- it never left"
    );

    let copies = messages
        .count(&postio_storage::repository::ListQuery {
            scope: postio_storage::repository::ListScope::Mailbox(second_inbox),
            limit: 10,
            after: None,
        })
        .await
        .expect("a count");
    assert_eq!(copies, 0, "the provisional copy in the target is gone");

    let queue = postio_storage::repository::OperationQueueRepository::new(&connection);
    assert!(
        queue
            .pending(world.account.id, Timestamp::now())
            .await
            .expect("queue")
            .is_empty(),
        "the remove never runs: it was withdrawn, not left to be skipped"
    );
    assert!(
        queue
            .pending(second, Timestamp::now())
            .await
            .expect("queue")
            .is_empty(),
        "and neither does the copy"
    );

    let phase: String = postio_storage::sql::one(
        &connection,
        "SELECT phase FROM cross_account_moves",
        (),
        |row| postio_storage::sql::RowExt::col(row, 0),
    )
    .await
    .expect("the saga row");
    assert_eq!(
        phase, "aborted",
        "the saga ends in the phase that means nothing was deleted"
    );
}

/// #531: undoing at `confirmed` must withdraw the forward removal first, or A's queue deletes
/// the message the inverse just restored.
#[tokio::test]
async fn undo_at_confirmed_withdraws_the_removal_that_would_delete_the_restored_copy() {
    use postio_storage::repository::{CrossAccountMoveRepository, MovePhase};
    let world = world().await;
    let (second, second_inbox) = second_account(&world).await;
    let message = world.message(world.inbox, &[]).await;
    world.looking_at(world.inbox, &[], Some(message)).await;

    world
        .run(Command::Move {
            target: MessageTarget::Messages(vec![message]),
            to: Some(second_inbox),
        })
        .await
        .expect("the move starts");
    advance_saga(&world, message, MovePhase::Confirmed).await;
    let forward = only_saga(&world, message).await;

    {
        let connection = world.database.connect().await.expect("a connection");
        let pending: Vec<String> =
            postio_storage::repository::OperationQueueRepository::new(&connection)
                .pending(world.account.id, Timestamp::now())
                .await
                .expect("queue")
                .into_iter()
                .map(|row| row.operation.op_type().to_owned())
                .collect();
        assert_eq!(
            pending,
            vec!["cross_account_remove"],
            "the forward removal has to be pending, or this test cannot fail"
        );
    }

    world
        .run(Command::Undo)
        .await
        .expect("undo inverts the saga");

    let connection = world.database.connect().await.expect("a connection");
    let sagas = CrossAccountMoveRepository::new(&connection);
    assert_eq!(
        sagas
            .get(forward.id)
            .await
            .expect("a read")
            .expect("the forward saga")
            .phase,
        MovePhase::Aborted,
        "the forward saga has to stop, or its removal is still legal"
    );

    let queue = postio_storage::repository::OperationQueueRepository::new(&connection);
    let on_a: Vec<String> = queue
        .pending(world.account.id, Timestamp::now())
        .await
        .expect("queue")
        .into_iter()
        .map(|row| row.operation.op_type().to_owned())
        .collect();
    assert_eq!(
        on_a,
        vec!["cross_account_copy"],
        "account A's queue still holds the forward removal, which will \
         delete the message the inverse just put back: {on_a:?}"
    );
    assert!(
        !MessageRepository::new(&connection)
            .get(message)
            .await
            .expect("read")
            .expect("the source row")
            .sync
            .deleted_locally,
        "and the message is back in the account it came from"
    );
    let _ = second;
}

/// #531: one unprovable message must not pin the others; the undo does what it can and names
/// what it skipped.
#[tokio::test]
async fn a_bulk_undo_inverts_what_it_can_and_names_what_it_skipped() {
    use postio_storage::repository::{CrossAccountMoveRepository, MovePhase};
    let world = world().await;
    let (_second, second_inbox) = second_account(&world).await;
    let first = world.message(world.inbox, &[]).await;
    let second_message = world.message(world.inbox, &[]).await;
    world
        .looking_at(world.inbox, &[first, second_message], Some(first))
        .await;

    world
        .run(Command::Move {
            target: MessageTarget::Selection,
            to: Some(second_inbox),
        })
        .await
        .expect("both moves start");

    advance_saga(&world, first, MovePhase::Done).await;
    {
        let connection = world.database.connect().await.expect("a connection");
        let sagas = CrossAccountMoveRepository::new(&connection);
        let id = sagas
            .for_sources(&[second_message], OPEN_PHASES)
            .await
            .expect("a read")
            .first()
            .expect("the second saga")
            .id;
        sagas
            .transition(id, MovePhase::Unconfirmed)
            .await
            .expect("its append could not be proven");
    }

    world
        .run(Command::Undo)
        .await
        .expect("the undo proceeds rather than refusing outright");

    let said = world
        .drained()
        .await
        .into_iter()
        .find_map(|event| match event {
            Event::UndoPerformed { description } => Some(description),
            _ => None,
        })
        .expect("undo says what it did");
    assert!(
        said.contains('1') && said.to_lowercase().contains("could not be confirmed"),
        "the sentence has to name the one it could not take back, or the \
         user believes they have both: {said:?}"
    );

    let connection = world.database.connect().await.expect("a connection");
    let messages = MessageRepository::new(&connection);
    assert!(
        !messages
            .get(first)
            .await
            .expect("read")
            .expect("the first row")
            .sync
            .deleted_locally,
        "the provable one came back"
    );
    assert!(
        messages
            .get(second_message)
            .await
            .expect("read")
            .expect("the second row")
            .sync
            .deleted_locally,
        "and the unprovable one is untouched, exactly where it was"
    );
}

/// #531 / ADR 0005 Q9: an unconfirmed append is the one phase undo refuses, out loud.
#[tokio::test]
async fn undo_of_an_unconfirmable_move_is_refused_not_faked() {
    let world = world().await;
    let (_second, second_inbox) = second_account(&world).await;
    let message = world.message(world.inbox, &[]).await;
    world.looking_at(world.inbox, &[], Some(message)).await;
    world
        .run(Command::Move {
            target: MessageTarget::Messages(vec![message]),
            to: Some(second_inbox),
        })
        .await
        .expect("the move starts");

    {
        let connection = world.database.connect().await.expect("a connection");
        let sagas = postio_storage::repository::CrossAccountMoveRepository::new(&connection);
        let id = sagas
            .for_sources(&[message], OPEN_PHASES)
            .await
            .expect("read")
            .first()
            .expect("a saga")
            .id;
        sagas
            .transition(id, postio_storage::repository::MovePhase::Unconfirmed)
            .await
            .expect("the append ran and could not be proven");
    }

    let outcome = world.run(Command::Undo).await;

    assert!(
        outcome.is_err(),
        "an unprovable copy cannot be undone by guessing"
    );
    let connection = world.database.connect().await.expect("a connection");
    let source_row = MessageRepository::new(&connection)
        .get(message)
        .await
        .expect("read")
        .expect("the row");
    assert!(
        source_row.sync.deleted_locally,
        "and a refused undo changes nothing"
    );
    let phase: String = postio_storage::sql::one(
        &connection,
        "SELECT phase FROM cross_account_moves",
        (),
        |row| postio_storage::sql::RowExt::col(row, 0),
    )
    .await
    .expect("the saga row");
    assert_eq!(phase, "unconfirmed", "least of all the saga");
}

#[tokio::test]
async fn a_move_within_one_account_stays_a_single_move_operation() {
    let world = world().await;
    let message = world.message(world.inbox, &[]).await;
    world.looking_at(world.inbox, &[], Some(message)).await;

    world
        .run(Command::Move {
            target: MessageTarget::Messages(vec![message]),
            to: Some(world.archive),
        })
        .await
        .expect("the move applies");

    let connection = world.database.connect().await.expect("a connection");
    let queue = postio_storage::repository::OperationQueueRepository::new(&connection);
    let ops = queue
        .pending(world.account.id, Timestamp::now())
        .await
        .expect("queue");
    assert_eq!(ops.len(), 1, "one operation on one queue");
    assert_eq!(ops[0].operation.op_type(), "move");
    let sagas: i64 = postio_storage::sql::one(
        &connection,
        "SELECT count(*) FROM cross_account_moves",
        (),
        |row| postio_storage::sql::RowExt::col(row, 0),
    )
    .await
    .expect("count");
    assert_eq!(
        sagas, 0,
        "and no saga exists for the common case to pay for"
    );
}

#[tokio::test]
async fn nothing_selected_and_nothing_focused_is_a_rejection() {
    let world = world().await;

    let outcome = world
        .run(Command::Archive {
            target: MessageTarget::Selection,
        })
        .await;

    assert_eq!(outcome, Err(CommandError::rejected("Nothing selected")));
}

#[tokio::test]
async fn an_account_with_no_archive_folder_says_so() {
    let world = world().await;
    {
        let connection = world.database.connect().await.expect("a connection");
        let mailboxes = MailboxRepository::new(&connection);
        let archive = mailboxes
            .get(world.archive)
            .await
            .expect("a read")
            .expect("the folder");
        assert_eq!(archive.role, MailboxRole::Archive);
        mailboxes.delete(world.archive).await.expect("a delete");
    }
    let message = world.message(world.inbox, &[]).await;
    world.looking_at(world.inbox, &[], Some(message)).await;

    let outcome = world
        .run(Command::Archive {
            target: MessageTarget::Selection,
        })
        .await;

    assert!(
        matches!(outcome, Err(CommandError::Rejected(_))),
        "inventing a folder because a key was pressed is not this \
         command's decision to make"
    );
}

#[tokio::test]
async fn undo_with_nothing_to_take_back_is_a_rejection() {
    let world = world().await;

    let outcome = world.run(Command::Undo).await;

    assert_eq!(
        outcome,
        Err(CommandError::rejected("Nothing to undo")),
        "a quiet hint, not a failure: `u` on a fresh session is ordinary"
    );
    assert!(world.drained().await.is_empty(), "and nothing happened");
}

#[tokio::test]
async fn undoing_twice_walks_back_through_history_rather_than_toggling() {
    let world = world().await;
    let first = world.message(world.inbox, &[]).await;
    let second = world.message(world.inbox, &[]).await;
    for message in [first, second] {
        world.looking_at(world.inbox, &[], Some(message)).await;
        world
            .run(Command::Delete {
                target: MessageTarget::Selection,
            })
            .await
            .expect("delete");
    }

    world.run(Command::Undo).await.expect("undo");

    assert_eq!(world.mailbox_of(first).await, world.inbox);
    assert_eq!(world.mailbox_of(second).await, world.inbox);
    assert_eq!(
        world.run(Command::Undo).await,
        Err(CommandError::rejected("Nothing to undo")),
        "a burst is one unit, so there is nothing behind it"
    );
}

#[tokio::test]
async fn every_wired_command_has_a_handler_and_an_arm() {
    let world = world().await;
    let bus = dispatcher(world.actions.clone());
    assert_eq!(bus.await.wired().collect::<Vec<_>>(), WIRED.to_vec());

    let message = world.message(world.inbox, &[]).await;
    for id in WIRED.iter().copied().filter(|id| *id != CommandId::Undo) {
        world.looking_at(world.inbox, &[], Some(message)).await;
        let outcome = world.run(Command::default_for(id)).await;
        assert!(
            !matches!(&outcome, Err(CommandError::Rejected(reason)) if reason.contains("not wired up")),
            "`{id}` is registered on the bus but `act` has no arm for it"
        );
    }
}

#[tokio::test]
async fn the_bus_answers_add_label() {
    // `WIRED` is what subscribes a command to the bus; `AddLabel` had a handler and an arm but
    // was missing from it.
    let world = world().await;
    let bus = dispatcher(world.actions.clone());
    assert!(
        bus.await.wired().any(|id| id == CommandId::AddLabel),
        "AddLabel is not on the bus, so a command carrying a label \
         reaches nothing that writes"
    );
}

#[tokio::test]
async fn a_label_goes_on_the_selection_and_undo_takes_it_off() {
    let world = world().await;
    let message = world.message(world.inbox, &[]).await;
    let work = world.label("Work").await;

    world
        .run(Command::AddLabel {
            target: MessageTarget::Messages(vec![message]),
            label: Some(work),
            on: None,
        })
        .await
        .expect("label it");

    assert_eq!(world.labels_of(message).await, vec![work]);
    assert!(
        world
            .flags_of(message)
            .await
            .contains(&Flag::Keyword("Work".to_owned())),
        "the label is not on the message as a keyword: {:?}",
        world.flags_of(message).await
    );

    world.run(Command::Undo).await.expect("undo");
    assert!(
        world.labels_of(message).await.is_empty(),
        "`u` left the label on, and the registry promises Recovery::Undo"
    );
    assert!(
        !world
            .flags_of(message)
            .await
            .contains(&Flag::Keyword("Work".to_owned())),
        "the keyword outlived the label it stands for"
    );
}

#[tokio::test]
async fn labelling_tells_the_server_and_undo_tells_it_the_other_thing() {
    let world = world().await;
    let message = world.message(world.inbox, &[]).await;
    let work = world.label("Work").await;
    let keyword: postio_model::FlagSet =
        std::iter::once(Flag::Keyword("Work".to_owned())).collect();

    world
        .run(Command::AddLabel {
            target: MessageTarget::Messages(vec![message]),
            label: Some(work),
            on: None,
        })
        .await
        .expect("label it");

    let connection = world.database.connect().await.expect("a connection");
    let queued = OperationQueueRepository::new(&connection)
        .pending(world.account.id, Timestamp::now())
        .await
        .expect("the queue");
    assert_eq!(
        queued
            .iter()
            .map(|row| row.operation.clone())
            .collect::<Vec<_>>(),
        vec![Operation::SetFlags {
            flags: keyword.clone()
        }],
        "a label is a keyword on the wire, and the queue is how it gets there"
    );
}

#[tokio::test]
async fn a_label_already_on_the_message_is_not_applied_twice() {
    let world = world().await;
    let message = world.message(world.inbox, &[]).await;
    let work = world.label("Work").await;
    let on = |on| Command::AddLabel {
        target: MessageTarget::Messages(vec![message]),
        label: Some(work),
        on: Some(on),
    };

    world.run(on(true)).await.expect("label it");
    assert_eq!(
        world.run(on(true)).await,
        Err(CommandError::rejected("Already set")),
        "a second `L` on a labelled message must not enqueue a second \
         operation, or `u` would take back something nobody did"
    );
    assert_eq!(world.labels_of(message).await, vec![work]);
}

#[tokio::test]
async fn a_label_with_no_label_asks_rather_than_failing() {
    let world = world().await;
    world.message(world.inbox, &[]).await;
    assert_eq!(
        world
            .run(Command::AddLabel {
                target: MessageTarget::Selection,
                label: None,
                on: None,
            })
            .await,
        Err(CommandError::rejected("Pick a label to add"))
    );
}

#[tokio::test]
async fn mapping_a_role_points_it_at_one_folder_and_says_so() {
    let world = world().await;
    let (_sent, sent_messages) = world.two_sent_folders().await;
    assert_eq!(
        world.wearing(postio_model::MailboxRole::Sent).await.len(),
        2,
        "the fixture starts in #943's state: two folders wearing one role"
    );

    world.map_sent_to(Some("Sent Messages")).await.expect("map");

    let events = world.drained().await;
    assert!(
        events.contains(&Event::MailboxesChanged {
            account: world.account.id
        }),
        "the sidebar has to relabel: {events:?}"
    );
    assert_eq!(
        completion(&events).await,
        Some(("Changed a folder's role", true))
    );
    assert_eq!(
        world.wearing(postio_model::MailboxRole::Sent).await,
        vec![sent_messages],
        "exactly one selectable row wears the role, and it is the chosen one"
    );
    assert_eq!(
        world
            .mapped(postio_model::MailboxRole::Sent)
            .await
            .as_deref(),
        Some("Sent Messages"),
        "and the choice is written down where discovery reads it"
    );
}

#[tokio::test]
async fn undoing_a_mapping_restores_the_one_before_it() {
    let world = world().await;
    let (sent, sent_messages) = world.two_sent_folders().await;

    world
        .map_sent_to(Some("Sent Messages"))
        .await
        .expect("first choice");
    world
        .map_sent_to(Some("Sent"))
        .await
        .expect("second choice");
    let _ = world.drained().await;
    assert_eq!(
        world.wearing(postio_model::MailboxRole::Sent).await,
        vec![sent]
    );

    world.run(Command::Undo).await.expect("undo");

    let events = world.drained().await;
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::UndoPerformed { .. })),
        "{events:?}"
    );
    assert_eq!(
        world
            .mapped(postio_model::MailboxRole::Sent)
            .await
            .as_deref(),
        Some("Sent Messages"),
        "undo is the previous entry, not the absence of one"
    );
    assert_eq!(
        world.wearing(postio_model::MailboxRole::Sent).await,
        vec![sent_messages]
    );

    world.run(Command::Undo).await.expect("undo again");
    assert_eq!(
        world.mapped(postio_model::MailboxRole::Sent).await,
        None,
        "and undoing the first choice is back to automatic"
    );
}

#[tokio::test]
async fn mapping_to_a_folder_the_account_does_not_have_is_refused() {
    let world = world().await;
    let (sent, sent_messages) = world.two_sent_folders().await;

    let outcome = world.map_sent_to(Some("Nowhere")).await;

    assert!(
        matches!(outcome, Err(CommandError::Rejected(_))),
        "a folder the server never listed is not a place mail can go: {outcome:?}"
    );
    assert_eq!(world.mapped(postio_model::MailboxRole::Sent).await, None);
    assert_eq!(
        world.wearing(postio_model::MailboxRole::Sent).await,
        vec![sent, sent_messages],
        "nothing moved"
    );
    assert!(
        world.drained().await.is_empty(),
        "and nothing was announced"
    );
}

mod contacts {
    use super::*;
    use postio_core::{ContactAddressAction, ContactJoinAction};
    use postio_model::{ContactId, ContactState, EmailAddress};
    use postio_storage::repository::ContactRepository;

    async fn person(world: &World, name: &str, emails: &[&str]) -> ContactId {
        let connection = world.database.connect().await.expect("a connection");
        let addresses: Vec<EmailAddress> = emails
            .iter()
            .map(|e| EmailAddress::new(None::<String>, *e))
            .collect();
        ContactRepository::new(&connection)
            .create(Some(name), &addresses)
            .await
            .expect("a person")
    }

    async fn get(world: &World, id: ContactId) -> Option<postio_model::Contact> {
        let connection = world.database.connect().await.expect("a connection");
        ContactRepository::new(&connection)
            .get(id)
            .await
            .expect("get")
    }

    fn changed(events: &[Event]) -> Option<bool> {
        events.iter().find_map(|event| match event {
            Event::ContactsChanged { names_changed } => Some(*names_changed),
            _ => None,
        })
    }

    #[tokio::test]
    async fn a_join_writes_says_so_and_undoes_exactly() {
        let world = world().await;
        let work = person(&world, "Ada at work", &["ada@work.example"]).await;
        let home = person(&world, "Ada at home", &["ada@home.example"]).await;
        let before = (get(&world, work).await, get(&world, home).await);

        world
            .run(Command::ContactJoin {
                action: ContactJoinAction::Join {
                    into: work,
                    others: vec![home],
                    name: "Ada Lovelace".into(),
                    organization: None,
                },
            })
            .await
            .expect("join");
        let events = world.drained().await;
        assert_eq!(
            changed(&events),
            Some(true),
            "a join changes whose name mail shows"
        );
        assert!(events.contains(&Event::ActionCompleted {
            description: "Merged contacts".into(),
            undoable: true,
        }));
        let joined = get(&world, work).await.expect("ada");
        assert_eq!(joined.addresses.len(), 2);
        assert_eq!(
            get(&world, home).await.expect("home").state,
            ContactState::Merged
        );

        world.run(Command::Undo).await.expect("undo");
        assert_eq!(
            (get(&world, work).await, get(&world, home).await),
            before,
            "both people exactly as they were"
        );
        assert_eq!(changed(&world.drained().await), Some(true));
    }

    #[tokio::test]
    async fn two_joins_in_a_burst_are_two_undos() {
        let world = world().await;
        let a = person(&world, "A", &["a@example.com"]).await;
        let b = person(&world, "B", &["b@example.com"]).await;
        let c = person(&world, "C", &["c@example.com"]).await;
        for other in [b, c] {
            world
                .run(Command::ContactJoin {
                    action: ContactJoinAction::Join {
                        into: a,
                        others: vec![other],
                        name: "A".into(),
                        organization: None,
                    },
                })
                .await
                .expect("join");
        }
        world.run(Command::Undo).await.expect("undo the second");
        assert_eq!(get(&world, c).await.expect("c").state, ContactState::Live);
        assert_eq!(
            get(&world, b).await.expect("b").state,
            ContactState::Merged,
            "the first join stands until it is undone too"
        );
    }

    #[tokio::test]
    async fn detaching_and_undoing_puts_the_address_back() {
        let world = world().await;
        let ada = person(&world, "Ada", &["ada@work.example", "ada@old.example"]).await;
        let old = get(&world, ada)
            .await
            .expect("ada")
            .addresses
            .into_iter()
            .find(|a| a.address.address == "ada@old.example")
            .expect("old")
            .id;

        world
            .run(Command::ContactDetachAddress { address: Some(old) })
            .await
            .expect("detach");
        assert_eq!(get(&world, ada).await.expect("ada").addresses.len(), 1);

        world.run(Command::Undo).await.expect("undo");
        assert_eq!(get(&world, ada).await.expect("ada").addresses.len(), 2);
    }

    #[tokio::test]
    async fn adding_an_address_and_undoing_lets_it_go() {
        let world = world().await;
        let ada = person(&world, "Ada", &["ada@work.example"]).await;

        world
            .run(Command::ContactAddAddress {
                action: ContactAddressAction::Add {
                    person: ada,
                    address: EmailAddress::new(None::<String>, "ada@home.example"),
                },
            })
            .await
            .expect("add");
        assert_eq!(get(&world, ada).await.expect("ada").addresses.len(), 2);

        world.run(Command::Undo).await.expect("undo");
        assert_eq!(get(&world, ada).await.expect("ada").addresses.len(), 1);
    }

    #[tokio::test]
    async fn an_owned_address_is_refused_by_add_and_moved_by_put() {
        let world = world().await;
        let ada = person(&world, "Ada", &["ada@example.com"]).await;
        let grace = person(&world, "Grace", &["grace@example.org", "g@example.org"]).await;
        let refused = world
            .run(Command::ContactAddAddress {
                action: ContactAddressAction::Add {
                    person: ada,
                    address: EmailAddress::new(None::<String>, "grace@example.org"),
                },
            })
            .await;
        assert!(refused.is_err(), "a live owner is asked, not overruled");

        let address = get(&world, grace)
            .await
            .expect("grace")
            .addresses
            .into_iter()
            .find(|a| a.address.address == "grace@example.org")
            .expect("address")
            .id;
        world
            .run(Command::ContactAddAddress {
                action: ContactAddressAction::Put {
                    address,
                    to: Some(ada),
                    revive: None,
                },
            })
            .await
            .expect("move it");
        assert_eq!(get(&world, ada).await.expect("ada").addresses.len(), 2);

        world.run(Command::Undo).await.expect("undo");
        assert_eq!(get(&world, grace).await.expect("grace").addresses.len(), 2);
    }

    #[tokio::test]
    async fn a_preferred_address_change_undoes() {
        let world = world().await;
        let ada = person(&world, "Ada", &["ada@work.example", "ada@home.example"]).await;
        let before = get(&world, ada).await.expect("ada").preferred;
        let other = get(&world, ada)
            .await
            .expect("ada")
            .addresses
            .into_iter()
            .find(|a| a.id != before)
            .expect("the other")
            .id;

        world
            .run(Command::ContactSetPreferred {
                person: Some(ada),
                address: Some(other),
            })
            .await
            .expect("prefer");
        assert_eq!(get(&world, ada).await.expect("ada").preferred, other);
        world.run(Command::Undo).await.expect("undo");
        assert_eq!(get(&world, ada).await.expect("ada").preferred, before);
    }

    #[tokio::test]
    async fn an_ask_never_reaches_the_store() {
        let world = world().await;
        assert!(
            world
                .run(Command::ContactJoin {
                    action: ContactJoinAction::Ask
                })
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn making_a_person_and_undoing_leaves_no_one() {
        use postio_core::ContactNewAction;
        let world = world().await;
        world
            .run(Command::ContactNew {
                action: ContactNewAction::Create {
                    name: Some("Grace Hopper".into()),
                    addresses: vec![EmailAddress::new(None::<String>, "grace@example.org")],
                },
            })
            .await
            .expect("create");
        let events = world.drained().await;
        assert_eq!(changed(&events), Some(true), "a new name for an address");
        let connection = world.database.connect().await.expect("a connection");
        let contacts = ContactRepository::new(&connection);
        let grace = contacts
            .by_address("grace@example.org")
            .await
            .expect("lookup")
            .expect("grace");
        assert_eq!(grace.state, ContactState::Live);

        world.run(Command::Undo).await.expect("undo");
        assert!(
            contacts
                .by_address("grace@example.org")
                .await
                .expect("lookup")
                .is_none(),
            "the address belongs to nobody again"
        );
        assert!(
            contacts
                .complete("gra", 8)
                .await
                .expect("complete")
                .is_empty(),
            "and nobody is offered"
        );
    }

    #[tokio::test]
    async fn an_edit_undoes_to_exactly_what_was_there() {
        use postio_core::ContactEditAction;
        let world = world().await;
        let ada = person(&world, "Ada", &["ada@example.com"]).await;
        let before = get(&world, ada).await;
        world
            .run(Command::ContactEdit {
                action: ContactEditAction::Edit {
                    person: ada,
                    edit: postio_model::PersonEdit {
                        name: Some("Ada Lovelace".into()),
                        organization: Some("Engines".into()),
                        note: None,
                    },
                },
            })
            .await
            .expect("edit");
        assert_eq!(changed(&world.drained().await), Some(true));
        assert_eq!(
            get(&world, ada).await.expect("ada").name.as_deref(),
            Some("Ada Lovelace")
        );
        world.run(Command::Undo).await.expect("undo");
        assert_eq!(get(&world, ada).await, before);
    }

    #[tokio::test]
    async fn a_card_switch_applies_at_once_and_undoes() {
        use postio_core::ContactEditAction;
        use postio_model::CardSwitch;
        let world = world().await;
        let ada = person(&world, "Ada", &["ada@example.com"]).await;
        let notifies = |world: &World| {
            let database = world.database.clone();
            async move {
                let reader = database.read().await.expect("a reader");
                postio_storage::repository::ContactSettingsRepository::new(&reader)
                    .get(ada)
                    .await
                    .expect("settings")
                    .notify
            }
        };
        assert!(!notifies(&world).await);
        world
            .run(Command::ContactEdit {
                action: ContactEditAction::Switch {
                    address: "ADA@example.com".into(),
                    switch: CardSwitch::Notify,
                    on: true,
                },
            })
            .await
            .expect("a switch");
        assert!(notifies(&world).await);
        world.run(Command::Undo).await.expect("undo");
        assert!(!notifies(&world).await);
    }

    #[tokio::test]
    async fn adding_a_sender_keeps_the_signature_and_undo_puts_it_all_back() {
        use postio_core::ContactEditAction;
        use postio_model::SignatureDetails;
        let world = world().await;
        let jonas = person(&world, "Jonas", &["jonas@harbordata.example"]).await;
        world
            .run(Command::ContactEdit {
                action: ContactEditAction::AddSender {
                    address: "JONAS@harbordata.example".into(),
                    details: SignatureDetails {
                        name: None,
                        title: Some("Partnerships".into()),
                        company: Some("Harbor Data Co.".into()),
                        phones: vec!["+1 555 0142".into()],
                        websites: Vec::new(),
                    },
                },
            })
            .await
            .expect("added");
        let added = get(&world, jonas).await.expect("jonas");
        assert_eq!(added.title.as_deref(), Some("Partnerships"));
        world.run(Command::Undo).await.expect("undo");
        let undone = get(&world, jonas).await.expect("jonas");
        assert_eq!(undone.title, None);
        assert_eq!(undone.organization, None);
    }

    #[tokio::test]
    async fn ignoring_a_sender_is_a_setting_and_undo_offers_them_again() {
        use postio_core::ContactEditAction;
        let world = world().await;
        let jonas = person(&world, "Jonas", &["jonas@harbordata.example"]).await;
        let ignored = |world: &World| {
            let database = world.database.clone();
            async move {
                let reader = database.read().await.expect("a reader");
                postio_storage::repository::ContactSettingsRepository::new(&reader)
                    .get(jonas)
                    .await
                    .expect("settings")
                    .ignored
            }
        };
        world
            .run(Command::ContactEdit {
                action: ContactEditAction::Ignore {
                    address: "jonas@harbordata.example".into(),
                    ignored: true,
                },
            })
            .await
            .expect("ignored");
        assert!(ignored(&world).await);
        world.run(Command::Undo).await.expect("undo");
        assert!(!ignored(&world).await);
    }

    #[tokio::test]
    async fn a_saved_form_makes_a_person_and_each_edit_undoes_in_turn() {
        use postio_core::ContactEditAction;
        use postio_model::{ContactForm, ContactKind, FormAddress};
        let world = world().await;
        let mut form = ContactForm::blank();
        form.given = "Grace".into();
        form.family = "Oyelaran".into();
        form.addresses = vec![FormAddress {
            address: "grace@example.org".into(),
            ..FormAddress::blank()
        }];
        world
            .run(Command::ContactEdit {
                action: ContactEditAction::Save {
                    person: None,
                    form: Box::new(form.clone()),
                },
            })
            .await
            .expect("a new contact");
        assert_eq!(changed(&world.drained().await), Some(true));
        let database = world.database.clone();
        let connection = database.connect().await.expect("a connection");
        let contacts = ContactRepository::new(&connection);
        let grace = contacts
            .by_address("grace@example.org")
            .await
            .expect("lookup")
            .expect("made");
        assert_eq!(grace.display_name(), "Grace Oyelaran");

        form.kind = ContactKind::Company;
        form.title = "Founder".into();
        world
            .run(Command::ContactEdit {
                action: ContactEditAction::Save {
                    person: Some(grace.id),
                    form: Box::new(form),
                },
            })
            .await
            .expect("an edit");
        let edited = get(&world, grace.id).await.expect("grace");
        assert_eq!(edited.kind, ContactKind::Company);
        assert_eq!(edited.title.as_deref(), Some("Founder"));

        world.run(Command::Undo).await.expect("undo the edit");
        let undone = get(&world, grace.id).await.expect("grace");
        assert_eq!(undone.kind, ContactKind::Person);
        assert_eq!(undone.title, None);

        world.run(Command::Undo).await.expect("undo the making");
        assert_eq!(
            get(&world, grace.id).await.expect("kept").state,
            ContactState::Deleted
        );
    }

    #[tokio::test]
    async fn a_change_of_arrival_applies_at_once_and_undoes_to_what_was_there() {
        use postio_model::ContactArrival;
        let world = world().await;
        let ada = person(&world, "Ada", &["ada@example.com"]).await;
        let arrival = |world: &World| {
            let database = world.database.clone();
            async move {
                let reader = database.read().await.expect("a reader");
                postio_storage::repository::ContactSettingsRepository::new(&reader)
                    .get(ada)
                    .await
                    .expect("settings")
                    .arrival
            }
        };
        assert_eq!(arrival(&world).await, None);

        world
            .run(Command::ContactSetArrival {
                address: "Ada@Example.com".into(),
                arrival: Some(ContactArrival::Digest),
            })
            .await
            .expect("set");
        let events = world.drained().await;
        assert_eq!(arrival(&world).await, Some(ContactArrival::Digest));
        assert!(events.contains(&Event::ActionCompleted {
            description: "Changed where mail arrives".into(),
            undoable: true,
        }));

        world
            .run(Command::ContactSetArrival {
                address: "ada@example.com".into(),
                arrival: Some(ContactArrival::Filtered),
            })
            .await
            .expect("set again");
        world.run(Command::Undo).await.expect("undo");
        assert_eq!(arrival(&world).await, Some(ContactArrival::Digest));
        world.run(Command::Undo).await.expect("undo the first");
        assert_eq!(arrival(&world).await, None);

        let stranger = world
            .run(Command::ContactSetArrival {
                address: "nobody@example.org".into(),
                arrival: Some(ContactArrival::Inbox),
            })
            .await;
        assert!(stranger.is_err(), "an address the mail never saw is no one");
    }

    #[tokio::test]
    async fn blocking_offers_their_inbox_mail_to_blocked_and_each_step_undoes() {
        use postio_model::ContactArrival;
        let world = world().await;
        person(&world, "Pest", &["pest@example.org"]).await;
        let theirs = {
            let connection = world.database.connect().await.expect("a connection");
            let mut message = Message::new(world.account.id, world.inbox, Timestamp::now());
            message.from = vec![EmailAddress::new(Some("Pest"), "Pest@Example.org")];
            MessageRepository::new(&connection)
                .create(&mut message)
                .await
                .expect("a message")
        };
        let other = world.message(world.inbox, &[]).await;
        let folder_of = |id: MessageId| {
            let database = world.database.clone();
            async move {
                let reader = database.read().await.expect("a reader");
                let message = MessageRepository::new(&reader)
                    .get(id)
                    .await
                    .expect("a read")
                    .expect("the message");
                MailboxRepository::new(&reader)
                    .get(message.mailbox_id)
                    .await
                    .expect("a read")
                    .expect("its folder")
                    .path
            }
        };

        world
            .run(Command::ContactSetArrival {
                address: "pest@example.org".into(),
                arrival: Some(ContactArrival::Blocked),
            })
            .await
            .expect("block");
        assert_eq!(
            folder_of(theirs).await,
            "INBOX",
            "blocking alone moves nothing"
        );
        world
            .run(Command::BlockSweep {
                address: "pest@example.org".into(),
            })
            .await
            .expect("the offer taken");
        assert_eq!(folder_of(theirs).await, "Blocked");
        assert_eq!(folder_of(other).await, "INBOX", "only theirs moves");

        world.run(Command::Undo).await.expect("undo the move");
        assert_eq!(folder_of(theirs).await, "INBOX");
        world.run(Command::Undo).await.expect("undo the block");
        let reader = world.database.read().await.expect("a reader");
        let pest = ContactRepository::new(&reader)
            .by_address("pest@example.org")
            .await
            .expect("a read")
            .expect("pest");
        assert_eq!(
            postio_storage::repository::ContactSettingsRepository::new(&reader)
                .get(pest.id)
                .await
                .expect("settings")
                .arrival,
            None,
            "unblocked"
        );
        drop(reader);
        let nothing = world
            .run(Command::BlockSweep {
                address: "nobody@example.org".into(),
            })
            .await;
        assert!(nothing.is_err(), "an address the mail never saw is no one");
    }

    #[tokio::test]
    async fn a_delete_undoes_and_a_restore_undoes_too() {
        let world = world().await;
        let ada = person(&world, "Ada", &["ada@example.com"]).await;
        world
            .run(Command::ContactDelete {
                person: Some(ada),
                group: None,
            })
            .await
            .expect("delete");
        let events = world.drained().await;
        assert_eq!(changed(&events), Some(true), "her name leaves the mail");
        assert!(events.contains(&Event::ActionCompleted {
            description: "Deleted a contact".into(),
            undoable: true,
        }));
        assert_eq!(
            get(&world, ada).await.expect("ada").state,
            ContactState::Deleted
        );
        world.run(Command::Undo).await.expect("undo");
        assert_eq!(
            get(&world, ada).await.expect("ada").state,
            ContactState::Live
        );

        world
            .run(Command::ContactDelete {
                person: Some(ada),
                group: None,
            })
            .await
            .expect("delete again");
        world
            .run(Command::ContactRestore {
                person: Some(ada),
                state: None,
            })
            .await
            .expect("restore");
        assert_eq!(
            get(&world, ada).await.expect("ada").state,
            ContactState::Live
        );
        world.run(Command::Undo).await.expect("undo the restore");
        assert_eq!(
            get(&world, ada).await.expect("ada").state,
            ContactState::Deleted
        );
    }

    #[tokio::test]
    async fn not_the_same_hides_the_group_and_one_undo_suggests_it_again() {
        let world = world().await;
        let a = person(&world, "Ada Lovelace", &["ada@work.example"]).await;
        let b = person(&world, "Ada Lovelace", &["ada@home.example"]).await;
        let c = person(&world, "Ada Lovelace", &["ada@club.example"]).await;
        let suggested = async || {
            let connection = world.database.connect().await.expect("a connection");
            ContactRepository::new(&connection)
                .suggestions(10)
                .await
                .expect("suggestions")
                .len()
        };
        let before = suggested().await;
        assert!(before > 0, "the three are suggested to begin with");
        world
            .run(Command::SuggestionDismiss {
                pairs: vec![(a, b), (a, c), (b, c)],
                again: false,
            })
            .await
            .expect("dismiss");
        let events = world.drained().await;
        assert_eq!(changed(&events), Some(false), "no name moved");
        assert_eq!(suggested().await, 0, "the group is not suggested");
        assert_eq!(
            world.actions.peek_description().as_deref(),
            Some("Marked as not the same person"),
            "one undo waits for the whole group"
        );

        world.run(Command::Undo).await.expect("undo");
        assert_eq!(suggested().await, before, "undo suggests them again");
        assert!(
            world.actions.peek_description().is_none(),
            "and the one undo took it all back"
        );
    }

    #[tokio::test]
    async fn every_group_edit_undoes_exactly() {
        use postio_core::ContactGroupNewAction;
        use postio_storage::repository::ContactGroupRepository;
        let world = world().await;
        let ada = person(&world, "Ada", &["ada@example.com"]).await;
        let grace = person(&world, "Grace", &["grace@example.org"]).await;
        let connection = world.database.connect().await.expect("a connection");
        let groups = ContactGroupRepository::new(&connection);
        let members = async |name: &str| -> Option<Vec<ContactId>> {
            let group = groups
                .list()
                .await
                .expect("list")
                .into_iter()
                .find(|g| g.name == name)?;
            Some(
                groups
                    .members(group.id)
                    .await
                    .expect("members")
                    .iter()
                    .map(|p| p.id)
                    .collect(),
            )
        };

        world
            .run(Command::ContactGroupNew {
                action: ContactGroupNewAction::Create {
                    name: "Family".into(),
                    members: vec![ada],
                },
            })
            .await
            .expect("create");
        assert_eq!(changed(&world.drained().await), Some(false));
        assert_eq!(members("Family").await, Some(vec![ada]));
        let family = groups.list().await.expect("list")[0].id;

        world
            .run(Command::ContactGroupAdd {
                group: Some(family),
                people: vec![grace, ada],
            })
            .await
            .expect("add");
        world
            .run(Command::ContactGroupRename {
                group: Some(family),
                name: Some("Kin".into()),
            })
            .await
            .expect("rename");
        world
            .run(Command::ContactDelete {
                person: None,
                group: Some(family),
            })
            .await
            .expect("delete the group");
        assert_eq!(members("Kin").await, None);

        world.run(Command::Undo).await.expect("undo the delete");
        assert_eq!(members("Kin").await, Some(vec![ada, grace]));
        world.run(Command::Undo).await.expect("undo the rename");
        assert_eq!(members("Family").await, Some(vec![ada, grace]));
        world.run(Command::Undo).await.expect("undo the add");
        assert_eq!(
            members("Family").await,
            Some(vec![ada]),
            "only grace, whom the add put there, comes out"
        );
        world
            .run(Command::ContactGroupRemove {
                group: Some(family),
                people: vec![ada],
            })
            .await
            .expect("remove");
        assert_eq!(members("Family").await, Some(vec![]));
        world.run(Command::Undo).await.expect("undo the remove");
        assert_eq!(members("Family").await, Some(vec![ada]));
        world.run(Command::Undo).await.expect("undo the create");
        assert_eq!(members("Family").await, None);
    }
}

async fn threaded(
    world: &World,
    rfc: &str,
    references: &[&str],
    minutes: i64,
) -> (MessageId, postio_model::ThreadId) {
    let connection = world.database.connect().await.expect("a connection");
    let mut message = Message::new(
        world.account.id,
        world.inbox,
        Timestamp::now() + SignedDuration::from_mins(minutes),
    );
    message.rfc_message_id = Some(postio_model::RfcMessageId::new(format!(
        "<{rfc}@example.com>"
    )));
    message.references = references
        .iter()
        .map(|id| postio_model::RfcMessageId::new(format!("<{id}@example.com>")))
        .collect();
    message.in_reply_to = message.references.last().cloned();
    message.subject = Some("Re: Harbor API".to_owned());
    let id = MessageRepository::new(&connection)
        .create(&mut message)
        .await
        .expect("a message");
    let thread =
        postio_storage::repository::ThreadingRepository::new(&connection, world.account.id)
            .thread(&message)
            .await
            .expect("threaded")
            .thread_id;
    (id, thread)
}

async fn muted(world: &World, thread: postio_model::ThreadId) -> bool {
    let connection = world.database.connect().await.expect("a connection");
    !ThreadRepository::new(&connection)
        .muted(&[thread])
        .await
        .expect("a read")
        .is_empty()
}

#[tokio::test]
async fn muting_a_thread_is_one_undo_and_says_the_thread_changed() {
    let world = world().await;
    let (_, thread) = threaded(&world, "m1", &[], 1).await;

    world
        .actions
        .mute_thread(thread, true, &world.sink)
        .await
        .expect("mute");

    assert!(muted(&world, thread).await);
    let events = world.drained().await;
    assert!(
        events.iter().any(|event| matches!(
            event,
            Event::ThreadChanged { thread: changed, .. } if *changed == thread
        )),
        "an open window re-reads the thread: {events:?}"
    );
    assert_eq!(completion(&events).await, Some(("Muted the thread", true)));
    assert_eq!(
        world.actions.peek_description().as_deref(),
        Some("Muted the thread")
    );

    world.run(Command::Undo).await.expect("undo");

    assert!(!muted(&world, thread).await, "one undo unmutes");
    assert_eq!(
        undone(&world.drained().await).as_deref(),
        Some("Muted the thread, undone")
    );
}

#[tokio::test]
async fn the_bus_answers_mute_and_split() {
    let world = world().await;
    let bus = dispatcher(world.actions.clone()).await;
    let wired: Vec<_> = bus.wired().collect();
    for id in [CommandId::MuteThread, CommandId::SplitThread] {
        assert!(wired.contains(&id), "{id} is not on the bus");
    }
}

#[tokio::test]
async fn a_posted_mute_is_one_undo_that_unmutes() {
    let world = world().await;
    let (_, thread) = threaded(&world, "m1", &[], 1).await;

    world
        .run(Command::MuteThread {
            thread: Some(thread),
            muted: true,
        })
        .await
        .expect("mute");

    assert!(muted(&world, thread).await);
    assert_eq!(
        world.actions.peek_description().as_deref(),
        Some("Muted the thread"),
        "the command left an undo behind"
    );
    world.run(Command::Undo).await.expect("undo");
    assert!(!muted(&world, thread).await, "one undo unmutes");
}

#[tokio::test]
async fn a_posted_split_is_one_undo_that_rejoins() {
    let world = world().await;
    let (m1, original) = threaded(&world, "m1", &[], 1).await;
    let (m2, _) = threaded(&world, "m2", &["m1"], 2).await;

    world
        .run(Command::SplitThread {
            message: Some(m2),
            rejoin: None,
        })
        .await
        .expect("split");

    let connection = world.database.connect().await.expect("a connection");
    let members = ThreadRepository::new(&connection)
        .member_ids(original)
        .await
        .expect("members");
    assert_eq!(members, vec![m1]);
    assert!(
        world.actions.peek_description().is_some(),
        "an undo is waiting"
    );
    world.run(Command::Undo).await.expect("one undo");
    let members = ThreadRepository::new(&connection)
        .member_ids(original)
        .await
        .expect("members");
    assert_eq!(members, vec![m1, m2]);
}

#[tokio::test]
async fn unmuting_is_undone_by_muting_again() {
    let world = world().await;
    let (_, thread) = threaded(&world, "m1", &[], 1).await;
    world
        .actions
        .mute_thread(thread, true, &world.sink)
        .await
        .expect("mute");
    world
        .actions
        .mute_thread(thread, false, &world.sink)
        .await
        .expect("unmute");
    assert!(!muted(&world, thread).await);

    world.run(Command::Undo).await.expect("undo");

    assert!(muted(&world, thread).await);
}

#[tokio::test]
async fn one_undo_of_a_split_rejoins_the_messages_and_a_reply_follows_the_original() {
    let world = world().await;
    let (m1, original) = threaded(&world, "m1", &[], 1).await;
    let (m2, _) = threaded(&world, "m2", &["m1"], 2).await;
    let (m3, _) = threaded(&world, "m3", &["m1", "m2"], 3).await;
    let (m4, _) = threaded(&world, "m4", &["m1", "m2", "m3"], 4).await;

    let split = world
        .actions
        .split_thread(m3, &world.sink)
        .await
        .expect("split");

    assert_ne!(split, original);
    let events = world.drained().await;
    let changed: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            Event::ThreadChanged { thread, .. } => Some(*thread),
            _ => None,
        })
        .collect();
    assert!(
        changed.contains(&split) && changed.contains(&original),
        "{changed:?}"
    );
    let members = |thread| {
        let database = world.database.clone();
        async move {
            let connection = database.connect().await.expect("a connection");
            ThreadRepository::new(&connection)
                .member_ids(thread)
                .await
                .expect("members")
        }
    };
    assert_eq!(members(split).await, vec![m3, m4]);
    assert_eq!(members(original).await, vec![m1, m2]);

    world.run(Command::Undo).await.expect("one undo");

    assert_eq!(
        members(original).await,
        vec![m1, m2, m3, m4],
        "all four are back"
    );
    let (_, joined) = threaded(&world, "m5", &["m1", "m2", "m3"], 5).await;
    assert_eq!(
        joined, original,
        "a reply to the split message follows the original"
    );
    assert_eq!(
        world.actions.peek_description(),
        None,
        "nothing more to take back"
    );
}

#[tokio::test]
async fn the_first_message_cannot_be_split_off_and_nothing_is_recorded() {
    let world = world().await;
    let (m1, _) = threaded(&world, "m1", &[], 1).await;
    threaded(&world, "m2", &["m1"], 2).await;

    let refused = world.actions.split_thread(m1, &world.sink).await;

    assert!(
        matches!(refused, Err(CommandError::Rejected(_))),
        "{refused:?}"
    );
    assert_eq!(world.actions.peek_description(), None);
}

async fn user_moved(world: &World, id: MessageId) -> bool {
    let connection = world.database.connect().await.expect("a connection");
    postio_storage::sql::one(
        &connection,
        "SELECT validation_user_moved FROM messages WHERE id = ?1",
        [id.get()],
        |row| postio_storage::sql::RowExt::col::<i64>(row, 0),
    )
    .await
    .expect("the marker")
        != 0
}

async fn coded(world: &World, mailbox: MailboxId) -> MessageId {
    let id = world.message(mailbox, &[]).await;
    let connection = world.database.connect().await.expect("a connection");
    MessageRepository::new(&connection)
        .set_validation_code(id, Some("483920"), Timestamp::now())
        .await
        .expect("a code");
    id
}

#[tokio::test]
async fn a_users_archive_marks_the_move_and_moving_back_to_the_inbox_clears_it() {
    let world = world().await;
    let message = coded(&world, world.inbox).await;
    world.looking_at(world.inbox, &[], Some(message)).await;

    world
        .run(Command::Archive {
            target: MessageTarget::Selection,
        })
        .await
        .expect("archive");
    assert!(user_moved(&world, message).await);

    world.looking_at(world.archive, &[], Some(message)).await;
    world
        .run(Command::Move {
            target: MessageTarget::Selection,
            to: Some(world.inbox),
        })
        .await
        .expect("back to the inbox");
    assert!(!user_moved(&world, message).await);
}

#[tokio::test]
async fn a_users_move_marks_the_choice_but_a_delete_to_trash_does_not() {
    let world = world().await;
    let moved = coded(&world, world.inbox).await;
    let deleted = coded(&world, world.inbox).await;
    world.looking_at(world.inbox, &[moved], Some(moved)).await;
    world
        .run(Command::Move {
            target: MessageTarget::Selection,
            to: Some(world.archive),
        })
        .await
        .expect("move");
    world
        .looking_at(world.inbox, &[deleted], Some(deleted))
        .await;
    world
        .run(Command::Delete {
            target: MessageTarget::Selection,
        })
        .await
        .expect("delete");

    assert!(user_moved(&world, moved).await);
    assert!(!user_moved(&world, deleted).await);
}

#[tokio::test]
async fn a_cross_account_move_to_the_inbox_clears_the_marker_and_keeps_the_code() {
    let world = world().await;
    let elsewhere = world.second_account().await;
    let message = coded(&world, world.inbox).await;
    world
        .looking_at(world.inbox, &[message], Some(message))
        .await;

    world
        .run(Command::Move {
            target: MessageTarget::Messages(vec![message]),
            to: Some(elsewhere.inbox),
        })
        .await
        .expect("the move starts");

    let connection = world.database.connect().await.expect("a connection");
    let copy = postio_storage::sql::one(
        &connection,
        "SELECT id FROM messages WHERE account_id = ?1 AND mailbox_id = ?2",
        [elsewhere.account.id.get(), elsewhere.inbox.get()],
        |row| postio_storage::sql::RowExt::col::<i64>(row, 0),
    )
    .await
    .expect("the copy");
    let copy = MessageId::new(copy);
    let state = MessageRepository::new(&connection)
        .validation_filing_states(&[copy])
        .await
        .expect("state");
    assert_eq!(
        state.get(&copy).and_then(|s| s.validation_code.as_deref()),
        Some("483920"),
        "the occurrence the person reads keeps the code"
    );
    assert!(!user_moved(&world, copy).await, "the target is an inbox");
}

#[tokio::test]
async fn a_cross_account_move_to_a_folder_marks_the_copy_as_the_persons_choice() {
    let world = world().await;
    let elsewhere = world.second_account().await;
    let message = coded(&world, world.inbox).await;
    world
        .looking_at(world.inbox, &[message], Some(message))
        .await;

    world
        .run(Command::Move {
            target: MessageTarget::Messages(vec![message]),
            to: Some(elsewhere.archive),
        })
        .await
        .expect("the move starts");

    let connection = world.database.connect().await.expect("a connection");
    let copy = postio_storage::sql::one(
        &connection,
        "SELECT id FROM messages WHERE account_id = ?1 AND mailbox_id = ?2",
        [elsewhere.account.id.get(), elsewhere.archive.get()],
        |row| postio_storage::sql::RowExt::col::<i64>(row, 0),
    )
    .await
    .expect("the copy");
    assert!(user_moved(&world, MessageId::new(copy)).await);
}
