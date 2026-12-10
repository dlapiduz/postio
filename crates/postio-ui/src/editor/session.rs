use postio_body::{
    Alignment, Applied, Block, BlockKind, BlockRange, ContentId, DocPosition, Document,
    EditHistory, EditIntent, EditStep, HeadingLevel, Href, Inline, Mark, Patch, Projection,
    Selection, TableEdit, Unit, parse, project, slice,
};
use postio_core::CommandId;

use super::format::{FormatState, format_state, typing_converts};
use super::keys::KeyEdit;
use super::markdown::{Escapes, Typed, autolink_before, conversion_before, escape_before};

pub const COALESCE_MS: u64 = 700;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BufferPatch {
    pub patch: Patch,
    pub blocks: u32,
    pub utf16_delete: std::ops::Range<u32>,
    pub utf16_restyle: std::ops::Range<u32>,
}

pub struct EditorSession {
    coalesce_ms: u64,
    document: Document,
    projection: Projection,
    selection: Selection,
    history: EditHistory,
    last_edit: Option<u64>,
    escapes: Escapes,
    utf16_len: u32,
    patches: Vec<BufferPatch>,
}

/// One paste. Added beside what is written, a leading empty paragraph keeps it apart; replacing
/// what is selected, it starts where the selection did.
pub fn suggestion_paste(paragraphs: &[String], replacing: bool) -> EditIntent {
    let mut blocks = Vec::new();
    if !replacing {
        blocks.push(Block::Paragraph(Vec::new()));
    }
    blocks.extend(
        paragraphs
            .iter()
            .map(|text| Block::Paragraph(vec![Inline::Text(text.clone())])),
    );
    EditIntent::Paste(Document { blocks })
}

pub fn command_intent(id: CommandId) -> Option<EditIntent> {
    let heading = |level| EditIntent::ToggleBlock(BlockKind::Heading(level));
    Some(match id {
        CommandId::Bold => EditIntent::ToggleMark(Mark::Strong),
        CommandId::Italic => EditIntent::ToggleMark(Mark::Emphasis),
        CommandId::Strikethrough => EditIntent::ToggleMark(Mark::Strikethrough),
        CommandId::InlineCode => EditIntent::ToggleMark(Mark::Code),
        CommandId::LineBreak => EditIntent::InsertBreak,
        CommandId::Heading1 => heading(HeadingLevel::One),
        CommandId::Heading2 => heading(HeadingLevel::Two),
        CommandId::Heading3 => heading(HeadingLevel::Three),
        CommandId::Heading4 => heading(HeadingLevel::Four),
        CommandId::Heading5 => heading(HeadingLevel::Five),
        CommandId::Heading6 => heading(HeadingLevel::Six),
        CommandId::BulletList => EditIntent::ToggleBlock(BlockKind::BulletList),
        CommandId::NumberedList => EditIntent::ToggleBlock(BlockKind::NumberedList),
        CommandId::QuoteBlock => EditIntent::ToggleBlock(BlockKind::Quote),
        CommandId::CodeBlock => EditIntent::ToggleBlock(BlockKind::CodeBlock),
        CommandId::TaskList => EditIntent::ToggleBlock(BlockKind::TaskList),
        CommandId::ToggleTask => EditIntent::ToggleTask,
        CommandId::Indent => EditIntent::Indent,
        CommandId::Outdent => EditIntent::Outdent,
        CommandId::Divider => EditIntent::InsertRule,
        CommandId::NormalText => EditIntent::NormalText,
        CommandId::ClearFormatting => EditIntent::ClearFormatting,
        CommandId::Table => EditIntent::InsertTable,
        CommandId::TableRowBelow => EditIntent::Table(TableEdit::RowBelow),
        CommandId::TableRowAbove => EditIntent::Table(TableEdit::RowAbove),
        CommandId::TableColumnRight => EditIntent::Table(TableEdit::ColumnRight),
        CommandId::TableColumnLeft => EditIntent::Table(TableEdit::ColumnLeft),
        CommandId::TableDeleteRow => EditIntent::Table(TableEdit::DeleteRow),
        CommandId::TableDeleteColumn => EditIntent::Table(TableEdit::DeleteColumn),
        CommandId::TableAlignLeft => EditIntent::Table(TableEdit::Align(Alignment::Left)),
        CommandId::TableAlignCenter => EditIntent::Table(TableEdit::Align(Alignment::Center)),
        CommandId::TableAlignRight => EditIntent::Table(TableEdit::Align(Alignment::Right)),
        CommandId::TableDelete => EditIntent::Table(TableEdit::Delete),
        _ => return None,
    })
}

pub fn editable(mut document: Document) -> Document {
    fn unbreak(blocks: &mut [Block]) {
        for block in blocks {
            match block {
                Block::Paragraph(inlines) if *inlines == [Inline::Break] => inlines.clear(),
                Block::Quote(children) => unbreak(children),
                Block::List { items, .. } => {
                    for item in items {
                        unbreak(&mut item.blocks);
                    }
                }
                _ => {}
            }
        }
    }
    unbreak(&mut document.blocks);
    let leaf = |block: &Block| {
        matches!(
            block,
            Block::Paragraph(_)
                | Block::Heading { .. }
                | Block::List { .. }
                | Block::Quote(_)
                | Block::Code { .. }
        )
    };
    if !document.blocks.first().is_some_and(leaf) {
        document.blocks.insert(0, Block::Paragraph(Vec::new()));
    }
    document
}

pub fn start_of(document: &Document) -> Selection {
    project(document, None)
        .lines()
        .next()
        .map(|line| Selection::caret(DocPosition::new(line.path, 0)))
        .unwrap_or_default()
}

impl Default for EditorSession {
    fn default() -> Self {
        Self::with_coalesce(COALESCE_MS)
    }
}

impl EditorSession {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_coalesce(coalesce_ms: u64) -> Self {
        EditorSession {
            coalesce_ms,
            document: Document::default(),
            projection: Projection::default(),
            selection: Selection::default(),
            history: EditHistory::default(),
            last_edit: None,
            escapes: Escapes::default(),
            utf16_len: 0,
            patches: Vec::new(),
        }
    }

    pub fn load(&mut self, document: Document) {
        let document = editable(document);
        let at = start_of(&document);
        self.history.clear();
        self.last_edit = None;
        self.show(document, at);
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    pub fn projection(&self) -> &Projection {
        &self.projection
    }

    pub fn text(&self) -> String {
        self.projection.text()
    }

    pub fn take_patches(&mut self) -> Vec<BufferPatch> {
        std::mem::take(&mut self.patches)
    }

    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    pub fn selection_offsets(&self) -> (u32, u32) {
        (
            self.projection.offset_of(&self.selection.anchor),
            self.projection.offset_of(&self.selection.head),
        )
    }

    pub fn utf16_selection(&self) -> (u32, u32) {
        let (anchor, head) = self.selection_offsets();
        (
            self.projection.utf16_of(anchor),
            self.projection.utf16_of(head),
        )
    }

    pub fn select(&mut self, anchor: u32, head: u32) {
        let head = self.projection.position_of(head);
        let anchor = self.projection.position_of(anchor);
        let marks = self
            .selection
            .marks
            .clone()
            .filter(|_| self.selection.head == head);
        self.selection = Selection {
            marks,
            preedit: self.selection.preedit.clone(),
            ..Selection::range(anchor, head)
        };
    }

    pub fn select_utf16(&mut self, anchor: u32, head: u32) {
        let anchor = self.projection.offset_of_utf16(anchor);
        let head = self.projection.offset_of_utf16(head);
        self.select(anchor, head);
    }

    pub fn format_state(&self) -> FormatState {
        format_state(&self.document, &self.selection)
    }

    pub fn composing(&self) -> bool {
        self.selection.preedit.is_some()
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    pub fn typed(&mut self, text: &str, now: u64) {
        for c in text.chars() {
            self.dispatch(EditIntent::Insert(c.to_string()), now);
            if self.escape(now) {
                continue;
            }
            if let Some(conversion) = self.conversion(Typed::Text) {
                self.dispatch(EditIntent::Convert(conversion), now);
            } else if c.is_whitespace() {
                self.autolink(now);
            }
        }
    }

    pub fn replace(&mut self, from: u32, to: u32, text: &str, now: u64) {
        self.select(from, to);
        if text.is_empty() {
            if from != to {
                self.dispatch(EditIntent::DeleteForward(Unit::Char), now);
            }
        } else {
            self.typed(text, now);
        }
    }

    pub fn key(&mut self, edit: KeyEdit, now: u64) -> bool {
        if edit == KeyEdit::SplitBlock
            && let Some(conversion) = self.conversion(Typed::Enter)
            && self.dispatch(EditIntent::Convert(conversion), now)
        {
            return true;
        }
        let intent = match edit {
            KeyEdit::Indent if self.cell_at_caret().is_some() => EditIntent::NextCell,
            KeyEdit::Outdent if self.cell_at_caret().is_some() => EditIntent::PreviousCell,
            edit => edit.intent(),
        };
        self.dispatch(intent, now)
    }

    /// Row and column of the cell holding the caret; row 0 is the header.
    pub fn cell_at_caret(&self) -> Option<(u32, u32)> {
        postio_body::block_context(&self.document, &self.selection.head).cell
    }

    pub fn alignment_at_caret(&self) -> Option<Alignment> {
        let (_, column) = self.cell_at_caret()?;
        let path = &self.selection.head.path;
        match postio_body::block_at(&self.document.blocks, &path[..path.len() - 2])? {
            Block::Table(table) => table.alignments().get(column as usize).copied(),
            _ => None,
        }
    }

    pub fn edit(&mut self, intent: EditIntent, now: u64) -> bool {
        self.dispatch(intent, now)
    }

    pub fn show_at(&mut self, document: Document, at: Option<DocPosition>) {
        let at = at
            .map(Selection::caret)
            .filter(|at| at.is_valid_in(&document))
            .unwrap_or_else(|| start_of(&document));
        self.history.record(
            EditStep::between(
                &self.document,
                &document,
                self.selection.clone(),
                at.clone(),
            ),
            postio_body::Join::New,
        );
        self.last_edit = None;
        self.show(document, at);
    }

    pub fn command(&mut self, id: CommandId, now: u64) -> bool {
        let Some(intent) = command_intent(id) else {
            return false;
        };
        self.dispatch(intent, now);
        true
    }

    pub fn set_link(&mut self, href: &str, now: u64) -> bool {
        let allowed = ["http://", "https://", "mailto:"]
            .iter()
            .any(|scheme| href.starts_with(scheme));
        let Some(href) = Href::parse(href).filter(|_| allowed) else {
            return false;
        };
        self.dispatch(EditIntent::SetLink(Some(href)), now);
        true
    }

    pub fn insert_image(&mut self, content_id: ContentId, alt: &str, now: u64) {
        self.dispatch(
            EditIntent::InsertImage {
                content_id,
                alt: alt.to_owned(),
            },
            now,
        );
    }

    /// `false` when the body holds no picture for the part, so nothing was changed.
    pub fn remove_image(&mut self, content_id: &ContentId, now: u64) -> bool {
        let at = self.projection().runs().find_map(|(at, run)| match run {
            postio_body::Run::Image {
                content_id: held, ..
            } if held == content_id => Some(at),
            _ => None,
        });
        let Some(at) = at else {
            return false;
        };
        self.select(at, at + 1);
        self.dispatch(EditIntent::DeleteForward(postio_body::Unit::Char), now);
        true
    }

    pub fn paste_html(&mut self, html: &str, now: u64) {
        self.dispatch(EditIntent::Paste(parse(html)), now);
    }

    pub fn paste_text(&mut self, text: &str, now: u64) {
        let lines = text
            .replace("\r\n", "\n")
            .split('\n')
            .map(|line| {
                Block::Paragraph(if line.is_empty() {
                    Vec::new()
                } else {
                    vec![Inline::Text(line.to_owned())]
                })
            })
            .collect();
        self.dispatch(EditIntent::Paste(Document { blocks: lines }), now);
    }

    /// Where the person's own words end: before the quoted message a reply carries, else the end.
    pub fn own_text_end(&self) -> u32 {
        use postio_body::projection::{AtomicKind, Run};
        let text = self.projection.text();
        let Some(quote) = self.projection.runs().find_map(|(start, run)| match run {
            Run::Atomic {
                kind: AtomicKind::Quoted,
                ..
            } => Some(start),
            _ => None,
        }) else {
            return text.chars().count() as u32;
        };
        let above: String = text.chars().take(quote as usize).collect();
        let own = postio_body::quote::without_attribution(&above).trim_end();
        own.chars().count() as u32
    }

    pub fn select_own_text(&mut self) {
        self.select(0, self.own_text_end());
    }

    pub fn insert_suggestion(&mut self, paragraphs: &[String], replacing: bool, now: u64) {
        self.dispatch(suggestion_paste(paragraphs, replacing), now);
    }

    pub fn paste_markdown(&mut self, markdown: &str, now: u64) {
        self.dispatch(
            EditIntent::Paste(postio_body::markdown::to_document(markdown)),
            now,
        );
    }

    pub fn remote_image_at_caret(&self) -> Option<postio_body::WebHref> {
        let (_, head) = self.selection_offsets();
        let remote = |at: u32| {
            self.projection.runs().find_map(|(start, run)| match run {
                postio_body::Run::RemoteImage { href, .. } if start == at => Some(href.clone()),
                _ => None,
            })
        };
        head.checked_sub(1)
            .and_then(remote)
            .or_else(|| remote(head))
    }

    pub fn code_language_at_caret(&self) -> Option<Option<postio_body::Language>> {
        match postio_body::block_at(&self.document.blocks, &self.selection.head.path)? {
            Block::Code { language, .. } => Some(language.clone()),
            _ => None,
        }
    }

    pub fn copy(&self) -> Option<(String, String)> {
        if self.selection.is_collapsed() {
            return None;
        }
        let fragment = slice(&self.document, &self.selection);
        Some((fragment.to_html(), fragment.to_text()))
    }

    pub fn set_preedit(&mut self, text: Option<&str>) {
        self.selection.preedit = text.filter(|text| !text.is_empty()).map(str::to_owned);
    }

    pub fn commit_preedit(&mut self, text: &str, now: u64) {
        self.dispatch(EditIntent::CommitPreedit(text.to_owned()), now);
        self.selection.preedit = None;
    }

    pub fn undo(&mut self) {
        self.step(true);
    }

    pub fn redo(&mut self) {
        self.step(false);
    }

    fn step(&mut self, back: bool) {
        if self.composing() {
            return;
        }
        let undone = if back {
            self.history.undo(&mut self.document)
        } else {
            self.history.redo(&mut self.document)
        };
        let Some(undone) = undone else {
            return;
        };
        self.last_edit = None;
        self.repaint(undone.changed);
        self.selection = undone.selection;
    }

    fn dispatch(&mut self, intent: EditIntent, now: u64) -> bool {
        let before = self.selection.clone();
        let applied = self.document.edit(&before, intent);
        let changed = !applied.changed.is_empty();
        if changed {
            self.record(&applied, before.clone(), now);
            self.repaint(applied.changed);
        }
        self.selection = applied.selection.clone();
        changed || applied.selection != before
    }

    fn record(&mut self, applied: &Applied, before: Selection, now: u64) {
        let step = EditStep::of(applied, &self.document, before);
        if self
            .last_edit
            .is_none_or(|last| now.saturating_sub(last) >= self.coalesce_ms)
        {
            self.history.seal();
        }
        self.history.record(step, applied.join);
        self.last_edit = Some(now);
    }

    fn repaint(&mut self, changed: BlockRange) {
        let old_text = (!self.escapes.is_empty()).then(|| self.projection.text());
        let patch = self.projection.patch(changed, &self.document);
        let blocks = changed.new_end - changed.start;
        if let Some(old) = old_text {
            let old: String = old
                .chars()
                .skip(patch.delete.start as usize)
                .take((patch.delete.end - patch.delete.start) as usize)
                .collect();
            self.escapes.shift(patch.delete.start, &old, &patch.insert);
        }
        self.push(patch, blocks);
    }

    fn push(&mut self, patch: Patch, blocks: u32) {
        let start16 = self.projection.utf16_of(patch.delete.start);
        let new_len16 = self.projection.utf16_of(self.projection.len());
        let inserted16 = patch.insert.encode_utf16().count() as u32;
        let following16 = new_len16 - start16 - inserted16;
        let end16 = self.utf16_len - following16;
        let restyle16 = self.projection.utf16_of(patch.restyle.start)
            ..self.projection.utf16_of(patch.restyle.end);
        self.utf16_len = new_len16;
        self.patches.push(BufferPatch {
            patch,
            blocks,
            utf16_delete: start16..end16,
            utf16_restyle: restyle16,
        });
    }

    fn show(&mut self, document: Document, at: Selection) {
        let old = self.projection.len();
        self.document = document;
        self.projection = project(&self.document, None);
        self.escapes = Escapes::default();
        let patch = Patch {
            delete: 0..old,
            insert: self.projection.text(),
            restyle: 0..self.projection.len(),
        };
        self.push(patch, 0);
        self.selection = at;
    }

    fn escape(&mut self, now: u64) -> bool {
        let head = self.selection.head.clone();
        let Some((text, escaped)) = self.typing_line(&Selection::caret(head.clone())) else {
            return false;
        };
        if !escape_before(&text, head.offset as usize, &escaped) {
            return false;
        }
        let at = |offset| DocPosition::new(head.path.clone(), offset);
        self.selection = Selection::range(at(head.offset - 2), at(head.offset - 1));
        self.dispatch(EditIntent::DeleteBackward(Unit::Char), now);
        let offset = self.projection.offset_of(&at(head.offset - 2));
        self.escapes.mark(offset);
        self.selection = Selection::caret(at(head.offset - 1));
        true
    }

    fn autolink(&mut self, now: u64) {
        let head = self.selection.head.clone();
        let Some((text, _)) = self.typing_line(&Selection::caret(head.clone())) else {
            return;
        };
        let Some((end, conversion)) = autolink_before(&text, head.offset as usize - 1) else {
            return;
        };
        self.selection = Selection::caret(DocPosition::new(head.path.clone(), end as u32));
        self.dispatch(EditIntent::Convert(conversion), now);
        self.selection = Selection::caret(head);
    }

    fn conversion(&self, typed: Typed) -> Option<postio_body::Conversion> {
        let (text, escaped) = self.typing_line(&self.selection)?;
        conversion_before(&text, self.selection.head.offset as usize, typed, &escaped)
    }

    fn typing_line(&self, selection: &Selection) -> Option<(String, Vec<usize>)> {
        if !typing_converts(&self.document, selection) {
            return None;
        }
        let caret = self.projection.offset_of(&selection.head);
        let line = self
            .projection
            .lines_in(caret..caret)
            .find(|line| line.path == selection.head.path)?;
        let range = line.text_start..line.text_start + line.len;
        let escaped = self.escapes.relative_within(range.clone());
        Some((self.projection.slice(range), escaped))
    }
}
