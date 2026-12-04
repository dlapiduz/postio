//! What a verb reaches from where the focus is: one table, so no frontend can disagree (spec 013
//! D2).

use crate::hints;
use postio_core::{CommandId, Keymap};
use postio_model::ids::{MessageId, ThreadId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeFocus {
    Row {
        thread: ThreadId,
        latest: MessageId,
        expanded: bool,
    },
    Child {
        thread: ThreadId,
        message: MessageId,
    },
    Window {
        thread: ThreadId,
        message: MessageId,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Thread(ThreadId),
    Message(MessageId),
    /// The verb does not apply here: not offered, and a key does nothing.
    Unavailable,
}

/// A command outside the table is thread-wide; `Unavailable` is only for the two "this message
/// alone" verbs on a row.
pub fn target(focus: ScopeFocus, action: CommandId) -> Scope {
    let (thread, row_message, child_message) = match focus {
        ScopeFocus::Row { thread, latest, .. } => (thread, Some(latest), None),
        ScopeFocus::Child { thread, message } | ScopeFocus::Window { thread, message } => {
            (thread, None, Some(message))
        }
    };
    let here = row_message.or(child_message);
    match action {
        CommandId::Reply | CommandId::ReplyAll | CommandId::Forward | CommandId::Flag => {
            here.map_or(Scope::Unavailable, Scope::Message)
        }
        CommandId::ToggleRead => child_message.map_or(Scope::Thread(thread), Scope::Message),
        CommandId::MoveThisMessage | CommandId::DeleteThisMessage => {
            child_message.map_or(Scope::Unavailable, Scope::Message)
        }
        // `ReplyToLatest` is the row's latest on a row and the thread's latest from a child or the
        // window.
        _ => Scope::Thread(thread),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FooterView {
    pub title: String,
    pub keys: Vec<(String, String)>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FooterAbout<'a> {
    pub subject: &'a str,
    pub count: usize,
    pub index: usize,
    pub sender: &'a str,
}

/// A row standing for one message has no thread: its title is the subject, its keys are plain, and
/// there is no note.
/// Every keycap is the keymap's, so a rebinding shows.
pub fn footer(focus: ScopeFocus, about: &FooterAbout<'_>, keymap: &Keymap) -> FooterView {
    let (title, reply, forward, archive, walk, note) = match focus {
        ScopeFocus::Row { .. } if about.count <= 1 => (
            about.subject.to_owned(),
            "reply",
            "forward",
            "archive",
            Some((CommandId::OpenMessage, "open")),
            None,
        ),
        ScopeFocus::Row { expanded, .. } => (
            format!("{} \u{b7} {} messages", about.subject, about.count),
            "reply to latest",
            "forward latest",
            "archive thread",
            Some(if expanded {
                (CommandId::CollapseThread, "collapse")
            } else {
                (CommandId::ExpandThread, "expand")
            }),
            None,
        ),
        ScopeFocus::Child { .. } | ScopeFocus::Window { .. } => (
            format!(
                "Message {} of {} \u{b7} {}",
                about.index + 1,
                about.count,
                about.sender
            ),
            "reply to this",
            "forward this",
            "archive thread",
            matches!(focus, ScopeFocus::Child { .. })
                .then_some((CommandId::CollapseThread, "collapse")),
            Some(thread_note(keymap)),
        ),
    };
    let mut keys = Vec::new();
    let mut push = |hint: Option<hints::Hint>| {
        keys.extend(hint.map(|hint| (hints::short(&hint.key), hint.label)));
    };
    if !matches!(focus, ScopeFocus::Window { .. }) {
        push(hints::pair(
            keymap,
            CommandId::NextMessage,
            CommandId::PrevMessage,
            "move",
        ));
        let open = if matches!(focus, ScopeFocus::Child { .. }) {
            "open here"
        } else {
            "open"
        };
        push(hints::hint(keymap, CommandId::OpenMessage, open));
    }
    push(hints::hint(keymap, CommandId::Reply, reply));
    push(hints::hint(keymap, CommandId::Forward, forward));
    push(hints::hint(keymap, CommandId::Archive, archive));
    if let Some((command, label)) = walk
        && command != CommandId::OpenMessage
    {
        push(hints::hint(keymap, command, label));
    }
    FooterView { title, keys, note }
}

pub fn lone(subject: &str, keymap: &Keymap) -> FooterView {
    let keys = [
        (CommandId::Reply, "reply"),
        (CommandId::Forward, "forward"),
        (CommandId::Archive, "archive"),
    ]
    .into_iter()
    .filter_map(|(command, label)| hints::hint(keymap, command, label))
    .map(|hint| (hints::short(&hint.key), hint.label))
    .collect();
    FooterView {
        title: subject.to_owned(),
        keys,
        note: None,
    }
}

/// A digest is no message, so no other row's keys may stay up over it (#2203).
pub fn digest_footer(rule: &str, count: usize, keymap: &Keymap) -> FooterView {
    let size = if count == 1 {
        "1 message".to_owned()
    } else {
        format!("{count} messages")
    };
    let keys = [
        hints::pair(
            keymap,
            CommandId::NextMessage,
            CommandId::PrevMessage,
            "move",
        ),
        hints::hint(keymap, CommandId::OpenMessage, "open"),
        hints::hint(keymap, CommandId::Archive, "archive digest"),
    ]
    .into_iter()
    .flatten()
    .map(|hint| (hints::short(&hint.key), hint.label))
    .collect();
    FooterView {
        title: format!("{rule} \u{b7} {size}"),
        keys,
        note: None,
    }
}

pub fn outgoing(subject: &str, verbs: &[CommandId], keymap: &Keymap) -> FooterView {
    FooterView {
        title: subject.to_owned(),
        keys: settle_keys(verbs, keymap).collect(),
        note: None,
    }
}

pub fn unsent_row(
    subject: &str,
    state: Option<postio_model::DraftState>,
    keymap: &Keymap,
) -> Option<FooterView> {
    let verbs = crate::focus_dialog::send_verbs(state)?;
    let open = if crate::focus_dialog::opens_to_read(state) {
        "open"
    } else {
        "edit"
    };
    let settle: Vec<CommandId> = verbs
        .iter()
        .copied()
        .filter(|verb| *verb != CommandId::OpenMessage)
        .collect();
    let keys = [
        hints::pair(
            keymap,
            CommandId::NextMessage,
            CommandId::PrevMessage,
            "move",
        ),
        hints::hint(keymap, CommandId::OpenMessage, open),
    ]
    .into_iter()
    .flatten()
    .map(|hint| (hints::short(&hint.key), hint.label))
    .chain(settle_keys(&settle, keymap))
    .collect();
    Some(FooterView {
        title: subject.to_owned(),
        keys,
        note: None,
    })
}

fn settle_keys<'a>(
    verbs: &'a [CommandId],
    keymap: &'a Keymap,
) -> impl Iterator<Item = (String, String)> + 'a {
    crate::focus_dialog::SEND_TOOLBAR
        .iter()
        .filter(|verb| verbs.contains(&verb.command))
        .filter_map(|verb| hints::hint(keymap, verb.command, &verb.label.to_lowercase()))
        .map(|hint| (hints::short(&hint.key), hint.label))
}

/// Escape goes back to the results, so the footer says so rather than "back to inbox" (#2193).
pub fn over_results(mut view: FooterView, keymap: &Keymap) -> FooterView {
    if let Some(hint) = hints::hint(keymap, CommandId::Back, "back to results") {
        view.keys.push((hints::short(&hint.key), hint.label));
    }
    view
}

fn thread_note(keymap: &Keymap) -> String {
    let keys: Vec<&str> = [
        CommandId::Archive,
        CommandId::Delete,
        CommandId::Snooze,
        CommandId::AddLabel,
        CommandId::Move,
    ]
    .into_iter()
    .filter_map(|command| keymap.binding(command))
    .collect();
    format!("{} act on the thread", keys.join(", "))
}
