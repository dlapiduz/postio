use postio_ffi::{Session, SessionOptions};
use postio_model::{Mailbox, MailboxRole, Message};
use postio_storage::repository::{MailboxRepository, MessageRepository};
use postio_storage::test_support;

async fn home_of(database: &postio_storage::Store, message: i64) -> Option<i64> {
    let connection = database.connect().await.expect("a connection");
    MessageRepository::new(&connection)
        .get(postio_model::ids::MessageId::new(message))
        .await
        .expect("a read")
        .map(|message| message.mailbox_id.get())
}

#[tokio::test(flavor = "multi_thread")]
async fn archiving_through_the_boundary_moves_the_message() {
    let database = test_support::memory().await;
    let (inbox, archive, message) = {
        let connection = database.connect().await.expect("a connection");
        let (account, inbox) = test_support::account_with_inbox(&connection).await;
        let mut archive = Mailbox::new(account.id, "Archive", Some('/'));
        archive.role = MailboxRole::Archive;
        MailboxRepository::new(&connection)
            .create(&mut archive)
            .await
            .expect("an Archive folder");
        let mut message = Message::new(account.id, inbox, jiff::Timestamp::now());
        MessageRepository::new(&connection)
            .create(&mut message)
            .await
            .expect("a message");
        (inbox, archive.id.get(), message.id.get())
    };

    let session =
        Session::open(SessionOptions::in_memory_with(database.clone())).expect("a session");
    crate::focus::cursor_on_the_first_row(&session).await;
    session.invoke("archive");

    let deadline =
        std::time::Instant::now() + postio_test_support::scaled(std::time::Duration::from_secs(10));
    let mut home = home_of(&database, message).await;
    while home != Some(archive) && std::time::Instant::now() < deadline {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        home = home_of(&database, message).await;
    }
    assert_eq!(
        home,
        Some(archive),
        "`archive` went through the boundary and the message never left the \
         inbox (mailbox {}) -- the session's commands reach no handler",
        inbox.get()
    );
    session.shutdown();
}

async fn inbox_and_archive_holding_one() -> (postio_storage::Store, i64, i64) {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("a connection");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let mut archive = Mailbox::new(account.id, "Archive", Some('/'));
    archive.role = MailboxRole::Archive;
    MailboxRepository::new(&connection)
        .create(&mut archive)
        .await
        .expect("an Archive folder");
    let mut message = Message::new(account.id, inbox, jiff::Timestamp::now());
    MessageRepository::new(&connection)
        .create(&mut message)
        .await
        .expect("a message");
    drop(connection);
    (database, archive.id.get(), message.id.get())
}

async fn eventually(check: impl AsyncFn() -> bool) -> bool {
    let deadline =
        std::time::Instant::now() + postio_test_support::scaled(std::time::Duration::from_secs(10));
    while std::time::Instant::now() < deadline {
        if check().await {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    false
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_mail_notification_s_archive_button_archives_with_no_list_open() {
    let (database, archive, message) = inbox_and_archive_holding_one().await;
    let session =
        Session::open(SessionOptions::in_memory_with(database.clone())).expect("a session");
    session.new_mail_pressed(postio_ffi::NewMailActionFfi::Archive, vec![message]);
    assert!(
        eventually(async || home_of(&database, message).await == Some(archive)).await,
        "the notification's Archive left the message in the inbox"
    );
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_mail_notification_s_mark_as_read_button_reads_with_no_list_open() {
    let (database, _, message) = inbox_and_archive_holding_one().await;
    let session =
        Session::open(SessionOptions::in_memory_with(database.clone())).expect("a session");
    session.new_mail_pressed(postio_ffi::NewMailActionFfi::MarkRead, vec![message]);
    let read = async || {
        let connection = database.connect().await.expect("a connection");
        MessageRepository::new(&connection)
            .get(postio_model::ids::MessageId::new(message))
            .await
            .expect("a read")
            .is_some_and(|message| message.flags.contains(&postio_model::Flag::Seen))
    };
    assert!(
        eventually(read).await,
        "the notification's Mark as Read left it unread"
    );
    session.shutdown();
}
