use std::ops::Range;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use postio_body::projection::{AtomicKind, LINE_BREAK, PrefixKind};
use postio_body::{Alignment, ContentId, EditIntent, Language, LineKind, Run, Task, Unit, parse};
use postio_ui::editor::keys::KeyEdit;
use postio_ui::editor::session::{BufferPatch, EditorSession};

const SHOWN_QUOTE_LINES: usize = 3;

const SELECTORS: &[(&str, KeyEdit)] = &[
    ("insertNewline:", KeyEdit::SplitBlock),
    ("insertNewlineIgnoringFieldEditor:", KeyEdit::SplitBlock),
    ("insertParagraphSeparator:", KeyEdit::SplitBlock),
    ("deleteBackward:", KeyEdit::DeleteBackward(Unit::Char)),
    (
        "deleteBackwardByDecomposingPreviousCharacter:",
        KeyEdit::DeleteBackward(Unit::Char),
    ),
    ("deleteWordBackward:", KeyEdit::DeleteBackward(Unit::Word)),
    (
        "deleteToBeginningOfLine:",
        KeyEdit::DeleteBackward(Unit::Line),
    ),
    (
        "deleteToBeginningOfParagraph:",
        KeyEdit::DeleteBackward(Unit::Line),
    ),
    ("deleteForward:", KeyEdit::DeleteForward(Unit::Char)),
    ("deleteWordForward:", KeyEdit::DeleteForward(Unit::Word)),
    ("deleteToEndOfLine:", KeyEdit::DeleteForward(Unit::Line)),
    (
        "deleteToEndOfParagraph:",
        KeyEdit::DeleteForward(Unit::Line),
    ),
    ("insertTab:", KeyEdit::Indent),
    ("insertBacktab:", KeyEdit::Outdent),
];

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EditorPatchFfi {
    pub start_utf16: u32,
    pub end_utf16: u32,
    pub insert: String,
}

/// Not in a code block is the outer `None`; `language` is the inner one, for plain text.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CodeBlockFfi {
    pub language: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CodeLanguageWordsFfi {
    pub title: String,
    pub acts_on: String,
    pub field: String,
    pub none_yet: String,
    pub refused: String,
    pub not_in_a_code_block: String,
}

#[uniffi::export]
pub fn code_language_words() -> CodeLanguageWordsFfi {
    use postio_ui::format_picker as words;
    CodeLanguageWordsFfi {
        title: words::LANGUAGE_TITLE.to_owned(),
        acts_on: words::LANGUAGE_ACTS_ON.to_owned(),
        field: words::LANGUAGE_FIELD.to_owned(),
        none_yet: words::LANGUAGE_NONE_YET.to_owned(),
        refused: words::LANGUAGE_REFUSED.to_owned(),
        not_in_a_code_block: words::NOT_IN_A_CODE_BLOCK.to_owned(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FormatRowFfi {
    pub command: String,
    pub title: String,
    pub sequence: Option<String>,
    pub in_force: bool,
    pub unavailable: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FormatGroupFfi {
    pub title: String,
    pub rows: Vec<FormatRowFfi>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FormatPickerViewFfi {
    pub title: String,
    pub acts_on: String,
    pub groups: Vec<FormatGroupFfi>,
    pub empty: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum EditorRunKindFfi {
    Text {
        strong: bool,
        emphasis: bool,
        strikethrough: bool,
        code: bool,
        link: Option<String>,
    },
    LineBreak,
    Image {
        content_id: String,
        alt: String,
    },
    RemoteImage {
        href: String,
        alt: String,
    },
    Prefix,
    TaskBox {
        done: bool,
    },
    Quoted {
        folded_from_utf16: Option<u32>,
    },
    Rule,
    Table,
    Separator,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EditorRunFfi {
    pub start_utf16: u32,
    pub end_utf16: u32,
    pub kind: EditorRunKindFfi,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EditorLineFfi {
    pub start_utf16: u32,
    pub end_utf16: u32,
    pub heading: u8,
    pub code: bool,
    pub list_depth: u32,
    pub quote_depth: u32,
    pub ends_block: bool,
    #[uniffi(default = None)]
    pub cell: Option<EditorCellFfi>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CellAlignmentFfi {
    None,
    Left,
    Center,
    Right,
}

/// A table's columns are measured across all its rows, so each cell names its table by where the
/// table starts. Row 0 is the header.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct EditorCellFfi {
    pub table_utf16: u32,
    pub row: u32,
    pub column: u32,
    pub alignment: CellAlignmentFfi,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EditorChangeFfi {
    pub patches: Vec<EditorPatchFfi>,
    pub restyle_start_utf16: u32,
    pub restyle_end_utf16: u32,
    pub runs: Vec<EditorRunFfi>,
    pub lines: Vec<EditorLineFfi>,
    pub anchor_utf16: u32,
    pub head_utf16: u32,
    pub active: Vec<String>,
    pub can_undo: bool,
    pub can_redo: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EditorCopyFfi {
    pub html: String,
    pub text: String,
}

#[derive(uniffi::Object)]
pub struct EditorDoc {
    inner: Mutex<Inner>,
}

struct Inner {
    session: EditorSession,
    started: Instant,
    quote_folded: bool,
}

impl Inner {
    fn now(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }
}

#[uniffi::export]
impl EditorDoc {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(EditorDoc {
            inner: Mutex::new(Inner {
                session: EditorSession::new(),
                started: Instant::now(),
                quote_folded: true,
            }),
        })
    }

    pub fn load(&self, html: String) -> EditorChangeFfi {
        let mut inner = self.lock();
        inner.session.load(parse(&html));
        change(&mut inner)
    }

    pub fn html(&self) -> String {
        self.lock().session.document().editor_html()
    }

    pub fn text(&self) -> String {
        with_line_separators(&self.lock().session.text())
    }

    pub fn select(&self, anchor_utf16: u32, head_utf16: u32) -> EditorChangeFfi {
        let mut inner = self.lock();
        inner.session.select_utf16(anchor_utf16, head_utf16);
        change(&mut inner)
    }

    pub fn typed(&self, text: String) -> EditorChangeFfi {
        let mut inner = self.lock();
        let now = inner.now();
        inner.session.typed(&text, now);
        change(&mut inner)
    }

    pub fn replace(&self, start_utf16: u32, end_utf16: u32, text: String) -> EditorChangeFfi {
        let mut inner = self.lock();
        let now = inner.now();
        let projection = inner.session.projection();
        let (from, to) = (
            projection.offset_of_utf16(start_utf16),
            projection.offset_of_utf16(end_utf16),
        );
        inner.session.replace(from, to, &text, now);
        change(&mut inner)
    }

    pub fn perform(&self, selector: String) -> Option<EditorChangeFfi> {
        let edit = SELECTORS
            .iter()
            .find(|(name, _)| *name == selector)
            .map(|(_, edit)| *edit)?;
        let mut inner = self.lock();
        let now = inner.now();
        let applied = inner.session.key(edit, now);
        (applied || !edit.falls_through()).then(|| change(&mut inner))
    }

    pub fn command(&self, id: String) -> Option<EditorChangeFfi> {
        let id = id.parse::<postio_core::CommandId>().ok()?;
        let mut inner = self.lock();
        let now = inner.now();
        inner.session.command(id, now).then(|| change(&mut inner))
    }

    pub fn set_link(&self, href: String) -> Option<EditorChangeFfi> {
        let mut inner = self.lock();
        let now = inner.now();
        inner
            .session
            .set_link(&href, now)
            .then(|| change(&mut inner))
    }

    pub fn insert_image(&self, content_id: String, alt: String) -> Option<EditorChangeFfi> {
        let content_id = ContentId::parse(&content_id)?;
        let mut inner = self.lock();
        let now = inner.now();
        inner.session.insert_image(content_id, &alt, now);
        Some(change(&mut inner))
    }

    /// `None` when the body holds no picture for the part.
    pub fn remove_image(&self, content_id: String) -> Option<EditorChangeFfi> {
        let content_id = ContentId::parse(&content_id)?;
        let mut inner = self.lock();
        let now = inner.now();
        inner
            .session
            .remove_image(&content_id, now)
            .then(|| change(&mut inner))
    }

    pub fn paste_html(&self, html: String) -> EditorChangeFfi {
        let mut inner = self.lock();
        let now = inner.now();
        inner.session.paste_html(&html, now);
        change(&mut inner)
    }

    pub fn paste_text(&self, text: String) -> EditorChangeFfi {
        let mut inner = self.lock();
        let now = inner.now();
        inner.session.paste_text(&text, now);
        change(&mut inner)
    }

    pub fn paste_markdown(&self, markdown: String) -> EditorChangeFfi {
        let mut inner = self.lock();
        let now = inner.now();
        inner.session.paste_markdown(&markdown, now);
        change(&mut inner)
    }

    /// `None` for a caret or a selection of blanks.
    pub fn selected_text(&self) -> Option<String> {
        self.lock()
            .session
            .copy()
            .map(|(_, text)| text)
            .filter(|text| !text.trim().is_empty())
    }

    /// One undo step. `Draft` replaces what the person wrote and leaves the message they quote.
    pub fn insert_suggestion(
        &self,
        paragraphs: Vec<String>,
        replacing: crate::focus_compose::ReplacingFfi,
    ) -> EditorChangeFfi {
        use crate::focus_compose::ReplacingFfi;
        let mut inner = self.lock();
        let now = inner.now();
        if replacing == ReplacingFfi::Draft {
            inner.session.select_own_text();
        }
        inner
            .session
            .insert_suggestion(&paragraphs, replacing != ReplacingFfi::Nothing, now);
        change(&mut inner)
    }

    pub fn code_language_at_caret(&self) -> Option<CodeBlockFfi> {
        let language = self.lock().session.code_language_at_caret()?;
        Some(CodeBlockFfi {
            language: language.map(|language| language.as_str().to_owned()),
        })
    }

    /// `None` is the clear choice; a bad `language`, or no code block at the caret, changes nothing.
    pub fn set_code_language(&self, language: Option<String>) -> Option<EditorChangeFfi> {
        let language = match language {
            Some(text) => Some(Language::parse(&text)?),
            None => None,
        };
        let mut inner = self.lock();
        let now = inner.now();
        inner
            .session
            .edit(EditIntent::SetLanguage(language), now)
            .then(|| change(&mut inner))
    }

    /// `None` when the caret is in no table cell.
    pub fn table_picker(&self) -> Option<FormatPickerViewFfi> {
        use postio_ui::table_picker::{COMMANDS, TITLE, acts_on, aligns};
        let inner = self.lock();
        let (row, column) = inner.session.cell_at_caret()?;
        let alignment = inner.session.alignment_at_caret().unwrap_or_default();
        Some(FormatPickerViewFfi {
            title: TITLE.to_owned(),
            acts_on: acts_on(row, column),
            groups: vec![FormatGroupFfi {
                title: String::new(),
                rows: COMMANDS
                    .iter()
                    .map(|command| FormatRowFfi {
                        command: command.to_string(),
                        title: postio_core::registry::get(*command).title.to_owned(),
                        sequence: None,
                        in_force: aligns(*command) == Some(alignment),
                        unavailable: None,
                    })
                    .collect(),
            }],
            empty: None,
        })
    }

    pub fn format_picker(&self, filter: String) -> FormatPickerViewFfi {
        use postio_ui::format_picker::{FormatPicker, caret_of, in_force};
        let inner = self.lock();
        let (document, selection) = (inner.session.document(), inner.session.selection());
        let picker = FormatPicker::new(
            caret_of(document, selection),
            &in_force(document, selection),
        );
        FormatPickerViewFfi {
            title: picker.title().to_owned(),
            acts_on: picker.acts_on(),
            groups: picker
                .groups(&filter)
                .into_iter()
                .map(|group| FormatGroupFfi {
                    title: group.title.to_owned(),
                    rows: group
                        .rows
                        .into_iter()
                        .map(|row| FormatRowFfi {
                            command: row.command.to_string(),
                            title: row.title.to_owned(),
                            sequence: row.sequence,
                            in_force: row.in_force,
                            unavailable: row.unavailable.map(str::to_owned),
                        })
                        .collect(),
                })
                .collect(),
            empty: picker.empty(&filter),
        }
    }

    pub fn copy(&self) -> Option<EditorCopyFfi> {
        let (html, text) = self.lock().session.copy()?;
        Some(EditorCopyFfi { html, text })
    }

    pub fn set_marked(&self, text: Option<String>) {
        self.lock().session.set_preedit(text.as_deref());
    }

    pub fn commit_marked(&self, text: String) -> EditorChangeFfi {
        let mut inner = self.lock();
        let now = inner.now();
        inner.session.commit_preedit(&text, now);
        change(&mut inner)
    }

    pub fn undo(&self) -> EditorChangeFfi {
        let mut inner = self.lock();
        inner.session.undo();
        change(&mut inner)
    }

    pub fn redo(&self) -> EditorChangeFfi {
        let mut inner = self.lock();
        inner.session.redo();
        change(&mut inner)
    }

    pub fn set_quote_folded(&self, folded: bool) -> EditorChangeFfi {
        let mut inner = self.lock();
        inner.quote_folded = folded;
        let len = inner.session.projection().len();
        styled(&inner, Vec::new(), 0..len)
    }
}

impl EditorDoc {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

fn with_line_separators(text: &str) -> String {
    text.replace(LINE_BREAK, "\u{2028}")
}

fn change(inner: &mut Inner) -> EditorChangeFfi {
    let patches = inner.session.take_patches();
    let dirty = dirty_range(&patches);
    styled(inner, patches, dirty)
}

fn dirty_range(patches: &[BufferPatch]) -> Range<u32> {
    let mut dirty: Option<Range<u32>> = None;
    for BufferPatch { patch, .. } in patches {
        let inserted = patch.insert.chars().count() as u32;
        let shift = |at: u32| {
            if at >= patch.delete.end {
                at + inserted - (patch.delete.end - patch.delete.start)
            } else if at > patch.delete.start {
                patch.delete.start + inserted.min(at - patch.delete.start)
            } else {
                at
            }
        };
        let carried = dirty.map(|range| shift(range.start)..shift(range.end));
        dirty = Some(match carried {
            Some(range) => range.start.min(patch.restyle.start)..range.end.max(patch.restyle.end),
            None => patch.restyle.clone(),
        });
    }
    dirty.unwrap_or(0..0)
}

fn styled(inner: &Inner, patches: Vec<BufferPatch>, dirty: Range<u32>) -> EditorChangeFfi {
    let session = &inner.session;
    let projection = session.projection();
    let utf16 = |offset: u32| projection.utf16_of(offset);
    let mut runs = Vec::new();
    let mut lines = Vec::new();
    if dirty.start < dirty.end {
        for (at, run) in projection.runs_in(dirty.clone()) {
            let end = at + run.len();
            let kind = match run {
                Run::Text { marks, .. } => EditorRunKindFfi::Text {
                    strong: marks.strong,
                    emphasis: marks.emphasis,
                    strikethrough: marks.strikethrough,
                    code: marks.code,
                    link: marks.link.as_ref().map(|href| href.as_str().to_owned()),
                },
                Run::Break => EditorRunKindFfi::LineBreak,
                Run::Image { content_id, alt } => EditorRunKindFfi::Image {
                    content_id: content_id.as_str().to_owned(),
                    alt: alt.clone(),
                },
                Run::RemoteImage { href, alt } => EditorRunKindFfi::RemoteImage {
                    href: href.as_str().to_owned(),
                    alt: alt.clone(),
                },
                Run::Prefix {
                    kind: PrefixKind::Task(task),
                    ..
                } => EditorRunKindFfi::TaskBox {
                    done: *task == Task::Done,
                },
                Run::Prefix { .. } => EditorRunKindFfi::Prefix,
                Run::Atomic { kind, .. } => match kind {
                    AtomicKind::Quoted => EditorRunKindFfi::Quoted {
                        folded_from_utf16: inner
                            .quote_folded
                            .then(|| folded_from(&projection.slice(at..end)))
                            .flatten()
                            .map(|from| utf16(at + from)),
                    },
                    AtomicKind::Rule => EditorRunKindFfi::Rule,
                },
                Run::CellGap => EditorRunKindFfi::Table,
                Run::Separator => EditorRunKindFfi::Separator,
                Run::Preedit { .. } => continue,
            };
            runs.push(EditorRunFfi {
                start_utf16: utf16(at),
                end_utf16: utf16(end),
                kind,
            });
        }
        let ends: Vec<u32> = projection.block_ends_in(dirty.clone()).collect();
        let mut tables: Vec<(Vec<u32>, u32)> = Vec::new();
        for line in projection.lines_in(dirty.clone()) {
            let end = line.text_start + line.len;
            let cell = match line.style.kind {
                LineKind::Cell {
                    row,
                    column,
                    alignment,
                } => {
                    let table = &line.path[..line.path.len() - 2];
                    let start = match tables.iter().find(|(path, _)| path == table) {
                        Some((_, start)) => *start,
                        None => {
                            let start = projection
                                .lines()
                                .find(|first| first.path.starts_with(table))
                                .map_or(line.start, |first| first.start);
                            tables.push((table.to_vec(), start));
                            start
                        }
                    };
                    Some(EditorCellFfi {
                        table_utf16: utf16(start),
                        row,
                        column,
                        alignment: match alignment {
                            Alignment::None => CellAlignmentFfi::None,
                            Alignment::Left => CellAlignmentFfi::Left,
                            Alignment::Center => CellAlignmentFfi::Center,
                            Alignment::Right => CellAlignmentFfi::Right,
                        },
                    })
                }
                _ => None,
            };
            lines.push(EditorLineFfi {
                start_utf16: utf16(line.start),
                end_utf16: utf16(end),
                heading: match line.style.kind {
                    LineKind::Heading(level) => level.digit(),
                    _ => 0,
                },
                code: line.style.kind == LineKind::Code,
                list_depth: line.style.list_depth,
                quote_depth: line.style.quote_depth,
                ends_block: ends.contains(&end),
                cell,
            });
        }
    }
    let (anchor_utf16, head_utf16) = session.utf16_selection();
    let state = session.format_state();
    let active = [
        (state.bold, "bold"),
        (state.italic, "italic"),
        (state.heading_1, "heading_1"),
        (state.bullet_list, "bullet_list"),
        (state.numbered_list, "numbered_list"),
        (state.quote_block, "quote_block"),
        (state.strikethrough, "strikethrough"),
        (state.inline_code, "inline_code"),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .map(|(_, id)| id.to_owned())
    .collect();
    EditorChangeFfi {
        patches: patches
            .into_iter()
            .map(|patch| EditorPatchFfi {
                start_utf16: patch.utf16_delete.start,
                end_utf16: patch.utf16_delete.end,
                insert: with_line_separators(&patch.patch.insert),
            })
            .collect(),
        restyle_start_utf16: utf16(dirty.start),
        restyle_end_utf16: utf16(dirty.end),
        runs,
        lines,
        anchor_utf16,
        head_utf16,
        active,
        can_undo: session.can_undo(),
        can_redo: session.can_redo(),
    }
}

fn folded_from(quote: &str) -> Option<u32> {
    quote
        .char_indices()
        .filter(|(_, c)| *c == '\n')
        .nth(SHOWN_QUOTE_LINES - 1)
        .map(|(byte, _)| quote[..byte].chars().count() as u32)
}
