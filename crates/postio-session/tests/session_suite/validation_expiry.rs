use postio_model::{MailboxRole, Message, MessageId, Operation};
use postio_storage::repository::{MailboxRepository, MessageRepository, OperationQueueRepository};
use postio_storage::test_support;

fn at(minutes: i64) -> jiff::Timestamp {
    jiff::Timestamp::from_second(1_800_000_000 + minutes * 60).expect("a time")
}

struct World {
    database: postio_storage::Store,
    account: postio_model::AccountId,
    inbox: postio_model::MailboxId,
    trash: postio_model::MailboxId,
}

async fn world() -> World {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let mut trash = test_support::mailbox(&connection, &account, "Trash").await;
    trash.role = MailboxRole::Trash;
    MailboxRepository::new(&connection)
        .update(&trash)
        .await
        .expect("role");
    drop(connection);
    World {
        database,
        account: account.id,
        inbox,
        trash: trash.id,
    }
}

async fn coded(world: &World, received_at: jiff::Timestamp) -> MessageId {
    let connection = world.database.connect().await.expect("checkout");
    let mut message = Message::new(world.account, world.inbox, received_at);
    let messages = MessageRepository::new(&connection);
    let id = messages.create(&mut message).await.expect("a message");
    messages
        .set_validation(id, Some("483920"), received_at)
        .await
        .expect("checked");
    id
}

async fn plain(world: &World, received_at: jiff::Timestamp) -> MessageId {
    let connection = world.database.connect().await.expect("checkout");
    let mut message = Message::new(world.account, world.inbox, received_at);
    MessageRepository::new(&connection)
        .create(&mut message)
        .await
        .expect("ordinary")
}

async fn mailbox_of(world: &World, id: MessageId) -> postio_model::MailboxId {
    let connection = world.database.connect().await.expect("checkout");
    MessageRepository::new(&connection)
        .get(id)
        .await
        .expect("a read")
        .expect("stored")
        .mailbox_id
}

async fn queued(world: &World) -> Vec<Operation> {
    let connection = world.database.connect().await.expect("checkout");
    OperationQueueRepository::new(&connection)
        .pending(world.account, at(0))
        .await
        .expect("the queue")
        .into_iter()
        .map(|queued| queued.operation)
        .collect()
}

#[tokio::test]
async fn a_code_moves_to_trash_at_the_boundary_and_a_delete_is_queued() {
    let world = world().await;
    let due = coded(&world, at(0)).await;
    let ordinary = plain(&world, at(0)).await;

    let before = postio_session::validation_expiry::run(&world.database, at(29))
        .await
        .expect("expiry");
    assert_eq!(before.moved, 0, "not yet thirty minutes");
    assert_eq!(mailbox_of(&world, due).await, world.inbox);

    let report = postio_session::validation_expiry::run(&world.database, at(30))
        .await
        .expect("expiry");

    assert_eq!(report.moved, 1);
    assert_eq!(mailbox_of(&world, due).await, world.trash);
    assert_eq!(mailbox_of(&world, ordinary).await, world.inbox);
    let operations = queued(&world).await;
    assert!(
        operations.iter().any(|operation| matches!(
            operation,
            Operation::Delete { from, trash } if *from == world.inbox && *trash == world.trash
        )),
        "the ordinary delete, not a purge: {operations:?}"
    );
    assert!(
        !operations
            .iter()
            .any(|operation| matches!(operation, Operation::Purge { .. })),
        "never a purge"
    );
}

#[tokio::test]
async fn an_expired_code_is_moved_once_and_the_second_pass_is_idle() {
    let world = world().await;
    let due = coded(&world, at(0)).await;
    let first = postio_session::validation_expiry::run(&world.database, at(31))
        .await
        .expect("expiry");
    assert_eq!(first.moved, 1);
    let second = postio_session::validation_expiry::run(&world.database, at(31))
        .await
        .expect("expiry again");
    assert_eq!(second.moved, 0, "idempotent");
    assert_eq!(mailbox_of(&world, due).await, world.trash);
}

#[tokio::test]
async fn a_code_already_in_trash_is_not_moved_again() {
    let world = world().await;
    let id = coded(&world, at(0)).await;
    let connection = world.database.connect().await.expect("checkout");
    postio_storage::actions::relocate(
        &connection,
        world.account,
        &[(world.inbox, vec![id])].into_iter().collect(),
        world.trash,
        postio_storage::actions::Relocation::Move,
        at(1),
    )
    .await
    .expect("moved by hand");
    drop(connection);

    let report = postio_session::validation_expiry::run(&world.database, at(45))
        .await
        .expect("expiry");

    assert_eq!(report.moved, 0);
}
