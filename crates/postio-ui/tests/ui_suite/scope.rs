use postio_core::{CommandId, Keymap};
use postio_model::ids::{MessageId, ThreadId};

use postio_ui::scope::*;

const T: ThreadId = ThreadId::new(7);
const LATEST: MessageId = MessageId::new(60);
const THIS: MessageId = MessageId::new(40);

fn row() -> ScopeFocus {
    ScopeFocus::Row {
        thread: T,
        latest: LATEST,
        expanded: false,
    }
}

fn child() -> ScopeFocus {
    ScopeFocus::Child {
        thread: T,
        message: THIS,
    }
}

fn window() -> ScopeFocus {
    ScopeFocus::Window {
        thread: T,
        message: THIS,
    }
}

const MESSAGE_SCOPED: [CommandId; 4] = [
    CommandId::Reply,
    CommandId::ReplyAll,
    CommandId::Forward,
    CommandId::Flag,
];
const THREAD_SCOPED: [CommandId; 6] = [
    CommandId::Archive,
    CommandId::Snooze,
    CommandId::AddLabel,
    CommandId::Move,
    CommandId::RemindIfNoReply,
    CommandId::Delete,
];

#[test]
fn an_expanded_row_offers_collapse_and_a_collapsed_one_expand() {
    let about = FooterAbout {
        subject: "Harbor",
        count: 6,
        index: 0,
        sender: "",
    };
    let keymap = Keymap::defaults();
    let keys = |expanded| {
        let focus = ScopeFocus::Row {
            thread: T,
            latest: LATEST,
            expanded,
        };
        footer(focus, &about, keymap)
            .keys
            .into_iter()
            .map(|(_, label)| label)
            .collect::<Vec<_>>()
    };
    assert!(
        keys(false).contains(&"expand".to_owned()),
        "{:?}",
        keys(false)
    );
    assert!(!keys(false).contains(&"collapse".to_owned()));
    assert!(
        keys(true).contains(&"collapse".to_owned()),
        "{:?}",
        keys(true)
    );
    assert!(!keys(true).contains(&"expand".to_owned()));
}

#[test]
fn on_a_row_reply_reply_all_forward_and_flag_go_to_the_latest_message() {
    for id in MESSAGE_SCOPED {
        assert_eq!(target(row(), id), Scope::Message(LATEST), "{id:?}");
    }
}

#[test]
fn on_a_child_or_in_the_window_they_go_to_this_message() {
    for id in MESSAGE_SCOPED {
        assert_eq!(target(child(), id), Scope::Message(THIS), "{id:?}");
        assert_eq!(target(window(), id), Scope::Message(THIS), "{id:?}");
    }
}

#[test]
fn archive_snooze_label_move_remind_and_delete_go_to_the_thread_everywhere() {
    for focus in [row(), child(), window()] {
        for id in THREAD_SCOPED {
            assert_eq!(target(focus, id), Scope::Thread(T), "{focus:?} {id:?}");
        }
    }
}

#[test]
fn read_and_unread_is_the_threads_on_a_row_and_the_messages_below_it() {
    assert_eq!(target(row(), CommandId::ToggleRead), Scope::Thread(T));
    assert_eq!(target(child(), CommandId::ToggleRead), Scope::Message(THIS));
    assert_eq!(
        target(window(), CommandId::ToggleRead),
        Scope::Message(THIS)
    );
}

#[test]
fn move_or_delete_only_this_is_the_message_below_a_row_and_not_offered_on_one() {
    for id in [CommandId::MoveThisMessage, CommandId::DeleteThisMessage] {
        assert_eq!(target(row(), id), Scope::Unavailable, "{id:?}");
        assert_eq!(target(child(), id), Scope::Message(THIS), "{id:?}");
        assert_eq!(target(window(), id), Scope::Message(THIS), "{id:?}");
    }
}

#[test]
fn a_verb_the_table_does_not_name_stays_thread_wide() {
    for focus in [row(), child(), window()] {
        for id in [CommandId::Archive, CommandId::Unsnooze] {
            assert_eq!(target(focus, id), Scope::Thread(T), "{focus:?} {id:?}");
        }
    }
}

fn about(count: usize, index: usize) -> FooterAbout<'static> {
    FooterAbout {
        subject: "Harbor API draft v3",
        count,
        index,
        sender: "Ben Adeyemi",
    }
}

fn labels(view: &FooterView) -> Vec<&str> {
    view.keys.iter().map(|(_, label)| label.as_str()).collect()
}

#[test]
fn the_footer_names_the_thread_on_a_row_and_what_its_keys_reach() {
    let view = footer(row(), &about(6, 5), Keymap::defaults());
    assert_eq!(view.title, "Harbor API draft v3 \u{b7} 6 messages");
    let said = labels(&view);
    for want in [
        "reply to latest",
        "forward latest",
        "archive thread",
        "expand",
    ] {
        assert!(said.contains(&want), "{want} in {said:?}");
    }
    assert_eq!(view.note, None);
}

#[test]
fn the_footer_places_the_message_below_a_row_and_says_what_acts_on_what() {
    for focus in [child(), window()] {
        let view = footer(focus, &about(6, 3), Keymap::defaults());
        assert_eq!(view.title, "Message 4 of 6 \u{b7} Ben Adeyemi");
        let said = labels(&view);
        for want in ["reply to this", "forward this", "archive thread"] {
            assert!(said.contains(&want), "{want} in {said:?}");
        }
        let note = view.note.expect("a note below a row");
        assert!(note.ends_with(" act on the thread"), "{note}");
        assert!(
            note.chars().count() <= 36,
            "the note shares a line with six keys and must fit beside them: {note}"
        );
    }
}

#[test]
fn the_note_names_every_verb_that_takes_the_thread_from_a_message() {
    let keymap = Keymap::defaults();
    let note = footer(window(), &about(6, 3), keymap)
        .note
        .expect("a note below a row");
    for verb in [CommandId::Archive, CommandId::Delete, CommandId::Snooze] {
        assert_eq!(target(window(), verb), Scope::Thread(T));
        let key = keymap.binding(verb).expect("bound");
        assert!(
            note.split(" act on")
                .next()
                .is_some_and(|keys| keys.split(", ").any(|said| said == key)),
            "{verb:?}'s {key} missing from {note}"
        );
    }
}

#[test]
fn a_row_of_one_message_has_no_thread_wording() {
    let view = footer(row(), &about(1, 0), Keymap::defaults());
    assert_eq!(view.title, "Harbor API draft v3");
    assert_eq!(view.note, None);
    for said in labels(&view) {
        assert!(
            !["thread", "latest", "this", "expand"]
                .iter()
                .any(|w| said.contains(w)),
            "{said}"
        );
    }
}

#[test]
fn a_digest_row_names_its_digest_and_offers_only_what_acts_on_it() {
    let view = digest_footer("Newsletters", 6, Keymap::defaults());
    assert_eq!(view.title, "Newsletters \u{b7} 6 messages");
    assert_eq!(labels(&view), ["move", "open", "archive digest"]);
    assert_eq!(view.note, None);
    let one = digest_footer("Receipts", 1, Keymap::defaults());
    assert_eq!(one.title, "Receipts \u{b7} 1 message");
}

#[test]
fn a_row_of_unsent_mail_names_only_what_acts_on_it() {
    use postio_model::DraftState;
    let keymap = Keymap::defaults();
    for (state, want) in [
        (DraftState::Editing, &["move", "edit"][..]),
        (DraftState::Queued, &["move", "open", "cancel send"][..]),
        (DraftState::Sending, &["move", "open"][..]),
        (DraftState::Failed, &["move", "open", "retry send"][..]),
        (
            DraftState::Unconfirmed,
            &["move", "open", "retry send", "mark as sent"][..],
        ),
    ] {
        let view = unsent_row("Notes", Some(state), keymap).expect("unsent");
        let labels: Vec<_> = view.keys.iter().map(|(_, label)| label.as_str()).collect();
        assert_eq!(labels, want, "{state:?}");
        assert_eq!(view.title, "Notes");
    }
    assert_eq!(unsent_row("Notes", None, keymap), None, "received");
    assert_eq!(
        unsent_row("Notes", Some(DraftState::Sent), keymap),
        None,
        "the server took it"
    );
}
