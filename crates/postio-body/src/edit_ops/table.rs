use std::rc::Rc;

use super::convert::ConversionKind;
use super::flat::{self, Atom, Cell};
use super::{EditIntent, Join, Outcome, tree};
use crate::document::{Alignment, Block, Table};
use crate::position::{DocPosition, Selection, cell_at, leaf_len};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableEdit {
    RowBelow,
    RowAbove,
    ColumnRight,
    ColumnLeft,
    DeleteRow,
    DeleteColumn,
    /// Aligning a column the way it already is clears its alignment.
    Align(Alignment),
    Delete,
}

struct Place {
    table: Vec<u32>,
    row: usize,
    column: usize,
}

impl Place {
    fn of(blocks: &[Block], at: &DocPosition) -> Option<Place> {
        let (_, row, column) = cell_at(blocks, &at.path)?;
        Some(Place {
            table: at.path[..at.path.len() - 2].to_vec(),
            row,
            column,
        })
    }

    fn caret(&self, row: usize, column: usize, offset: u32) -> Option<Outcome> {
        let mut path = self.table.clone();
        path.extend([row as u32, column as u32]);
        Outcome::at(DocPosition::new(path, offset), Join::New)
    }
}

pub(super) fn touches(blocks: &[Block], selection: &Selection) -> bool {
    cell_at(blocks, &selection.anchor.path).is_some()
        || cell_at(blocks, &selection.head.path).is_some()
}

/// A cell holds one line of inlines, so only what keeps it so runs here; anything that would
/// join, split or reshape a block is refused.
pub(super) fn in_cell(
    blocks: &mut Vec<Block>,
    selection: &Selection,
    intent: EditIntent,
) -> Option<Outcome> {
    let here = Place::of(blocks, &selection.head)?;
    let one_cell = selection.anchor.path == selection.head.path;
    let collapsed = selection.is_collapsed();
    let at = &selection.head;
    match intent {
        EditIntent::NextCell => next(blocks, &here),
        EditIntent::PreviousCell => previous(blocks, &here),
        EditIntent::Table(edit) => table_edit(blocks, &here, selection, edit),
        EditIntent::SplitBlock if collapsed => down(blocks, &here),
        _ if !one_cell => None,
        EditIntent::DeleteBackward(_) if collapsed && at.offset == 0 => None,
        EditIntent::DeleteForward(_)
            if collapsed && Some(at.offset) == leaf_len(blocks, &at.path) =>
        {
            None
        }
        EditIntent::Paste(ref pasted) if !matches!(pasted.blocks[..], [Block::Paragraph(_)]) => {
            None
        }
        EditIntent::Convert(ref conversion)
            if !matches!(
                conversion.kind,
                ConversionKind::Wrap { .. } | ConversionKind::Link { .. }
            ) =>
        {
            None
        }
        EditIntent::Insert(_)
        | EditIntent::DeleteBackward(_)
        | EditIntent::DeleteForward(_)
        | EditIntent::InsertBreak
        | EditIntent::ToggleMark(_)
        | EditIntent::SetLink(_)
        | EditIntent::InsertImage { .. }
        | EditIntent::ClearFormatting
        | EditIntent::Paste(_)
        | EditIntent::Convert(_)
        | EditIntent::CommitPreedit(_)
        | EditIntent::CancelPreedit => super::run_text(blocks, selection, intent),
        _ => None,
    }
}

fn table_of<'a>(blocks: &'a [Block], here: &Place) -> Option<&'a Table> {
    match crate::position::block_at(blocks, &here.table)? {
        Block::Table(table) => Some(table),
        _ => None,
    }
}

fn next(blocks: &mut Vec<Block>, here: &Place) -> Option<Outcome> {
    let table = table_of(blocks, here)?;
    let (width, height) = (table.width(), table.height());
    if here.column + 1 < width {
        return here.caret(here.row, here.column + 1, 0);
    }
    if here.row + 1 == height {
        tree::table_mut(blocks, &here.table)?.insert_row(height);
    }
    here.caret(here.row + 1, 0, 0)
}

fn previous(blocks: &mut [Block], here: &Place) -> Option<Outcome> {
    let table = table_of(blocks, here)?;
    let (row, column) = match (here.row, here.column) {
        (0, 0) => return None,
        (row, 0) => (row - 1, table.width() - 1),
        (row, column) => (row, column - 1),
    };
    let len = crate::position::inlines_len(table.cell(row, column)?);
    here.caret(row, column, len)
}

fn down(blocks: &mut Vec<Block>, here: &Place) -> Option<Outcome> {
    let table = table_of(blocks, here)?;
    let last = here.row + 1 == table.height();
    let empty = (0..table.width()).all(|c| table.cell(here.row, c).is_some_and(Vec::is_empty));
    if !last {
        return here.caret(here.row + 1, here.column, 0);
    }
    if here.row == 0 || !empty {
        tree::table_mut(blocks, &here.table)?.insert_row(here.row + 1);
        return here.caret(here.row + 1, here.column, 0);
    }
    tree::table_mut(blocks, &here.table)?.remove_row(here.row);
    let after = line_after(blocks, &here.table)?;
    Outcome::at(DocPosition::new(after, 0), Join::New)
}

/// An empty line to leave a table onto: the one after it, or a new one, so the words after the
/// table are never where the caret lands.
fn line_after(blocks: &mut Vec<Block>, table: &[u32]) -> Option<Vec<u32>> {
    let (parent, index) = tree::split(table)?;
    let siblings = tree::container_mut(blocks, parent)?;
    if !matches!(siblings.get(index + 1), Some(Block::Paragraph(inlines)) if inlines.is_empty()) {
        siblings.insert(index + 1, Block::Paragraph(Vec::new()));
    }
    Some(tree::join(parent, index + 1))
}

/// The block after a table, opening an empty paragraph when the table ends its container: a
/// table is never the last place a caret can reach.
fn after_table(blocks: &mut Vec<Block>, table: &[u32]) -> Option<Vec<u32>> {
    let (parent, index) = tree::split(table)?;
    let siblings = tree::container_mut(blocks, parent)?;
    let next = siblings.get(index + 1);
    if !next.is_some_and(tree::is_leaf) {
        siblings.insert(index + 1, Block::Paragraph(Vec::new()));
    }
    Some(tree::join(parent, index + 1))
}

fn table_edit(
    blocks: &mut Vec<Block>,
    here: &Place,
    selection: &Selection,
    edit: TableEdit,
) -> Option<Outcome> {
    let (row, column) = (here.row, here.column);
    let table = tree::table_mut(blocks, &here.table)?;
    match edit {
        TableEdit::RowBelow => {
            table.insert_row(row + 1);
            here.caret(row + 1, column, 0)
        }
        TableEdit::RowAbove => {
            table.insert_row(row);
            here.caret(row.max(1), column, 0)
        }
        TableEdit::ColumnRight => {
            table.insert_column(column + 1);
            here.caret(row, column + 1, 0)
        }
        TableEdit::ColumnLeft => {
            table.insert_column(column);
            here.caret(row, column, 0)
        }
        TableEdit::DeleteRow => {
            if !table.remove_row(row) {
                return to_paragraph(blocks, here);
            }
            here.caret(row.min(table.height() - 1), column, 0)
        }
        TableEdit::DeleteColumn => {
            if !table.remove_column(column) {
                return to_paragraph(blocks, here);
            }
            here.caret(row, column.min(table.width() - 1), 0)
        }
        TableEdit::Align(alignment) => {
            let current = table.alignments().get(column).copied()?;
            let next = if current == alignment {
                Alignment::None
            } else {
                alignment
            };
            table.set_alignment(column, next);
            Some(Outcome {
                selection: selection.clone(),
                join: Join::New,
            })
        }
        TableEdit::Delete => to_paragraph(blocks, here),
    }
}

fn to_paragraph(blocks: &mut Vec<Block>, here: &Place) -> Option<Outcome> {
    *tree::block_mut(blocks, &here.table)? = Block::Paragraph(Vec::new());
    Outcome::at(DocPosition::new(here.table.clone(), 0), Join::New)
}

pub(super) fn insert(blocks: &mut Vec<Block>, selection: &Selection) -> Option<Outcome> {
    if !selection.is_collapsed() {
        return None;
    }
    let path = selection.head.path.clone();
    let (parent, index) = tree::split(&path)?;
    let parent = parent.to_vec();
    let empty =
        matches!(tree::block_mut(blocks, &path)?, Block::Paragraph(inlines) if inlines.is_empty());
    let made = Block::Table(Table::new(
        vec![Alignment::None; 2],
        vec![Vec::new(); 2],
        vec![vec![Vec::new(); 2]],
    ));
    let siblings = tree::container_mut(blocks, &parent)?;
    let at = if empty {
        siblings[index] = made;
        index
    } else {
        siblings.insert(index + 1, made);
        index + 1
    };
    let table = tree::join(&parent, at);
    after_table(blocks, &table)?;
    let mut first = table;
    first.extend([0, 0]);
    Outcome::at(DocPosition::new(first, 0), Join::New)
}

/// The header row is the line above the delimiter row in the same block, else the paragraph
/// before it. The delimiter row has already been taken out of `path`'s block.
pub(super) fn from_delimiter_row(
    blocks: &mut Vec<Block>,
    path: &[u32],
    alignments: Vec<Alignment>,
) -> Option<Outcome> {
    let (parent, index) = tree::split(path)?;
    let parent = parent.to_vec();
    let own = tree::cells(blocks, path)?;
    let (source, header) = if own.is_empty() {
        let above = tree::join(&parent, index.checked_sub(1)?);
        if !matches!(
            crate::position::block_at(blocks, &above)?,
            Block::Paragraph(_)
        ) {
            return None;
        }
        (above.clone(), pipe_row(&tree::cells(blocks, &above)?)?)
    } else {
        if !matches!(
            crate::position::block_at(blocks, path)?,
            Block::Paragraph(_)
        ) {
            return None;
        }
        (path.to_vec(), pipe_row(&own)?)
    };
    if header.len() != alignments.len() {
        return None;
    }
    let width = alignments.len();
    let made = Block::Table(Table::new(
        alignments,
        header.iter().map(|cells| flat::build(cells)).collect(),
        vec![vec![Vec::new(); width]],
    ));
    if source != path {
        tree::container_mut(blocks, &parent)?.remove(index);
    }
    *tree::block_mut(blocks, &source)? = made;
    after_table(blocks, &source)?;
    let mut first = source;
    first.extend([1, 0]);
    Outcome::at(DocPosition::new(first, 0), Join::New)
}

/// GFM's row: an outer pipe on either side is optional, `\|` is a pipe inside a cell, and each
/// cell is trimmed. `None` for a line that has no unescaped pipe.
fn pipe_row(cells: &[Cell]) -> Option<Vec<Vec<Cell>>> {
    if cells.iter().any(|cell| cell.atom == Atom::Break) {
        return None;
    }
    let is_char = |cell: &Cell, c: char| cell.atom == Atom::Char(c);
    let mut row: Vec<Vec<Cell>> = vec![Vec::new()];
    let mut pipes = 0;
    let mut iter = cells.iter().peekable();
    while let Some(cell) = iter.next() {
        if is_char(cell, '\\') && iter.peek().is_some_and(|next| is_char(next, '|')) {
            let pipe = iter.next()?;
            row.last_mut()?.push(Cell {
                atom: Atom::Char('|'),
                marks: Rc::clone(&pipe.marks),
            });
        } else if is_char(cell, '|') {
            pipes += 1;
            row.push(Vec::new());
        } else {
            row.last_mut()?.push(cell.clone());
        }
    }
    if pipes == 0 {
        return None;
    }
    let blank = |cell: &Cell| matches!(cell.atom, Atom::Char(c) if c.is_whitespace());
    for cell in &mut row {
        let start = cell.iter().take_while(|c| blank(c)).count();
        cell.drain(..start);
        let end = cell.iter().rev().take_while(|c| blank(c)).count();
        cell.truncate(cell.len() - end);
    }
    let trimmed = |cells: &[Cell]| {
        let lead = cells.iter().take_while(|c| blank(c)).count();
        cells.get(lead).is_some_and(|c| is_char(c, '|'))
    };
    if trimmed(cells) && row.first().is_some_and(Vec::is_empty) {
        row.remove(0);
    }
    let ends_with_pipe = {
        let tail = cells.iter().rev().take_while(|c| blank(c)).count();
        let last = cells.len().checked_sub(tail + 1);
        let escaped = last
            .and_then(|i| i.checked_sub(1))
            .is_some_and(|i| is_char(&cells[i], '\\'));
        last.is_some_and(|i| is_char(&cells[i], '|')) && !escaped
    };
    if ends_with_pipe && row.last().is_some_and(Vec::is_empty) && !row.is_empty() {
        row.pop();
    }
    (!row.is_empty()).then_some(row)
}
