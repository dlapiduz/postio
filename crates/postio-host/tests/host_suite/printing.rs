use postio_model::{EmailAddress, Message};
use postio_storage::repository::{MessageRepository, ThreadRepository};
use postio_storage::test_support;

#[tokio::test]
async fn a_message_prints_as_its_whole_conversation_oldest_first_under_its_subject() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("a connection");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let messages = MessageRepository::new(&connection);
    let mut ids = Vec::new();
    for (minutes, sender) in [(30, "ben@example.org"), (10, "cy@example.org")] {
        let mut message = Message::new(
            account.id,
            inbox,
            jiff::Timestamp::now() - jiff::SignedDuration::from_mins(minutes),
        );
        message.subject = Some("Atlas budget".to_owned());
        message.from = vec![EmailAddress::new(Some(sender), sender)];
        ids.push(messages.create(&mut message).await.expect("a message"));
    }
    let threads = ThreadRepository::new(&connection);
    let thread = threads
        .create(&mut postio_model::Thread::new(account.id))
        .await
        .expect("a conversation");
    for id in &ids {
        threads.add_message(thread, *id).await.expect("joined");
    }
    drop(connection);

    let printed = postio_host::printing::messages(&database, ids[1])
        .await
        .expect("a read");
    assert_eq!(printed.subject, "Atlas budget");
    let senders: Vec<&str> = printed
        .messages
        .iter()
        .map(|message| message.address.as_str())
        .collect();
    assert_eq!(
        senders,
        ["ben@example.org", "cy@example.org"],
        "the whole conversation, oldest first"
    );
}
