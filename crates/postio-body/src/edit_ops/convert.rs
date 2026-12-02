use std::rc::Rc;

use super::flat::{self, Cell, MarkSet};
use super::marks::with;
use super::{BlockKind, Join, Mark, Outcome, blocks, lists, tree};
use crate::document::{Alignment, Block, HeadingLevel, Href, Language, ListKind, Task};
use crate::position::{DocPosition, Selection, block_at};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conversion {
    pub trigger_len: u32,
    pub kind: ConversionKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConversionKind {
    Heading(HeadingLevel),
    List(ListKind),
    Task(Task),
    Quote,
    Rule,
    Setext(HeadingLevel),
    CodeBlock(Option<Language>),
    Wrap {
        marks: Vec<Mark>,
        marker_len: u32,
    },
    Link {
        href: Href,
        label: (u32, u32),
    },
    /// A delimiter row, one alignment per column.
    Table(Vec<Alignment>),
}

pub(super) fn convert(
    blocks: &mut Vec<Block>,
    selection: &Selection,
    conversion: Conversion,
) -> Option<Outcome> {
    if !selection.is_collapsed() || conversion.trigger_len > selection.head.offset {
        return None;
    }
    let at = selection.head.clone();
    let to = at.offset as usize;
    let from = to - conversion.trigger_len as usize;
    let start = DocPosition::new(at.path.clone(), from as u32);
    match conversion.kind {
        ConversionKind::Wrap { marks, marker_len } => {
            let width = marker_len as usize;
            if to - from <= 2 * width {
                return None;
            }
            let left = tree::edit_cells(blocks, &at.path, |cells| {
                cells.drain(to - width..to);
                cells.drain(from..from + width);
                for cell in &mut cells[from..to - 2 * width] {
                    let mut next = MarkSet::clone(&cell.marks);
                    for mark in &marks {
                        next = with(next, *mark, true);
                    }
                    cell.marks = Rc::new(next);
                }
                MarkSet::clone(&cells[to - 2 * width - 1].marks)
            })?;
            let after = marks
                .iter()
                .fold(left, |marks, mark| with(marks, *mark, false));
            let caret = DocPosition::new(at.path, (to - 2 * width) as u32);
            Some(continuing(caret, after))
        }
        ConversionKind::Link { href, label } => {
            let (label_at, label_len) = (label.0 as usize, label.1 as usize);
            let left = tree::edit_cells(blocks, &at.path, |cells| {
                let linked: Vec<Cell> = cells[from + label_at..from + label_at + label_len]
                    .iter()
                    .map(|cell| Cell {
                        atom: cell.atom.clone(),
                        marks: Rc::new(MarkSet {
                            link: Some(href.clone()),
                            ..MarkSet::clone(&cell.marks)
                        }),
                    })
                    .collect();
                let marks = linked.last().map(|cell| MarkSet::clone(&cell.marks));
                cells.splice(from..to, linked);
                marks
            })??;
            let caret = DocPosition::new(at.path, (from + label_len) as u32);
            Some(continuing(caret, MarkSet { link: None, ..left }))
        }
        kind => {
            tree::edit_cells(blocks, &at.path, |cells| {
                cells.drain(from..to);
            })?;
            let here = Selection::caret(start.clone());
            block_conversion(blocks, &here, kind)
        }
    }
}

fn continuing(caret: DocPosition, marks: MarkSet) -> Outcome {
    Outcome {
        selection: Selection {
            marks: Some(marks),
            ..Selection::caret(caret)
        },
        join: Join::New,
    }
}

fn block_conversion(
    blocks: &mut Vec<Block>,
    here: &Selection,
    kind: ConversionKind,
) -> Option<Outcome> {
    let path = here.head.path.clone();
    let as_list = |kind: ConversionKind| match kind {
        ConversionKind::List(ListKind::Bullet) => Some(BlockKind::BulletList),
        ConversionKind::List(ListKind::Ordered { .. }) => Some(BlockKind::NumberedList),
        ConversionKind::Task(_) => Some(BlockKind::TaskList),
        _ => None,
    };
    match kind {
        ConversionKind::Heading(level) => {
            let block = tree::block_mut(blocks, &path)?;
            let cells = flat::of_block(block)?;
            let mut heading = Block::Heading {
                level,
                inlines: Vec::new(),
            };
            flat::set_block(&mut heading, &cells);
            *block = heading;
            Outcome::at(here.head.clone(), Join::New)
        }
        ConversionKind::Quote => blocks::wrap_in(blocks, here, BlockKind::Quote),
        ConversionKind::Task(task) if boxless_bullet_item(blocks, &path) => {
            let (list, item) = lists::enclosing_item(blocks, &path)?;
            let Block::List { items, .. } = tree::block_mut(blocks, &list)? else {
                return None;
            };
            items[item].task = Some(task);
            Outcome::at(here.head.clone(), Join::New)
        }
        ConversionKind::List(_) | ConversionKind::Task(_) => {
            let wanted = as_list(kind.clone())?;
            if let Some((list, _)) = lists::enclosing_item(blocks, &path)
                && blocks::is_kind(block_at(blocks, &list)?, wanted)
            {
                return None;
            }
            let outcome = blocks::wrap_in(blocks, here, wanted)?;
            let (list, item) = lists::enclosing_item(blocks, &outcome.selection.head.path)?;
            let Block::List { kind: made, items } = tree::block_mut(blocks, &list)? else {
                return None;
            };
            match kind {
                ConversionKind::List(ordered @ ListKind::Ordered { .. }) => *made = ordered,
                ConversionKind::Task(task) => items[item].task = Some(task),
                _ => {}
            }
            Some(outcome)
        }
        ConversionKind::Rule => blocks::insert_rule(blocks, here),
        ConversionKind::CodeBlock(language) => {
            let block = tree::block_mut(blocks, &path)?;
            let text = flat::plain_text(&flat::of_block(block)?);
            *block = Block::Code { language, text };
            Outcome::at(DocPosition::new(path, 0), Join::New)
        }
        ConversionKind::Setext(level) => {
            let (parent, index) = tree::split(&path)?;
            let parent = parent.to_vec();
            if flat::of_block(block_at(blocks, &path)?)?.is_empty() {
                return heading_above(blocks, &parent, index, level);
            }
            let block = tree::block_mut(blocks, &path)?;
            let cells = flat::of_block(block)?;
            let mut heading = Block::Heading {
                level,
                inlines: Vec::new(),
            };
            flat::set_block(&mut heading, &cells);
            *block = heading;
            tree::container_mut(blocks, &parent)?.insert(index + 1, Block::Paragraph(Vec::new()));
            Outcome::at(
                DocPosition::new(tree::join(&parent, index + 1), 0),
                Join::New,
            )
        }
        ConversionKind::Table(alignments) => {
            super::table::from_delimiter_row(blocks, &path, alignments)
        }
        ConversionKind::Wrap { .. } | ConversionKind::Link { .. } => None,
    }
}

fn boxless_bullet_item(blocks: &[Block], path: &[u32]) -> bool {
    let Some((container, 0)) = tree::split(path) else {
        return false;
    };
    let Some(tree::Owner::Item { list, item }) = tree::owner(blocks, container) else {
        return false;
    };
    matches!(
        block_at(blocks, &list),
        Some(Block::List { kind: ListKind::Bullet, items }) if items[item].task.is_none()
    )
}

fn heading_above(
    blocks: &mut Vec<Block>,
    parent: &[u32],
    index: usize,
    level: HeadingLevel,
) -> Option<Outcome> {
    let above = tree::join(parent, index.checked_sub(1)?);
    let block = tree::block_mut(blocks, &above)?;
    let cells = flat::of_block(block)?;
    let one_line = matches!(block, Block::Paragraph(_))
        && !cells.is_empty()
        && cells.iter().all(|cell| cell.atom != flat::Atom::Break);
    if !one_line {
        return None;
    }
    let mut heading = Block::Heading {
        level,
        inlines: Vec::new(),
    };
    flat::set_block(&mut heading, &cells);
    *block = heading;
    Outcome::at(DocPosition::new(tree::join(parent, index), 0), Join::New)
}
