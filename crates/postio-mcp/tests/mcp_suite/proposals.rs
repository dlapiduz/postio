use serde_json::json;

use crate::harness::{COMMON, World};

const INBOX_PROPOSALS: &str = "[mcp.accounts.\"test@example.com\"]\nmailboxes = [\"INBOX\"]\n\
actions = [\"propose_cleanup\"]\n";

const PROPOSALS_OFF: &str = "[mcp.accounts.\"test@example.com\"]\nmailboxes = [\"*\"]\n\
actions = [\"archive\", \"move\", \"label\", \"folders\"]\n";

#[test]
fn a_proposal_counts_shared_folders_only_and_deletes_nothing() {
    let mut world = World::new(INBOX_PROPOSALS);
    let proposed = world.call(
        "propose_cleanup",
        json!({"account": world.ada.get(), "query": COMMON}),
    );
    assert!(!proposed.is_error(), "{}", proposed.0);
    assert_eq!(
        proposed.mail()["count"],
        2,
        "the inbox's two, not the unshared archive's or the other account's: {}",
        proposed.0
    );
    let waiting = world.proposals();
    assert_eq!(waiting.len(), 1, "{waiting:?}");
    assert_eq!(proposed.mail()["proposal"], waiting[0].id.get());
    assert_eq!(waiting[0].proposed, 2);
    assert!(
        proposed.notice().contains("the person"),
        "{}",
        proposed.notice()
    );

    assert_eq!(world.mailbox_of(world.budget), world.inbox);
    assert_eq!(world.mailbox_of(world.html), world.inbox);
    assert!(world.queued().is_empty(), "{:?}", world.queued());
}

#[test]
fn proposing_is_off_until_the_person_names_it() {
    let mut world = World::new(PROPOSALS_OFF);
    let refused = world.call(
        "propose_cleanup",
        json!({"account": world.ada.get(), "query": COMMON}),
    );
    assert!(refused.is_error(), "{}", refused.0);
    assert!(
        refused.notice().contains("\"propose_cleanup\""),
        "{}",
        refused.notice()
    );
    assert!(world.proposals().is_empty());
}

#[test]
fn an_unshared_account_is_refused_like_a_missing_one() {
    let mut world = World::new(INBOX_PROPOSALS);
    for account in [world.other.get(), 999_999] {
        let refused = world.call(
            "propose_cleanup",
            json!({"account": account, "query": COMMON}),
        );
        assert!(refused.is_error(), "{}", refused.0);
        assert_eq!(refused.notice(), "There is no shared account with that id.");
    }
    assert!(world.proposals().is_empty());
}

#[test]
fn the_eleventh_waiting_proposal_is_refused() {
    let mut world = World::new(INBOX_PROPOSALS);
    for n in 0..10 {
        let proposed = world.call(
            "propose_cleanup",
            json!({"account": world.ada.get(), "query": format!("from:n{n}@example.com")}),
        );
        assert!(!proposed.is_error(), "proposal {n}: {}", proposed.0);
    }
    let eleventh = world.call(
        "propose_cleanup",
        json!({"account": world.ada.get(), "query": COMMON}),
    );
    assert!(eleventh.is_error(), "{}", eleventh.0);
    assert!(eleventh.notice().contains("ten"), "{}", eleventh.notice());
    assert_eq!(world.proposals().len(), 10);
}

#[test]
fn the_log_holds_the_proposal_and_its_count_never_the_query() {
    let mut world = World::new(INBOX_PROPOSALS);
    let proposed = world.call(
        "propose_cleanup",
        json!({"account": world.ada.get(), "query": COMMON}),
    );
    assert!(!proposed.is_error(), "{}", proposed.0);
    let text = std::fs::read_to_string(&world.audit).expect("the log");
    assert!(!text.contains(COMMON), "{text}");
    let lines = world.audit_lines();
    assert_eq!(lines[0]["tool"], "propose_cleanup");
    assert_eq!(
        lines[0]["proposals"],
        json!([world.proposals()[0].id.get()])
    );
    assert_eq!(lines[0]["count"], 2, "{text}");
}

#[test]
fn the_tool_says_the_person_decides() {
    let mut world = World::new(INBOX_PROPOSALS);
    let answer = world.request("tools/list", json!({}));
    let tool = answer["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .find(|tool| tool["name"] == "propose_cleanup")
        .expect("listed")
        .clone();
    let description = tool["description"].as_str().expect("a description");
    assert!(description.contains("deletes nothing"), "{description}");
    assert!(description.contains("the person decides"), "{description}");
    assert_eq!(tool["annotations"]["destructiveHint"], false);
}
