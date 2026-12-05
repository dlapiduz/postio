use postio_core::state::Selection;
use postio_core::{Command, CommandId, MessageTarget};
use postio_model::EmailAddress;
use postio_model::ids::{DraftId, MessageId, ThreadId};
use postio_ui::focus_list::FocusRow;
use std::collections::HashMap;

use postio_model::listing::{MessageSummary, ThreadSummary};

use postio_ui::focus_target::*;

#[test]
fn only_a_message_not_yet_sent_refuses_a_reply() {
    use postio_model::DraftState;
    assert!(!refuses_reply(None));
    assert!(!refuses_reply(Some(DraftState::Sent)));
    for state in [
        DraftState::Editing,
        DraftState::Queued,
        DraftState::Sending,
        DraftState::Failed,
        DraftState::Unconfirmed,
    ] {
        assert!(refuses_reply(Some(state)), "{state:?} answered a reply");
    }
}

fn row(id: i64, thread: Option<i64>, copies: &[i64]) -> FocusRow {
    FocusRow::conversation(ThreadSummary {
        id: thread.map(ThreadId::new),
        representative: MessageSummary {
            validation_code: None,
            id: MessageId::new(id),
            thread: thread.map(ThreadId::new),
            from: Some(EmailAddress::new(Some("Ada"), "ada@example.com")),
            subject: Some("Plans".into()),
            preview: None,
            received_at: jiff::Timestamp::now(),
            seen: false,
            flagged: false,
            answered: false,
            send_state: None,
            send_at: None,
            has_attachments: false,
            thread_count: 1,
            to: Vec::new(),
        },
        subject: Some("Plans".into()),
        participants: Vec::new(),
        message_count: 1,
        unread_count: 1,
        flagged: false,
        has_attachments: false,
        last_at: jiff::Timestamp::now(),
        marker: None,
        copies: copies.iter().map(|id| ThreadId::new(*id)).collect(),
        muted: None,
        blocked: false,
    })
}

#[test]
fn with_nothing_picked_a_verb_aims_at_the_cursors_whole_conversation() {
    let folded = row(1, Some(3), &[9]);
    assert_eq!(
        aim(
            &Selection::default(),
            &HashMap::new(),
            Some(&folded),
            CommandId::Archive
        ),
        Aim::Targets(vec![MessageTarget::Threads(vec![
            ThreadId::new(3),
            ThreadId::new(9)
        ])])
    );
    assert_eq!(
        aim(
            &Selection::default(),
            &HashMap::new(),
            Some(&row(2, None, &[])),
            CommandId::Flag
        ),
        Aim::Targets(vec![MessageTarget::Messages(vec![MessageId::new(2)])])
    );
    assert_eq!(
        aim(
            &Selection::default(),
            &HashMap::new(),
            None,
            CommandId::Archive
        ),
        Aim::Targets(Vec::new())
    );
}

#[test]
fn a_message_verb_on_a_collapsed_row_aims_its_latest_message() {
    // Flag follows reply: on a row it is the latest message's. Read/unread and archive stay the
    // thread's.
    let folded = row(1, Some(3), &[9]);
    let aimed = |id| aim(&Selection::default(), &HashMap::new(), Some(&folded), id);
    for id in [CommandId::Flag, CommandId::Reply, CommandId::Forward] {
        assert_eq!(
            aimed(id),
            Aim::Targets(vec![MessageTarget::Messages(vec![MessageId::new(1)])]),
            "{id:?}"
        );
    }
    for id in [CommandId::ToggleRead, CommandId::Archive, CommandId::Delete] {
        assert_eq!(
            aimed(id),
            Aim::Targets(vec![MessageTarget::Threads(vec![
                ThreadId::new(3),
                ThreadId::new(9)
            ])]),
            "{id:?}"
        );
    }
}

#[test]
fn a_selection_aims_by_what_each_picked_row_reaches() {
    let reach = HashMap::from([(MessageId::new(1), vec![ThreadId::new(3)])]);
    let picked = Selection::These(vec![MessageId::new(1), MessageId::new(2)]);
    assert_eq!(
        aim(&picked, &reach, None, CommandId::Flag),
        Aim::Targets(vec![
            MessageTarget::Threads(vec![ThreadId::new(3)]),
            MessageTarget::Messages(vec![MessageId::new(2)]),
        ])
    );
    assert_eq!(
        aim(
            &Selection::Everything {
                except: vec![MessageId::new(4)]
            },
            &reach,
            None,
            CommandId::Archive
        ),
        Aim::Everything {
            except: vec![MessageId::new(4)]
        }
    );
}

#[test]
fn an_open_message_is_the_one_aimed_at_even_when_it_shows_nothing_yet() {
    let cursor = row(5, Some(5), &[]);
    assert_eq!(
        aimed_message(Some(Some(MessageId::new(7))), Some(&cursor)),
        Some(MessageId::new(7))
    );
    assert_eq!(aimed_message(Some(None), Some(&cursor)), None);
    assert_eq!(aimed_message(None, Some(&cursor)), Some(MessageId::new(5)));
}

#[test]
fn like_this_needs_one_row_and_a_model() {
    let cursor = row(5, Some(5), &[]);
    let one = Selection::default();
    assert_eq!(
        like_this_message(&one, true, Some(&cursor)),
        Some(MessageId::new(5))
    );
    assert_eq!(like_this_message(&one, false, Some(&cursor)), None);
    let two = Selection::These(vec![MessageId::new(1), MessageId::new(2)]);
    assert_eq!(like_this_message(&two, true, Some(&cursor)), None);
    assert_eq!(
        like_this_message(
            &Selection::Everything { except: Vec::new() },
            true,
            Some(&cursor)
        ),
        None
    );
}

#[test]
fn senders_are_each_named_once() {
    let rows = aimed_rows(
        &Selection::These(vec![MessageId::new(1), MessageId::new(2)]),
        None,
        vec![
            row(1, Some(1), &[]),
            row(2, Some(2), &[]),
            row(3, Some(3), &[]),
        ],
    );
    assert_eq!(rows.len(), 2);
    assert_eq!(senders(&rows).len(), 1);
    let cursor = row(9, Some(9), &[]);
    assert_eq!(
        aimed_rows(&Selection::default(), Some(cursor.clone()), Vec::new()),
        vec![cursor]
    );
}

#[test]
fn a_picker_names_its_target() {
    let cursor = row(1, Some(1), &[]);
    assert_eq!(
        picker_target(&Selection::default(), Some(&cursor)),
        "Ada \u{b7} Plans"
    );
    assert_eq!(
        picker_target(
            &Selection::These(vec![MessageId::new(1), MessageId::new(2)]),
            Some(&cursor)
        ),
        "2 threads"
    );
    assert_eq!(
        picker_target(&Selection::Everything { except: Vec::new() }, None),
        "Every thread"
    );
    assert_eq!(picker_target(&Selection::default(), None), "");
}

#[test]
fn the_list_verbs_the_host_answers_are_a_table() {
    assert_eq!(
        dispatch(CommandId::Archive),
        Some(Dispatch::OnMail(Command::default_for(CommandId::Archive)))
    );
    assert_eq!(
        dispatch(CommandId::Undo),
        Some(Dispatch::Plain(Command::Undo))
    );
    assert_eq!(dispatch(CommandId::OpenMessage), None);
    assert_eq!(
        settle_command(CommandId::RetrySend, Some(DraftId::new(4))),
        Command::RetrySend {
            draft: Some(DraftId::new(4))
        }
    );
}

#[test]
fn the_sentences_read_as_the_window_says_them() {
    assert_eq!(no_saved_search(1), "No saved search 2 is pinned");
    assert_eq!(
        reading_placement(true, false),
        "Messages open beside the list once the window is wider"
    );
    assert_eq!(
        rule_removed("News", 1),
        "Removed \u{201c}News\u{201d} \u{b7} 1 message back in the inbox"
    );
}
