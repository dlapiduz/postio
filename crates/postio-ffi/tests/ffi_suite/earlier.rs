use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use postio_ffi::{Session, SessionOptions, UiEvent};
use postio_model::MessageId;
use postio_storage::repository::MessageRepository;

use crate::focus::heard;

const HARBOR: &[&str] = &["harbor", "design", "api", "review"];

async fn about_harbor(database: &postio_storage::Store) -> Vec<MessageId> {
    let connection = database.connect().await.expect("a connection");
    let messages = MessageRepository::new(&connection);
    let mut found = Vec::new();
    for id in 1..=200_i64 {
        let id = MessageId::new(id);
        let Some(message) = messages.get(id).await.expect("a read") else {
            continue;
        };
        let subject = message.subject.unwrap_or_default().to_lowercase();
        if HARBOR.iter().any(|word| subject.contains(word)) {
            found.push(id);
        }
    }
    found
}

async fn flagged(database: &postio_storage::Store) -> BTreeSet<i64> {
    let connection = database.connect().await.expect("a connection");
    let messages = MessageRepository::new(&connection);
    let mut flagged = BTreeSet::new();
    for id in 1..=200_i64 {
        let message = messages.get(MessageId::new(id)).await.expect("a read");
        if message.is_some_and(|message| message.flags.contains(&postio_model::Flag::Flagged)) {
            flagged.insert(id);
        }
    }
    flagged
}

async fn demo(config: String, embedded: bool) -> (Arc<Session>, postio_storage::Store) {
    let (database, _) = postio_demo::seeded(postio_demo::Seed::Small).await;
    if embedded {
        postio_demo::embed_demo(&database).await;
    }
    let session = Session::open(
        SessionOptions::in_memory_with(database.clone()).with_config_for_test(&config),
    )
    .expect("a session");
    (session, database)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_nearest_other_conversations_cross_as_a_heading_and_a_line_each() {
    let (session, database) = demo(postio_demo::earlier_config(), true).await;
    let harbor = about_harbor(&database).await;
    let open = *harbor.first().expect("a message about Harbor");

    let earlier = session
        .earlier_about(open.get())
        .await
        .expect("other conversations about Harbor");

    assert_eq!(earlier.heading, "Earlier about this");
    assert!(!earlier.rows.is_empty() && earlier.rows.len() <= 5);
    for row in &earlier.rows {
        assert_ne!(row.message, open.get(), "never the message that is open");
        let said = row.line.to_lowercase();
        assert!(
            HARBOR.iter().any(|word| said.contains(word)),
            "a line starts with its conversation's subject: {said}"
        );
        assert_eq!(
            row.line.matches(" \u{b7} ").count(),
            2,
            "subject, sender and when: {}",
            row.line
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_crosses_when_meaning_is_switched_off() {
    let (session, database) = demo(postio_demo::config(), true).await;
    let open = *about_harbor(&database).await.first().expect("a message");

    assert_eq!(session.earlier_about(open.get()).await, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_row_opens_its_conversation_and_a_verb_is_then_about_it() {
    let (session, database) = demo(postio_demo::earlier_config(), true).await;
    session.open_focus(postio_ffi::FocusScopeFfi::Inbox);
    assert!(
        heard(&session, 10, |event| matches!(
            event,
            UiEvent::FocusListChanged { .. }
        ))
        .await,
        "the inbox changes over"
    );
    let open = *about_harbor(&database).await.first().expect("a message");
    let row = session
        .earlier_about(open.get())
        .await
        .expect("other conversations")
        .rows
        .remove(0);

    session.focus_open_link(row.link.clone());

    let mut opened = None;
    assert!(
        heard(&session, 15, |event| match event {
            UiEvent::FocusOpenMessage { message, .. } => {
                opened = Some(*message);
                true
            }
            _ => false,
        })
        .await,
        "the row's conversation opens"
    );
    assert_eq!(opened, Some(row.message));
    session.focus_surface_opened(postio_ffi::SurfaceKindFfi::Message);

    let before = flagged(&database).await;
    session.invoke("flag");

    let deadline = postio_test_support::scaled(Duration::from_secs(15));
    let changed = tokio::time::timeout(deadline, async {
        loop {
            let now = flagged(&database).await;
            if now != before {
                break now;
            }
            let _ = session.next_event().await;
        }
    })
    .await
    .expect("the verb changes a flag");
    let touched: Vec<_> = changed.symmetric_difference(&before).copied().collect();
    assert_eq!(
        touched,
        [row.message],
        "the verb is about the conversation the row opened, not the list's cursor"
    );
}
