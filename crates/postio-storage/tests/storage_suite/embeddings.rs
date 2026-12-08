use postio_model::{BodyState, Message, MessageId};
use postio_storage::Connection;
use postio_storage::repository::{EmbeddingRepository, Kept, MessageRepository};
use postio_storage::test_support;

fn at(hour: i8) -> jiff::Timestamp {
    jiff::civil::datetime(2026, 12, 5, hour, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .unwrap()
        .timestamp()
}

async fn messages(connection: &Connection, count: i8) -> (postio_model::Account, Vec<MessageId>) {
    let (account, inbox) = test_support::account_with_inbox(connection).await;
    let mut ids = Vec::new();
    for hour in 0..count {
        ids.push(
            MessageRepository::new(connection)
                .create(&mut Message::new(account.id, inbox, at(hour)))
                .await
                .expect("a message"),
        );
    }
    (account, ids)
}

async fn read_all(connection: &Connection, ids: &[MessageId]) {
    for id in ids {
        MessageRepository::new(connection)
            .set_body_state(*id, BodyState::Full)
            .await
            .expect("body");
    }
}

#[tokio::test]
async fn the_nearest_by_meaning_come_first_and_only_the_current_models_count() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (_, ids) = messages(&connection, 4).await;
    let store = EmbeddingRepository::new(&connection);
    store
        .store(ids[0], "m1", &[1.0, 0.0, 0.0])
        .await
        .expect("stored");
    store
        .store(ids[1], "m1", &[0.9, 0.3, 0.0])
        .await
        .expect("stored");
    store
        .store(ids[2], "m1", &[0.0, 0.0, 1.0])
        .await
        .expect("stored");
    store
        .store(ids[3], "other", &[1.0, 0.0, 0.0])
        .await
        .expect("stored");

    let near = store
        .nearest(&[1.0, 0.1, 0.0], "m1", 2)
        .await
        .expect("a scan");
    assert_eq!(near, vec![ids[0], ids[1]]);
    assert_eq!(store.count("m1").await.expect("a count"), 3);
}

#[tokio::test]
async fn a_second_vector_replaces_the_first() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (_, ids) = messages(&connection, 2).await;
    let store = EmbeddingRepository::new(&connection);
    store
        .store(ids[0], "m1", &[1.0, 0.0])
        .await
        .expect("stored");
    store
        .store(ids[1], "m1", &[0.0, 1.0])
        .await
        .expect("stored");
    store
        .store(ids[0], "m1", &[0.0, 1.0])
        .await
        .expect("replaced");

    assert_eq!(store.count("m1").await.expect("a count"), 2);
    let near = store.nearest(&[1.0, 0.0], "m1", 1).await.expect("a scan");
    assert_eq!(near.len(), 1);
}

#[tokio::test]
async fn what_is_still_owed_is_a_read_message_without_a_vector_newest_first() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, ids) = messages(&connection, 4).await;
    let repository = MessageRepository::new(&connection);
    for id in [ids[0], ids[1], ids[2]] {
        repository
            .set_body_state(id, BodyState::Full)
            .await
            .expect("body");
    }
    repository
        .set_deleted_locally(&[ids[2]], true)
        .await
        .expect("deleted");
    let store = EmbeddingRepository::new(&connection);
    store
        .store(ids[0], "m1", &[1.0, 0.0])
        .await
        .expect("stored");

    assert_eq!(
        store.unembedded(account.id, 10).await.expect("a read"),
        vec![ids[1]],
        "ids[0] has a vector, ids[2] is deleted, ids[3] has no body yet"
    );
}

#[tokio::test]
async fn progress_counts_vectors_against_the_messages_of_the_account() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, ids) = messages(&connection, 3).await;
    let store = EmbeddingRepository::new(&connection);
    store.store(ids[0], "m1", &[1.0]).await.expect("stored");

    let progress = store.progress(account.id).await.expect("a count");
    assert_eq!((progress.embedded, progress.total), (1, 3));
}

#[tokio::test]
async fn a_new_model_or_the_switch_off_deletes_the_vectors() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (_, ids) = messages(&connection, 3).await;
    let store = EmbeddingRepository::new(&connection);
    store.store(ids[0], "old", &[1.0]).await.expect("stored");
    store.store(ids[1], "new", &[1.0]).await.expect("stored");
    store.store(ids[2], "new", &[1.0]).await.expect("stored");

    assert!(
        store
            .any_stale(Some(Kept::Model("new")))
            .await
            .expect("asked")
    );
    store
        .delete_stale(Some(Kept::Model("new")))
        .await
        .expect("deleted");
    assert_eq!(store.count("old").await.expect("a count"), 0);
    assert_eq!(store.count("new").await.expect("a count"), 2);
    assert!(
        !store
            .any_stale(Some(Kept::Model("new")))
            .await
            .expect("asked")
    );

    store.delete_stale(None).await.expect("deleted");
    assert_eq!(store.count("new").await.expect("a count"), 0);
}

#[tokio::test]
async fn a_deleted_message_takes_its_vector_with_it() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (_, ids) = messages(&connection, 2).await;
    let store = EmbeddingRepository::new(&connection);
    store.store(ids[0], "m1", &[1.0]).await.expect("stored");
    store.store(ids[1], "m1", &[1.0]).await.expect("stored");

    MessageRepository::new(&connection)
        .delete(&[ids[0]])
        .await
        .expect("deleted");
    assert_eq!(store.count("m1").await.expect("a count"), 1);
}

#[tokio::test]
async fn the_nearest_threads_leave_out_the_messages_own_thread_and_name_each_once() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, ids) = messages(&connection, 5).await;
    let messages = MessageRepository::new(&connection);
    for thread in 1..=3 {
        connection
            .execute(
                "INSERT INTO threads (id, account_id) VALUES (?1, ?2)",
                [thread, account.id.get()],
            )
            .await
            .expect("a thread");
    }
    for (id, thread) in [(0, 1), (1, 1), (2, 2), (3, 2), (4, 3)] {
        messages
            .set_thread(ids[id], Some(postio_model::ThreadId::new(thread)))
            .await
            .expect("assign");
    }
    let store = EmbeddingRepository::new(&connection);
    for (id, vector) in [
        (0, [1.0, 0.0]),
        (1, [1.0, 0.0]),
        (2, [0.9, 0.3]),
        (3, [0.8, 0.5]),
        (4, [0.0, 1.0]),
    ] {
        store.store(ids[id], "m1", &vector).await.expect("stored");
    }

    let near = store.nearest_threads(ids[0], 5).await.expect("a scan");

    assert_eq!(
        near,
        vec![ids[2], ids[4]],
        "one message per other thread, nearest first"
    );
    assert!(
        store
            .nearest_threads(ids[0], 0)
            .await
            .expect("a scan")
            .is_empty()
    );
}

#[tokio::test]
async fn a_message_with_no_vector_has_no_neighbours() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (_, ids) = messages(&connection, 2).await;
    let store = EmbeddingRepository::new(&connection);
    store
        .store(ids[1], "m1", &[1.0, 0.0])
        .await
        .expect("stored");

    assert!(
        store
            .nearest_threads(ids[0], 5)
            .await
            .expect("a scan")
            .is_empty()
    );
}

#[tokio::test]
async fn a_family_keeps_every_language_and_drops_another_major() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (_, ids) = messages(&connection, 3).await;
    let store = EmbeddingRepository::new(&connection);
    store
        .store(ids[0], "macos27-sentence-english", &[1.0])
        .await
        .expect("stored");
    store
        .store(ids[1], "macos27-sentence-french", &[1.0])
        .await
        .expect("stored");
    store
        .store(ids[2], "macos26-sentence-english", &[1.0])
        .await
        .expect("stored");
    let family = Some(Kept::Family("macos27-sentence-"));

    assert!(store.any_stale(family).await.expect("asked"));
    assert_eq!(store.delete_stale(family).await.expect("deleted"), 1);
    assert_eq!(
        store
            .count("macos27-sentence-english")
            .await
            .expect("a count"),
        1
    );
    assert_eq!(
        store
            .count("macos27-sentence-french")
            .await
            .expect("a count"),
        1
    );
    assert!(!store.any_stale(family).await.expect("asked"));
}

#[tokio::test]
async fn a_skipped_message_is_not_owed_again_and_is_never_a_neighbour() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, ids) = messages(&connection, 3).await;
    read_all(&connection, &ids).await;
    let store = EmbeddingRepository::new(&connection);
    let family = Kept::Family("macos27-sentence-");
    store
        .store(ids[0], "macos27-sentence-english", &[1.0, 0.0])
        .await
        .expect("stored");
    store.store_skipped(ids[1], family).await.expect("skipped");

    let owed = store.unembedded(account.id, 10).await.expect("owed");
    assert_eq!(owed, vec![ids[2]], "only the one never asked");
    let near = store
        .nearest(&[1.0, 0.0], "macos27-sentence-english", 10)
        .await
        .expect("a scan");
    assert_eq!(near, vec![ids[0]]);
    assert!(
        store
            .nearest_threads(ids[1], 5)
            .await
            .expect("a scan")
            .is_empty(),
        "a skipped message has no meaning to be near"
    );
    assert!(!store.any_stale(Some(family)).await.expect("asked"));
    let progress = store.progress(account.id).await.expect("a count");
    assert_eq!(progress.embedded, 2, "a skipped message is done, not owed");

    store
        .delete_stale(Some(Kept::Family("macos28-sentence-")))
        .await
        .expect("deleted");
    assert_eq!(
        store.unembedded(account.id, 10).await.expect("owed").len(),
        3,
        "a new major asks again"
    );
}

#[tokio::test]
async fn a_skip_under_one_model_is_kept_with_that_model() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, ids) = messages(&connection, 1).await;
    read_all(&connection, &ids).await;
    let store = EmbeddingRepository::new(&connection);
    store
        .store_skipped(ids[0], Kept::Model("m1"))
        .await
        .expect("skipped");
    assert!(
        !store
            .any_stale(Some(Kept::Model("m1")))
            .await
            .expect("asked")
    );
    assert!(
        store
            .any_stale(Some(Kept::Model("m2")))
            .await
            .expect("asked")
    );
    assert!(
        store
            .unembedded(account.id, 5)
            .await
            .expect("owed")
            .is_empty()
    );
}
