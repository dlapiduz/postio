use gtk::pango;
use gtk::prelude::*;
use postio_body::projection::CELL_GAP;
use postio_body::{Alignment, LineKind, Run};

use super::Inner;

/// Between a cell's words and its rules, either side.
pub(super) const CELL_PAD: i32 = 10;
/// Above and below a row's words, inside its rules.
pub(super) const ROW_PAD: i32 = 4;
const MIN_COLUMN: i32 = 48;

/// Where a table is drawn: the buffer offset each row's line starts at, and each column's width.
#[derive(Clone, Debug, Default)]
pub(super) struct Grid {
    pub rows: Vec<u32>,
    pub columns: Vec<i32>,
}

struct Measured {
    table: Vec<u32>,
    start: u32,
    end: u32,
    rows: Vec<u32>,
    columns: Vec<(i32, Alignment)>,
}

/// A table's columns are as wide as their widest words, so its tab stops are measured per table
/// and held in a tag of its own; the tags of the last pass are dropped first.
pub(super) fn refresh(inner: &Inner) {
    let tags = inner.buffer.tag_table();
    for tag in inner.table_tags.take() {
        tags.remove(&tag);
    }
    let measured = measure(inner);
    let mut grids = Vec::with_capacity(measured.len());
    for table in measured {
        let mut stops = pango::TabArray::new(table.columns.len() as i32, true);
        let mut left = 0;
        for (index, (width, alignment)) in table.columns.iter().enumerate() {
            let (align, at) = match alignment {
                Alignment::None | Alignment::Left => (pango::TabAlign::Left, left + CELL_PAD),
                Alignment::Right => (pango::TabAlign::Right, left + width - CELL_PAD),
                Alignment::Center => (pango::TabAlign::Center, left + width / 2),
            };
            stops.set_tab(index as i32, align, at);
            left += width;
        }
        let tag = gtk::TextTag::builder()
            .tabs(&stops)
            .pixels_above_lines(ROW_PAD)
            .pixels_below_lines(ROW_PAD)
            .wrap_mode(gtk::WrapMode::None)
            .build();
        tags.add(&tag);
        inner.buffer.apply_tag(
            &tag,
            &inner.buffer.iter_at_offset(table.start as i32),
            &inner.buffer.iter_at_offset(table.end as i32),
        );
        inner.table_tags.borrow_mut().push(tag);
        grids.push(Grid {
            rows: table.rows,
            columns: table.columns.iter().map(|(width, _)| *width).collect(),
        });
    }
    inner.tables.replace(grids);
}

fn measure(inner: &Inner) -> Vec<Measured> {
    let session = inner.session.borrow();
    let projection = session.projection();
    let mut out: Vec<Measured> = Vec::new();
    for line in projection.lines() {
        let LineKind::Cell {
            row,
            column,
            alignment,
        } = line.style.kind
        else {
            continue;
        };
        let table = line.path[..line.path.len() - 2].to_vec();
        if out.last().is_none_or(|last| last.table != table) {
            out.push(Measured {
                table,
                start: line.start,
                end: line.start,
                rows: Vec::new(),
                columns: Vec::new(),
            });
        }
        let measured = out.last_mut().expect("pushed above");
        if column == 0 {
            measured.rows.push(line.start);
        }
        let end = line.text_start + line.len;
        measured.end = end;
        let width = words_width(inner, projection, line.text_start..end, row == 0);
        let column = column as usize;
        if measured.columns.len() <= column {
            measured.columns.push((MIN_COLUMN, alignment));
        }
        let slot = &mut measured.columns[column].0;
        *slot = (*slot).max(width + 2 * CELL_PAD);
    }
    out
}

fn words_width(
    inner: &Inner,
    projection: &postio_body::Projection,
    range: std::ops::Range<u32>,
    header: bool,
) -> i32 {
    let text: String = projection
        .slice(range.clone())
        .chars()
        .filter(|c| *c != CELL_GAP)
        .collect();
    if text.is_empty() {
        return 0;
    }
    let layout = inner.view.create_pango_layout(Some(&text));
    let attributes = pango::AttrList::new();
    if header {
        attributes.insert(pango::AttrInt::new_weight(pango::Weight::Bold));
    }
    for (at, run) in projection.runs_in(range.clone()) {
        let Run::Text { marks, len } = run else {
            continue;
        };
        let from = at.saturating_sub(range.start);
        let to = (from + len).min(range.end - range.start);
        let byte = |chars: u32| {
            text.char_indices()
                .nth(chars as usize)
                .map_or(text.len(), |(index, _)| index) as u32
        };
        let span = |mut attribute: pango::Attribute| {
            attribute.set_start_index(byte(from));
            attribute.set_end_index(byte(to));
            attributes.insert(attribute);
        };
        if marks.strong {
            span(pango::AttrInt::new_weight(pango::Weight::Bold).upcast());
        }
        if marks.emphasis {
            span(pango::AttrInt::new_style(pango::Style::Italic).upcast());
        }
        if marks.code {
            span(pango::AttrString::new_family("monospace").upcast());
        }
    }
    layout.set_attributes(Some(&attributes));
    layout.pixel_size().0
}
