use postio_model::{MailboxId, Operation};
use serde_json::json;

use crate::harness::{ORGANIZE, World};

const SOME_FOLDERS: &str = "[mcp.accounts.\"test@example.com\"]\n\
mailboxes = [\"INBOX\", \"Projects\", \"Projects/Clients\", \"Receipts\"]\n\
actions = [\"move\", \"folders\"]\n";

const FOLDERS_OFF: &str = "[mcp.accounts.\"test@example.com\"]\nmailboxes = [\"*\"]\n\
actions = [\"archive\", \"move\", \"label\"]\n";

#[test]
fn a_new_folder_answers_its_id_and_a_move_into_it_works_at_once() {
    let mut world = World::new(ORGANIZE);
    let created = world.call(
        "create_folder",
        json!({"account": world.ada.get(), "name": "Receipts"}),
    );
    assert!(!created.is_error(), "{}", created.0);
    let folder = MailboxId::new(created.mail()["mailbox"].as_i64().expect("the folder's id"));
    assert_eq!(created.mail()["path"], "Receipts");
    assert!(
        world
            .queued()
            .contains(&Operation::CreateMailbox { mailbox: folder }),
        "the server learns of it the way it learns of the person's own: {:?}",
        world.queued()
    );

    let moved = world.call(
        "move_messages",
        json!({"messages": [world.budget.get()], "mailbox": folder.get()}),
    );
    assert!(!moved.is_error(), "{}", moved.0);
    assert_eq!(world.mailbox_of(world.budget), folder);
}

#[test]
fn a_folder_goes_under_the_shared_parent_it_names() {
    let mut world = World::new(SOME_FOLDERS);
    let created = world.call(
        "create_folder",
        json!({"account": world.ada.get(), "name": "Clients", "parent": world.projects.get()}),
    );
    assert!(!created.is_error(), "{}", created.0);
    assert_eq!(created.mail()["path"], "Projects/Clients");
    assert!(
        world
            .folder_paths()
            .contains(&"Projects/Clients".to_owned())
    );
}

#[test]
fn a_folder_that_would_not_be_shared_is_refused_like_a_missing_one() {
    let mut world = World::new(SOME_FOLDERS);
    let before = world.folder_paths();
    let calls = [
        json!({"account": world.ada.get(), "name": "Unshared"}),
        json!({"account": world.ada.get(), "name": "Clients", "parent": world.archive.get()}),
        json!({"account": world.ada.get(), "name": "Clients", "parent": 999_999}),
        json!({"account": world.other.get(), "name": "Receipts"}),
    ];
    let mut notices = Vec::new();
    for arguments in calls {
        let refused = world.call("create_folder", arguments.clone());
        assert!(refused.is_error(), "{arguments}: {}", refused.0);
        notices.push(refused.notice());
    }
    assert!(
        notices[..3]
            .iter()
            .all(|notice| *notice == "There is no shared folder with that id."),
        "an unshared path, an unshared parent and a missing one read the same: {notices:?}"
    );
    assert_eq!(world.folder_paths(), before);
    assert!(world.queued().is_empty(), "{:?}", world.queued());
}

#[test]
fn role_names_and_folders_under_the_trash_or_junk_are_refused() {
    let mut world = World::new(ORGANIZE);
    let before = world.folder_paths();
    let calls = [
        json!({"account": world.ada.get(), "name": "Trash"}),
        json!({"account": world.ada.get(), "name": "inbox"}),
        json!({"account": world.ada.get(), "name": "Sent", "parent": world.projects.get()}),
        json!({"account": world.ada.get(), "name": "Old", "parent": world.trash.get()}),
        json!({"account": world.ada.get(), "name": "Old", "parent": world.junk.get()}),
        json!({"account": world.ada.get(), "name": "  "}),
    ];
    for arguments in calls {
        let refused = world.call("create_folder", arguments.clone());
        assert!(refused.is_error(), "{arguments}: {}", refused.0);
    }
    assert_eq!(world.folder_paths(), before);
    assert!(world.queued().is_empty(), "{:?}", world.queued());
}

#[test]
fn creating_folders_is_off_until_the_person_names_it() {
    let mut world = World::new(FOLDERS_OFF);
    let refused = world.call(
        "create_folder",
        json!({"account": world.ada.get(), "name": "Receipts"}),
    );
    assert!(refused.is_error(), "{}", refused.0);
    assert!(
        refused.notice().contains("\"folders\""),
        "{}",
        refused.notice()
    );
    assert!(world.queued().is_empty(), "{:?}", world.queued());
}
