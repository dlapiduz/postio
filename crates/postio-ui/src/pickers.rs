//! What Focus's pickers say: the snooze, remind, label and move popovers anchored to the focused
//! row; the words, times and what a typed date means.
use postio_core::{CommandId, Keymap};

pub const SNOOZE_TITLE: &str = "Snooze until";
pub const REMIND_TITLE: &str = "Remind me if no one replies by";
pub const LABEL_TITLE: &str = "Labels";
pub const MOVE_TITLE: &str = "Move to folder";
pub const NEW_FOLDER_TITLE: &str = "New folder";

pub const DATE_PLACEHOLDER: &str = "Or type a date: \u{201c}tue 9am\u{201d}";

pub fn when_label(at: jiff::ZonedDateTime, now: jiff::ZonedDateTime) -> String {
    if at.date() == now.date() {
        crate::times::time(at.time())
    } else {
        crate::times::day_time(at.datetime())
    }
}

/// `None` for words that are not a date and for a moment already past.
pub fn typed(text: &str, now: jiff::ZonedDateTime) -> Option<jiff::ZonedDateTime> {
    postio_search::date::parse_when(text, now.clone()).filter(|at| *at > now)
}

pub const TYPE_A_DATE: &str = "Tab to type";

pub const NOT_A_DATE: &str = "A day and a time: \u{201c}tue 9am\u{201d}";

pub fn date_hint(text: &str, now: jiff::ZonedDateTime) -> String {
    if text.trim().is_empty() {
        return TYPE_A_DATE.to_owned();
    }
    match typed(text, now.clone()) {
        Some(at) => when_label(at, now),
        None => NOT_A_DATE.to_owned(),
    }
}

pub const EVERY_THREAD: &str = "Every thread";

pub fn target(threads: usize, sender: &str, subject: &str) -> String {
    if threads > 1 {
        format!("{threads} threads")
    } else {
        format!("{sender} \u{b7} {subject}")
    }
}

pub fn snooze_footnote(keymap: &Keymap) -> String {
    let mut said =
        "The message leaves the inbox and comes back at the top at that time.".to_owned();
    if let Some(key) = crate::hints::key(keymap, CommandId::GoToSnoozed) {
        said.push_str(&format!(" Snoozed mail is under {key}."));
    }
    said
}

pub fn remind_footnote(now: jiff::ZonedDateTime) -> String {
    format!(
        "If anyone replies first, the reminder is cancelled. If not, the \
         thread comes back to the top of the inbox marked \u{201c}No reply since \
         {}\u{201d}.",
        now.strftime("%a %-d %b")
    )
}

pub const LABEL_FILTER: &str = "Filter, or type a new label";
pub const MOVE_FILTER: &str = "Filter folders";
pub const NEW_FOLDER_FIELD: &str = "Name the new folder";
pub const APPLIED: &str = "\u{2713} applied";

pub fn create_label(name: &str) -> String {
    format!("Create label \u{201c}{}\u{201d}", name.trim())
}

pub fn create_folder(name: &str) -> String {
    format!("Create folder \u{201c}{}\u{201d}", name.trim())
}

pub fn label_footnote(keymap: &Keymap) -> String {
    let mut said = Vec::new();
    if let Some(key) = crate::hints::key(keymap, CommandId::PickerToggle) {
        said.push(format!("{key} toggles a label"));
    }
    if let Some(key) = crate::hints::key(keymap, CommandId::PickerConfirm) {
        said.push(format!("{key} closes"));
    }
    said.push(
        "typing a name that doesn\u{2019}t exist offers \u{201c}Create label\u{201d}.".to_owned(),
    );
    said.join(" \u{b7} ")
}

pub fn move_footnote(keymap: &Keymap) -> String {
    let mut said = Vec::new();
    match crate::hints::key(keymap, CommandId::PickerConfirm) {
        Some(key) => said.push(format!("{key} moves the message and it leaves the inbox")),
        None => said.push("The message leaves the inbox".to_owned()),
    }
    if let Some(key) = crate::hints::key(keymap, CommandId::Undo) {
        said.push(format!("{key} undoes."));
    }
    said.join(" \u{b7} ")
}

pub fn new_folder_footnote(keymap: &Keymap) -> String {
    let mut said = Vec::new();
    match crate::hints::key(keymap, CommandId::PickerConfirm) {
        Some(key) => said.push(format!("{key} makes the folder")),
        None => said.push("The folder is made in this account".to_owned()),
    }
    if let Some(key) = crate::hints::key(keymap, CommandId::Undo) {
        said.push(format!("{key} undoes."));
    }
    said.join(" \u{b7} ")
}

pub fn filtered<'a>(names: impl IntoIterator<Item = &'a str>, filter: &str) -> Vec<usize> {
    let wanted = filter.trim().to_lowercase();
    names
        .into_iter()
        .enumerate()
        .filter(|(_, name)| wanted.is_empty() || name.to_lowercase().contains(&wanted))
        .map(|(index, _)| index)
        .collect()
}

pub fn offers_create<'a>(names: impl IntoIterator<Item = &'a str>, filter: &str) -> bool {
    let wanted = filter.trim().to_lowercase();
    !wanted.is_empty() && !names.into_iter().any(|name| name.to_lowercase() == wanted)
}

pub fn offers_folder<'a>(names: impl IntoIterator<Item = &'a str>, filter: &str) -> bool {
    offers_create(names, filter)
        && !postio_model::MailboxRole::guess_from_name(filter.trim()).is_special()
}

pub fn applied_labels(
    carried: impl IntoIterator<Item = (postio_model::ThreadId, postio_model::Label)>,
    threads: &[postio_model::ThreadId],
) -> std::collections::HashSet<postio_model::LabelId> {
    use std::collections::{HashMap, HashSet};
    let mut on: HashMap<postio_model::LabelId, HashSet<postio_model::ThreadId>> = HashMap::new();
    for (thread, label) in carried {
        on.entry(label.id).or_default().insert(thread);
    }
    let wanted: HashSet<postio_model::ThreadId> = threads.iter().copied().collect();
    on.into_iter()
        .filter(|(_, carrying)| !wanted.is_empty() && carrying.is_superset(&wanted))
        .map(|(label, _)| label)
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub enum LabelRow {
    Create(String),
    Label(postio_model::Label),
}

pub fn label_rows(labels: &[postio_model::Label], filter: &str) -> Vec<LabelRow> {
    let names = labels.iter().map(|label| label.name.as_str());
    let mut rows = Vec::new();
    if offers_create(names.clone(), filter) {
        rows.push(LabelRow::Create(filter.trim().to_owned()));
    }
    rows.extend(
        filtered(names, filter)
            .into_iter()
            .map(|index| LabelRow::Label(labels[index].clone())),
    );
    rows
}

pub fn label_detail(applied: bool, count: u32) -> String {
    if applied {
        APPLIED.to_owned()
    } else {
        count.to_string()
    }
}

pub fn with_label(
    mut labels: Vec<postio_model::Label>,
    label: postio_model::Label,
) -> Vec<postio_model::Label> {
    labels.push(label);
    labels.sort_by_key(|label| label.name.to_lowercase());
    labels
}

pub const RECENT: usize = 2;

pub const RECENT_HEADING: &str = "Recent";

pub const ALL_FOLDERS_HEADING: &str = "All folders";

/// The person's own folders and the archive; sending, drafting, snoozing and deleting have verbs of
/// their own.
pub fn is_destination(folder: &postio_model::Mailbox) -> bool {
    use postio_model::MailboxRole;
    matches!(folder.role, MailboxRole::Regular | MailboxRole::Archive)
}

pub fn order_destinations(folders: &mut [postio_model::Mailbox]) {
    folders.sort_by_key(|folder| {
        (
            folder.role != postio_model::MailboxRole::Archive,
            folder.name.to_lowercase(),
        )
    });
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveRow {
    pub folder: postio_model::MailboxId,
    pub section: Option<&'static str>,
    pub name: String,
    pub count: String,
    pub numbered: bool,
}

pub fn move_rows(
    folders: &[postio_model::Mailbox],
    conversations: &[(postio_model::MailboxId, u32)],
    recent: &[postio_model::MailboxId],
    filter: &str,
) -> Vec<MoveRow> {
    let count = |folder: &postio_model::Mailbox| {
        conversations
            .iter()
            .find(|(id, _)| *id == folder.id)
            .map_or(folder.counts.total, |(_, held)| *held)
            .to_string()
    };
    let keeps = |folder: &postio_model::Mailbox| {
        !filtered([crate::places::place_name(folder).as_str()], filter).is_empty()
    };
    let recent: Vec<&postio_model::Mailbox> = recent
        .iter()
        .filter_map(|id| folders.iter().find(|folder| folder.id == *id))
        .filter(|folder| keeps(folder))
        .take(RECENT)
        .collect();
    let mut rows = Vec::new();
    for (index, folder) in recent.iter().enumerate() {
        rows.push(MoveRow {
            folder: folder.id,
            section: (index == 0).then_some(RECENT_HEADING),
            name: crate::places::place_name(folder),
            count: count(folder),
            numbered: true,
        });
    }
    let mut first = true;
    for folder in folders
        .iter()
        .filter(|folder| keeps(folder) && !recent.iter().any(|kept| kept.id == folder.id))
    {
        rows.push(MoveRow {
            folder: folder.id,
            section: first.then_some(ALL_FOLDERS_HEADING),
            name: crate::places::place_name(folder),
            count: count(folder),
            numbered: false,
        });
        first = false;
    }
    rows
}

/// Typing in a field is text, except in an empty filter, where a bare digit or space is the
/// picker's (`1` chooses, `Space` toggles).
pub fn is_typing(in_field: bool, in_empty_filter: bool, bare: bool, digit_or_space: bool) -> bool {
    in_field && !(in_empty_filter && bare && digit_or_space)
}
