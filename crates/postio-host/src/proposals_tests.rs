use postio_client::protocol::ClientKind;
use postio_core::{Command, Event};
use postio_model::proposal::{ProposalRefusal, WAITING_CAP};
use postio_model::{Flag, MailboxRole, MessageId};
use postio_storage::repository::MessageRepository;

use crate::tests::{World, filed_where, folder};

fn sharing_every_folder(world: &World) -> tempfile::TempDir {
    let directory = tempfile::tempdir().expect("a directory");
    let path = directory.path().join("config.toml");
    std::fs::write(
        &path,
        "[mcp.accounts.\"test@example.com\"]\nmailboxes = [\"*\"]\n",
    )
    .expect("written");
    world.host().read_config_at(path);
    world.rt.block_on(async {
        let connection = world.database().connect().await.expect("a connection");
        postio_index::index::ensure_schema(&connection)
            .await
            .expect("the index");
    });
    directory
}

fn mail(
    world: &World,
    mailbox: postio_model::MailboxId,
    from: &str,
    subject: &str,
    flagged: bool,
) -> MessageId {
    world.rt.block_on(async {
        let connection = world.database().connect().await.expect("a connection");
        let mut message =
            postio_model::Message::new(world.account, mailbox, jiff::Timestamp::now());
        message.subject = Some(subject.to_owned());
        message.from = vec![postio_model::EmailAddress::new(None::<&str>, from)];
        if flagged {
            message.flags.insert(Flag::Flagged);
        }
        MessageRepository::new(&connection)
            .create(&mut message)
            .await
            .expect("a message")
    })
}

#[test]
fn an_account_keeps_ten_waiting_and_a_dismissal_makes_room() {
    let world = World::new();
    let (client, events) = world.frontend(ClientKind::Mcp);
    let propose = |query: &str| {
        world
            .rt
            .block_on(client.propose(world.account, query.to_owned()))
            .expect("answered")
    };
    assert_eq!(
        propose("older_than:1y").map(|_| ()),
        Err(ProposalRefusal::NotShared),
        "nothing shared, nothing proposed"
    );

    let _config = sharing_every_folder(&world);
    let mut first = None;
    for n in 0..WAITING_CAP {
        let proposal = propose(&format!("from:n{n}@example.com")).expect("room for it");
        first.get_or_insert(proposal.id);
    }
    world.hear(&events, |event| matches!(event, Event::ProposalsChanged));
    assert_eq!(
        propose("older_than:1y").map(|_| ()),
        Err(ProposalRefusal::Full)
    );

    let first = first.expect("proposed");
    assert_eq!(
        world
            .rt
            .block_on(client.dismiss_proposal(first))
            .expect("answered"),
        Ok(())
    );
    world.drain(&events);
    assert_eq!(
        world
            .rt
            .block_on(client.dismiss_proposal(first))
            .expect("answered"),
        Err(ProposalRefusal::Gone),
        "dismissed once"
    );
    let waiting = world.rt.block_on(client.proposals()).expect("answered");
    assert_eq!(waiting.len(), WAITING_CAP as usize - 1);
    assert!(waiting.iter().all(|proposal| proposal.id != first));
    propose("older_than:1y").expect("the dismissal made room");
    world.hear(&events, |event| matches!(event, Event::ProposalsChanged));
}

#[test]
fn an_accept_deletes_exactly_what_the_review_counted_and_undo_brings_it_back() {
    let world = World::new();
    let _config = sharing_every_folder(&world);
    let inbox = world.inbox();
    let trash = folder(&world, MailboxRole::Trash);
    mail(&world, inbox, "news@shop.example", "Sale one", true);
    mail(&world, inbox, "news@shop.example", "Sale two", false);
    mail(&world, inbox, "tove@example.org", "Lunch?", false);
    mail(&world, trash, "news@shop.example", "Sale gone", false);
    let (client, events) = world.frontend(ClientKind::Focus);

    let proposal = world
        .rt
        .block_on(client.propose(world.account, "from:news@shop.example".to_owned()))
        .expect("answered")
        .expect("proposed");
    assert_eq!(
        proposal.proposed, 2,
        "what is in the trash already is not counted"
    );

    mail(&world, inbox, "news@shop.example", "Sale three", false);
    let review = world
        .rt
        .block_on(client.review_proposal(proposal.id))
        .expect("answered")
        .expect("a review");
    assert_eq!(review.count, 3, "counted as it matches now");
    assert_eq!(review.proposal.proposed, 2, "beside the count proposed");
    assert_eq!(review.senders, vec![("news@shop.example".to_owned(), 3)]);
    assert_eq!(review.samples.len(), 3);
    assert_eq!(review.flagged, 1);
    assert_eq!(review.replied, 0);
    assert_eq!(review.attachments, 0);
    assert!(review.range.is_some());

    assert_eq!(
        world
            .rt
            .block_on(client.accept_proposal(proposal.id, 2))
            .expect("answered"),
        Err(ProposalRefusal::Moved { now: 3 }),
        "a stale expect deletes nothing"
    );
    assert_eq!(
        filed_where(&world, "Sale one").map(|f| f.0),
        Some(MailboxRole::Inbox)
    );

    world
        .rt
        .block_on(client.accept_proposal(proposal.id, 3))
        .expect("answered")
        .expect("accepted");
    let said = world.hear(&events, |event| {
        matches!(
            event,
            Event::ActionCompleted { .. } | Event::CommandRejected { .. }
        )
    });
    assert!(
        matches!(said, Event::ActionCompleted { undoable: true, .. }),
        "{said:?}"
    );
    for subject in ["Sale one", "Sale two", "Sale three"] {
        assert_eq!(
            filed_where(&world, subject).map(|f| f.0),
            Some(MailboxRole::Trash),
            "{subject}"
        );
    }
    assert_eq!(
        filed_where(&world, "Lunch?").map(|f| f.0),
        Some(MailboxRole::Inbox)
    );
    assert!(
        world
            .rt
            .block_on(client.proposals())
            .expect("answered")
            .is_empty(),
        "accepted, no longer waiting"
    );

    world.send(&client, Command::Undo);
    let undone = world.hear(&events, |event| {
        matches!(
            event,
            Event::UndoPerformed { .. } | Event::CommandRejected { .. }
        )
    });
    assert!(matches!(undone, Event::UndoPerformed { .. }), "{undone:?}");
    for subject in ["Sale one", "Sale two", "Sale three"] {
        assert_eq!(
            filed_where(&world, subject).map(|f| f.0),
            Some(MailboxRole::Inbox),
            "{subject}: one undo put it back"
        );
    }
}
