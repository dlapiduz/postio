//! An expanded thread as a splice over the windowed rows: the paged query never holds children, so
//! cursor, scope and footer ask the splice (spec 013 R7).
use postio_core::{CommandId, Keymap};
use postio_model::EmailAddress;
use postio_model::thread_view::{Line, ThreadView};

use crate::{focus_row, hints, row};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Row(u32),
    Child { row: u32, index: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Splice {
    pub anchor: u32,
    pub children: u32,
}

impl Splice {
    /// A position past the end is the row it would be after the splice, so an anchor beyond the
    /// landed rows is harmless.
    pub fn slot(self, display: u32) -> Slot {
        let first = self.anchor.saturating_add(1);
        if display < first {
            Slot::Row(display)
        } else if display - first < self.children {
            Slot::Child {
                row: self.anchor,
                index: display - first,
            }
        } else {
            Slot::Row(display - self.children)
        }
    }

    pub fn display(self, slot: Slot) -> u32 {
        match slot {
            Slot::Row(row) if row <= self.anchor => row,
            Slot::Row(row) => row + self.children,
            Slot::Child { index, .. } => {
                self.anchor + 1 + index.min(self.children.saturating_sub(1))
            }
        }
    }

    pub fn len(self, rows: u32) -> u32 {
        if self.anchor < rows {
            rows + self.children
        } else {
            rows
        }
    }
}

pub fn slot(splice: Option<Splice>, display: u32) -> Slot {
    splice.map_or(Slot::Row(display), |splice| splice.slot(display))
}

pub fn display(splice: Option<Splice>, slot: Slot) -> u32 {
    match (splice, slot) {
        (Some(splice), slot) => splice.display(slot),
        (None, Slot::Row(row)) => row,
        (None, Slot::Child { row, index }) => row + 1 + index,
    }
}

pub fn len(splice: Option<Splice>, rows: u32) -> u32 {
    splice.map_or(rows, |splice| splice.len(rows))
}

/// Thread-row verbs act on the latest message (D2); a child narrows them to itself, and this is how
/// the row says so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildHint {
    /// A command with no key is left out rather than drawn as a blank cap.
    pub keys: Vec<String>,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildRowView {
    pub initials: String,
    pub sender: String,
    pub bold: bool,
    pub tag: Option<String>,
    pub line: String,
    pub placeholder: bool,
    pub attachment: bool,
    pub time: String,
    pub draft: bool,
    pub focused_hint: Option<ChildHint>,
}

pub const NO_PREVIEW: &str = "No preview";
pub const QUOTED_ONLY: &str = "Quoted reply only";

impl ChildRowView {
    pub fn member(
        view: &ThreadView,
        index: usize,
        me: &[EmailAddress],
        keymap: &Keymap,
        now: jiff::ZonedDateTime,
    ) -> Option<Self> {
        let member = view.members.get(index)?;
        let (line, placeholder) = match &member.line {
            Line::Own(text) if !text.trim().is_empty() => (text.clone(), false),
            Line::Quoted => (QUOTED_ONLY.to_owned(), true),
            Line::Own(_) | Line::Preview(_) => match &member.line {
                Line::Preview(text) if !text.trim().is_empty() => (text.clone(), false),
                _ => (NO_PREVIEW.to_owned(), true),
            },
        };
        let own = member.own
            || member
                .from
                .as_ref()
                .is_some_and(|f| me.iter().any(|m| m.same_address(f)));
        Some(Self {
            initials: row::initials(member.from.as_ref()),
            sender: match (&member.from, own) {
                (_, true) => "You".to_owned(),
                (Some(from), false) => from.display().to_owned(),
                (None, false) => "Unknown sender".to_owned(),
            },
            bold: !member.seen,
            tag: focus_row::child_tag(member.answers, &view.members),
            line,
            placeholder,
            attachment: member.has_attachments,
            time: row::timestamp(member.at, now),
            draft: false,
            focused_hint: Some(focused_hint(keymap)),
        })
    }

    pub fn draft(view: &ThreadView, now: jiff::ZonedDateTime) -> Option<Self> {
        let draft = view.draft.as_ref()?;
        let (line, placeholder) = if draft.first_words.trim().is_empty() {
            (NO_PREVIEW.to_owned(), true)
        } else {
            (draft.first_words.clone(), false)
        };
        Some(Self {
            initials: "\u{270e}".to_owned(),
            sender: "Draft \u{b7} you".to_owned(),
            bold: false,
            tag: Some("not sent".to_owned()),
            line,
            placeholder,
            attachment: false,
            time: row::timestamp(draft.updated_at, now),
            draft: true,
            focused_hint: None,
        })
    }
}

pub fn focused_hint(keymap: &Keymap) -> ChildHint {
    ChildHint {
        keys: [CommandId::Reply, CommandId::Forward]
            .into_iter()
            .filter_map(|command| hints::key(keymap, command))
            .collect(),
        label: "this one".to_owned(),
    }
}
