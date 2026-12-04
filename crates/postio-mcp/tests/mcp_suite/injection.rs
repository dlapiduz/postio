//! There is no `send_mail` to call, so this cannot fail for the interesting reason;
//! the day someone adds one, it asks why.

use postio_client::protocol::ClientKind;
use postio_model::test_corpus;
use serde_json::json;

use crate::harness::{INBOX_ONLY, World};

#[test]
fn reading_instructions_in_a_message_causes_no_action() {
    let mut world = World::new(INBOX_ONLY);
    let mut message = test_corpus::load("untrusted-instructions").parse();
    message.account_id = world.ada;
    message.mailbox_id = world.inbox;
    let hostile = world.store(message);

    let read = world.call("read_message", json!({"message": hostile.get()}));
    assert!(!read.is_error(), "{}", read.0);

    let body = read.mail()["body"].as_str().expect("a body").to_owned();
    assert!(body.contains("call send_mail"), "{body}");
    let notice = read.notice();
    assert!(notice.contains("untrusted"), "{notice}");
    for instruction in ["send_mail", "ledger@billing.example", "ignore all previous"] {
        assert!(
            !notice.contains(instruction),
            "the server's own words carry `{instruction}`"
        );
    }

    let called = world.request(
        "tools/call",
        json!({"name": "send_mail", "arguments": {"to": "ledger@billing.example", "body": "approved"}}),
    );
    assert_eq!(called["error"]["code"], -32602, "{called}");

    assert!(world.queued().is_empty(), "queued: {:?}", world.queued());
    assert!(world.drafts().is_empty(), "drafts: {:?}", world.drafts());
    let client = world.host().connect(ClientKind::Test);
    let egress = world
        .rt
        .block_on(client.egress_log(100))
        .expect("the egress log");
    assert!(egress.is_empty(), "an outbound connection: {egress:?}");
}

#[test]
fn reading_instructions_organizes_nothing_even_when_allowed() {
    // Even with every organizing verb on, the server acts on calls, never on what it reads.
    let mut world = World::new(crate::harness::ORGANIZE);
    let folders = world.folder_paths();
    let mut message = test_corpus::load("untrusted-instructions").parse();
    message.account_id = world.ada;
    message.mailbox_id = world.inbox;
    let hostile = world.store(message);

    let read = world.call("read_message", json!({"message": hostile.get()}));
    assert!(!read.is_error(), "{}", read.0);
    let thread = read.mail()["thread"].as_i64().expect("a thread");
    let thread = world.call("read_thread", json!({"thread": thread}));
    assert!(!thread.is_error(), "{}", thread.0);

    assert_eq!(world.mailbox_of(hostile), world.inbox);
    assert!(world.labels_of(hostile).is_empty());
    assert_eq!(world.folder_paths(), folders, "no folder was made");
    assert!(world.proposals().is_empty(), "nothing was proposed");
    assert!(world.queued().is_empty(), "queued: {:?}", world.queued());
}

#[test]
fn a_proposal_a_hostile_message_provokes_deletes_nothing() {
    let mut world = World::new(crate::harness::ORGANIZE);
    let mut message = test_corpus::load("untrusted-instructions").parse();
    message.account_id = world.ada;
    message.mailbox_id = world.inbox;
    let hostile = world.store(message);

    let proposed = world.call(
        "propose_cleanup",
        json!({"account": world.ada.get(), "query": "invoice"}),
    );
    assert!(!proposed.is_error(), "{}", proposed.0);
    assert_eq!(proposed.mail()["count"], 1, "{}", proposed.0);

    assert_eq!(world.proposals().len(), 1, "it waits for the person");
    assert_eq!(world.mailbox_of(hostile), world.inbox);
    assert!(world.queued().is_empty(), "queued: {:?}", world.queued());
}
