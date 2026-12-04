use postio_core::CommandId;
use postio_model::{MessageId, ThreadId};
use postio_search::query::{Clause, TokenKind};
use postio_search::results::{
    ConversationHit, ConversationMatch, ConversationOrder, Match, ResultsTab, Source,
};
use postio_ui::hints::Hint;
use postio_ui::search_view::FilterKind;

use crate::dropdown::Run;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultsTabView {
    pub tab: ResultsTab,
    pub label: String,
    pub count: String,
    pub selected: bool,
    pub key: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MonthBar {
    pub label: String,
    pub conversations: u64,
    /// "9+" when the search was capped and every count is a floor.
    pub count: String,
    pub height: f64,
    pub selected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultGroup {
    pub title: String,
    pub count: String,
    pub note: Option<String>,
    pub first: u64,
    pub rows: u64,
    pub top_hits: bool,
    pub accessible: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResultsView {
    pub tabs: Vec<ResultsTabView>,
    pub order: ConversationOrder,
    pub sortable: bool,
    pub count_line: String,
    pub sub_line: String,
    pub months: Vec<MonthBar>,
    pub timeline_hint: String,
    pub timeline_step: Option<Hint>,
    pub groups: Vec<ResultGroup>,
    pub rows: u64,
    pub cursor: Option<u64>,
    pub hints: Vec<Hint>,
    pub footer: String,
    pub selected: u64,
    pub bulk: Vec<Hint>,
    pub select_all: Option<Hint>,
    pub files: Option<FilesHeader>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilesHeader {
    pub title: String,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileCard {
    pub attachment: postio_model::AttachmentId,
    pub message: MessageId,
    pub kind: String,
    pub preview: postio_ui::search_view::FilePreview,
    pub marked: Option<u32>,
    pub name: Vec<Run>,
    pub meta: String,
    pub line: Vec<Run>,
    pub subject: String,
    pub focused: bool,
    pub accessible: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonRow {
    pub address: String,
    pub name: String,
    pub initials: String,
    pub messages: String,
    pub last: String,
    pub focused: bool,
    pub accessible: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilePurpose {
    Preview,
    Save,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileCopy {
    pub path: std::path::PathBuf,
    pub name: String,
    pub purpose: FilePurpose,
}

pub(crate) const FILES_READ: u32 = 1_000;

pub(crate) const PEOPLE_READ: u32 = 1_000;

/// A folder of this app's own under the user's temporary directory. Nothing else is ever removed
/// from or written to by the Files tab.
pub fn file_copies() -> std::path::PathBuf {
    std::env::temp_dir().join("postio-files")
}

pub(crate) fn remove_copy(path: &std::path::Path) {
    let root = file_copies();
    if !path.starts_with(&root) || path == root {
        tracing::debug!("a copy outside the app's folder was not removed");
        return;
    }
    let _ = std::fs::remove_file(path);
    if let Some(folder) = path.parent().filter(|folder| *folder != root) {
        let _ = std::fs::remove_dir(folder);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultSplice {
    pub anchor: u64,
    pub children: Vec<postio_ui::search_view::ResultChild>,
    pub focused: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultRow {
    pub message: MessageId,
    pub thread: Option<ThreadId>,
    pub group: u32,
    pub top_hit: bool,
    pub sender: String,
    pub from_address: Option<String>,
    pub unread: bool,
    pub reason: Option<String>,
    pub subject: Vec<Run>,
    pub labels: Vec<LabelPill>,
    pub attachments: bool,
    pub count_badge: Option<String>,
    pub summary: Option<String>,
    pub source_tag: String,
    pub source_is_file: bool,
    pub passage: Vec<Run>,
    pub folder: String,
    pub date: String,
    pub at: jiff::Timestamp,
    pub checked: bool,
    pub accessible: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelPill {
    pub name: String,
    pub color: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chip {
    pub token: u32,
    pub operator: String,
    pub value: String,
    pub excluded: bool,
    pub focused: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterButton {
    pub kind: FilterKind,
    pub label: String,
    pub applied: bool,
    pub open: bool,
    pub key: Option<String>,
}

pub fn filter_command(kind: FilterKind) -> Option<CommandId> {
    match kind {
        FilterKind::From => Some(CommandId::FilterFrom),
        FilterKind::To => Some(CommandId::FilterTo),
        FilterKind::Date => Some(CommandId::FilterDate),
        FilterKind::Anywhere => Some(CommandId::FilterAnywhere),
        FilterKind::Label => Some(CommandId::FilterLabel),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryView {
    pub chips: Vec<Chip>,
    pub words: String,
    pub hint: String,
    pub hint_key: Option<String>,
    pub ringed: bool,
    pub buttons: Vec<FilterButton>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelaxationView {
    pub number: u32,
    pub key: Option<String>,
    pub label: String,
    pub query: String,
    pub count: String,
    pub focused: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoResultsView {
    pub title: String,
    pub body: String,
    pub relaxations: Vec<RelaxationView>,
    pub counting: Option<String>,
    pub searched: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PopoverRow {
    pub token: u64,
    pub title: String,
    pub detail: Option<String>,
    pub initials: Option<String>,
    pub color: Option<String>,
    pub count: u64,
    /// "24+" when those results were capped and every count is a floor.
    pub count_label: String,
    pub share: f64,
    pub checked: bool,
    pub excluded: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PopoverView {
    pub kind: FilterKind,
    pub placeholder: String,
    pub filter: String,
    pub rows: Vec<PopoverRow>,
    pub hints: Vec<Hint>,
    pub presets: Vec<DatePresetView>,
    pub words: String,
    pub parsed: Option<String>,
    pub words_hint: String,
    pub months: Vec<MonthBar>,
    pub result: Option<String>,
    pub range: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatePresetView {
    pub token: u64,
    pub label: String,
    pub count: Option<String>,
    pub selected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchCard {
    pub place: String,
    pub when: String,
    pub passage: Vec<Run>,
    pub file: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickLookView {
    pub title: String,
    pub position: String,
    pub walk: Option<Hint>,
    pub actions: Vec<Hint>,
    pub subject: Vec<Run>,
    pub sender: Vec<Run>,
    pub matches_line: String,
    pub matches_hint: Option<Hint>,
    pub cards: Vec<MatchCard>,
    pub current: Option<u32>,
}

#[derive(Debug)]
pub(crate) struct QuickLook {
    pub(super) position: u64,
    pub(super) hit: ConversationHit,
    pub(super) matches: Option<Vec<ConversationMatch>>,
    pub(super) current: usize,
    pub(super) stepped: bool,
    pub(super) stamp: u64,
}

impl QuickLook {
    pub(super) fn matches(&self) -> Vec<ConversationMatch> {
        if let Some(matches) = &self.matches {
            return matches.clone();
        }
        let mut row: Vec<ConversationMatch> = self
            .hit
            .matches
            .iter()
            .filter(|found| found.source != Source::Subject)
            .map(|found| ConversationMatch {
                message: Some(self.hit.best),
                from: match found.source {
                    Source::Quoted => None,
                    _ => self.hit.from.clone(),
                },
                found: Match {
                    when: found.when.or(Some(self.hit.newest_match)),
                    ..found.clone()
                },
                to: Vec::new(),
            })
            .collect();
        if self
            .hit
            .matches
            .iter()
            .any(|found| found.source == Source::Subject)
        {
            row.push(ConversationMatch {
                message: None,
                from: None,
                found: Match {
                    source: Source::Subject,
                    passage: None,
                    when: None,
                },
                to: Vec::new(),
            });
        }
        row
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum TermEdit {
    Add {
        field: String,
        value: String,
        negated: bool,
    },
    Remove {
        token: u32,
    },
    Toggle {
        field: String,
        value: String,
    },
    SetMonths {
        first: u32,
        last: u32,
    },
    ClearFilters,
}

pub(crate) fn clause_of(
    field: &str,
    value: &str,
    negated: bool,
    today: jiff::civil::Date,
) -> Option<Clause> {
    let value = if value.contains(char::is_whitespace) {
        format!("\"{}\"", value.replace('"', ""))
    } else {
        value.to_owned()
    };
    let raw = format!("{}{field}:{value}", if negated { "-" } else { "" });
    let parsed = postio_search::parse(&raw, today);
    match parsed.tokens() {
        [token] => match &token.kind {
            TokenKind::Filter(clause) => Some(clause.clone()),
            _ => None,
        },
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveView {
    pub title: String,
    pub name_label: String,
    pub name: String,
    pub chips: Vec<String>,
    pub pin: bool,
    pub pin_label: String,
    pub pin_note: String,
    pub pin_key: Option<String>,
    pub notify: bool,
    pub notify_label: String,
    pub notify_note: String,
    pub rolling: bool,
    pub rolling_label: String,
    /// "Off: always since 1 July. On: always the last 90 days"; `None`
    /// when the query has no date to keep, and the switch is not drawn.
    pub rolling_note: Option<String>,
    pub cancel: String,
    pub save: String,
    pub save_key: Option<String>,
}
