use std::collections::BTreeMap;

use postio_model::{AccountId, EmailAddress, Flag, MailboxId, Message, MessageId, ThreadId};
use postio_storage::actions::{Relocation, purge, relocate};
use postio_storage::repository::{
    FocusListQuery, MessageRepository, ThreadListQuery, ThreadRepository,
};
use postio_storage::store::Checkout;
use postio_storage::test_support;
use postio_storage::test_support::counting;

fn at(seconds: i64) -> jiff::Timestamp {
    jiff::Timestamp::from_second(1_780_000_000 + seconds).expect("a time")
}

struct Mail {
    connection: Checkout,
    account: AccountId,
    inbox: MailboxId,
    trash: MailboxId,
    junk: MailboxId,
}

async fn mail(database: &postio_storage::Store) -> Mail {
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let trash = test_support::mailbox(&connection, &account, "Trash")
        .await
        .id;
    let junk = test_support::mailbox(&connection, &account, "Junk")
        .await
        .id;
    Mail {
        connection,
        account: account.id,
        inbox,
        trash,
        junk,
    }
}

impl Mail {
    async fn conversation(&self, size: i64, first: i64) -> (ThreadId, Vec<MessageId>) {
        let senders = vec!["pim"; size as usize];
        self.conversation_from(&senders, first).await
    }

    async fn conversation_from(&self, senders: &[&str], first: i64) -> (ThreadId, Vec<MessageId>) {
        let mut thread = postio_model::Thread::new(self.account);
        thread.subject = Some("tide gate interlock".to_owned());
        let threads = ThreadRepository::new(&self.connection);
        threads.create(&mut thread).await.expect("a thread");
        let mut ids = Vec::new();
        for (index, sender) in senders.iter().enumerate() {
            let sent = at(first + index as i64 * 10);
            let mut message = Message::new(self.account, self.inbox, sent);
            message.subject = Some("Re: Tide gate interlock".to_owned());
            message.from = vec![EmailAddress::new(
                None::<String>,
                format!("{sender}@example.com"),
            )];
            message.flags = [Flag::Seen].into_iter().collect();
            MessageRepository::new(&self.connection)
                .create(&mut message)
                .await
                .expect("a message");
            threads
                .add_message(thread.id, message.id)
                .await
                .expect("threaded");
            ids.push(message.id);
        }
        (thread.id, ids)
    }

    async fn relocate(&self, from: MailboxId, ids: &[MessageId], to: MailboxId, how: Relocation) {
        let by_source: BTreeMap<_, _> = [(from, ids.to_vec())].into_iter().collect();
        relocate(&self.connection, self.account, &by_source, to, how, at(0))
            .await
            .expect("relocated");
    }

    async fn badge_in(&self, folder: MailboxId, thread: ThreadId) -> Option<u32> {
        ThreadRepository::new(&self.connection)
            .page(&ThreadListQuery::in_mailbox(self.account, folder))
            .await
            .expect("a folder page")
            .into_iter()
            .find(|row| row.id == Some(thread))
            .map(|row| row.message_count)
    }

    async fn focus_badge(&self, thread: ThreadId) -> Option<u32> {
        let query = FocusListQuery {
            inboxes: vec![(self.account, self.inbox)],
            limit: 50,
            after: None,
        };
        ThreadRepository::new(&self.connection)
            .focus_page_at(&query, 0)
            .await
            .expect("a Focus page")
            .into_iter()
            .find(|group| group.row.id == Some(thread))
            .map(|group| group.row.message_count)
    }
}

#[tokio::test]
async fn deleting_one_message_of_four_leaves_the_row_saying_three() {
    let database = test_support::memory().await;
    let mail = mail(&database).await;
    let (thread, ids) = mail.conversation(4, 0).await;
    assert_eq!(mail.badge_in(mail.inbox, thread).await, Some(4));

    mail.relocate(mail.inbox, &ids[1..2], mail.trash, Relocation::Trash)
        .await;

    assert_eq!(
        mail.badge_in(mail.inbox, thread).await,
        Some(3),
        "a deleted message no longer counts toward its conversation"
    );
    assert_eq!(
        mail.focus_badge(thread).await,
        Some(3),
        "Focus's row agrees"
    );
}

#[tokio::test]
async fn junk_does_not_count_either() {
    let database = test_support::memory().await;
    let mail = mail(&database).await;
    let (thread, ids) = mail.conversation(4, 0).await;

    mail.relocate(mail.inbox, &ids[..1], mail.junk, Relocation::Move)
        .await;

    assert_eq!(mail.badge_in(mail.inbox, thread).await, Some(3));
}

#[tokio::test]
async fn a_conversation_in_trash_counts_what_trash_holds() {
    let database = test_support::memory().await;
    let mail = mail(&database).await;
    let (thread, ids) = mail.conversation(4, 0).await;

    mail.relocate(mail.inbox, &ids[1..2], mail.trash, Relocation::Trash)
        .await;

    assert_eq!(
        mail.badge_in(mail.trash, thread).await,
        Some(1),
        "Trash's row says what Trash holds, never 0"
    );

    let prepared = || counting::recorded().values().sum::<usize>();
    counting::record();
    mail.badge_in(mail.inbox, thread).await;
    let inbox = prepared();
    counting::record();
    mail.badge_in(mail.trash, thread).await;
    let trash = prepared();
    assert!(inbox > 0, "the counter saw the page");
    assert_eq!(
        trash, inbox,
        "Trash's slice is read inside the page's statements, not beside them"
    );
}

#[tokio::test]
async fn undoing_a_delete_counts_it_again() {
    let database = test_support::memory().await;
    let mail = mail(&database).await;
    let (thread, ids) = mail.conversation(4, 0).await;

    mail.relocate(mail.inbox, &ids[1..2], mail.trash, Relocation::Trash)
        .await;
    mail.relocate(mail.trash, &ids[1..2], mail.inbox, Relocation::Move)
        .await;

    assert_eq!(mail.badge_in(mail.inbox, thread).await, Some(4));
}

#[tokio::test]
async fn emptying_trash_recounts_the_conversation() {
    let database = test_support::memory().await;
    let mail = mail(&database).await;
    let (thread, ids) = mail.conversation(4, 0).await;
    mail.relocate(mail.inbox, &ids[1..2], mail.trash, Relocation::Trash)
        .await;

    purge(
        &mail.connection,
        mail.account,
        mail.trash,
        &ids[1..2],
        at(0),
    )
    .await
    .expect("purged");

    let stored = ThreadRepository::new(&mail.connection)
        .get(thread)
        .await
        .expect("read")
        .expect("the conversation");
    assert_eq!(
        stored.message_count, 3,
        "a purged message is gone everywhere"
    );
    assert_eq!(mail.badge_in(mail.inbox, thread).await, Some(3));
}

#[tokio::test]
async fn a_move_recounts_its_conversations_in_statements_that_do_not_grow() {
    let database = test_support::memory().await;
    let mail = mail(&database).await;
    let mut firsts = Vec::new();
    for index in 0..6 {
        let (_, ids) = mail.conversation(3, index * 1_000).await;
        firsts.push(ids[0]);
    }
    let prepared = || counting::recorded().values().sum::<usize>();

    counting::record();
    mail.relocate(mail.inbox, &firsts[..1], mail.trash, Relocation::Trash)
        .await;
    let one = prepared();
    counting::record();
    mail.relocate(mail.inbox, &firsts[1..], mail.trash, Relocation::Trash)
        .await;
    let five = prepared();

    assert!(one > 0, "the counter saw the move");
    assert_eq!(
        one, five,
        "deleting from five conversations took {five} statements where one took {one}: \
         the recount must be one statement, not one per conversation"
    );
}

#[tokio::test]
async fn a_deleted_senders_name_leaves_the_row() {
    let database = test_support::memory().await;
    let mail = mail(&database).await;
    let (thread, ids) = mail.conversation_from(&["ada", "pim", "ada"], 0).await;

    mail.relocate(mail.inbox, &ids[1..2], mail.trash, Relocation::Trash)
        .await;

    let row = ThreadRepository::new(&mail.connection)
        .page(&ThreadListQuery::in_mailbox(mail.account, mail.inbox))
        .await
        .expect("a folder page")
        .into_iter()
        .find(|row| row.id == Some(thread))
        .expect("the conversation's row");
    let named: Vec<_> = row
        .participants
        .iter()
        .map(|address| address.address.as_str())
        .collect();
    assert_eq!(
        named,
        ["ada@example.com"],
        "Pim's only message went to Trash"
    );
}
