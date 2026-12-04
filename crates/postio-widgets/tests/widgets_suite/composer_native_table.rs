use gtk::gdk;
use gtk::prelude::*;
use postio_body::{Alignment, Block, Document, Inline, Table};

use postio_widgets::composer::surface::ComposerSurface;

use super::composer_native_input::{Shown, shown};
use super::storyboard_support::until;

const NONE: gdk::ModifierType = gdk::ModifierType::empty();

fn typed_table() -> Shown {
    let shown = shown(Document {
        blocks: vec![Block::Paragraph(vec![])],
    });
    shown.window.set_default_size(900, 400);
    shown.at(&[0], 0);
    shown.type_text("| Item | Qty |");
    shown.press(gdk::Key::Return, NONE);
    shown.type_text("|---|--:|");
    shown.press(gdk::Key::Return, NONE);
    for (index, word) in ["milk", "12", "eggs", "6"].into_iter().enumerate() {
        if index > 0 {
            shown.press(gdk::Key::Tab, NONE);
        }
        shown.type_text(word);
    }
    shown
}

fn cell(s: &str) -> Vec<Inline> {
    vec![Inline::Text(s.into())]
}

pub fn the_typed_rows_become_a_table_that_tab_walks() {
    let shown = typed_table();
    assert_eq!(
        shown.surface.document().blocks[0],
        Block::Table(Table::new(
            vec![Alignment::None, Alignment::Right],
            vec![cell("Item"), cell("Qty")],
            vec![
                vec![cell("milk"), cell("12")],
                vec![cell("eggs"), cell("6")]
            ],
        ))
    );
    shown.assert_in_step();
}

/// Where each cell's words start and end on screen, by row.
fn cell_edges(shown: &Shown) -> Vec<Vec<(i32, i32)>> {
    let view = shown.surface.view();
    let buffer = view.buffer();
    let text = shown.text();
    let rows: Vec<&str> = text.split('\n').take(3).collect();
    let mut at = 0;
    let mut out = Vec::new();
    for row in rows {
        let mut edges = Vec::new();
        let mut offset = at;
        for cell in row.split('\t').skip(1) {
            let start = offset + 1;
            let end = start + cell.chars().count() as i32;
            let x = |o: i32| view.iter_location(&buffer.iter_at_offset(o)).x();
            edges.push((x(start), x(end)));
            offset = end;
        }
        out.push(edges);
        at += row.chars().count() as i32 + 1;
    }
    out
}

pub fn the_columns_line_up_and_qty_is_right_aligned() {
    let shown = typed_table();
    let edges = cell_edges(&shown);
    let starts: Vec<i32> = edges.iter().map(|row| row[0].0).collect();
    assert!(
        starts.windows(2).all(|w| w[0] == w[1]),
        "the first column starts at one x: {starts:?}"
    );
    let ends: Vec<i32> = edges.iter().map(|row| row[1].1).collect();
    assert!(
        ends.windows(2).all(|w| (w[0] - w[1]).abs() <= 1),
        "Qty, 12 and 6 end at one x: {ends:?}"
    );
    let widest = edges.iter().map(|row| row[0].1).max().unwrap();
    let second = edges.iter().map(|row| row[1].0).min().unwrap();
    assert!(
        second > widest,
        "the second column clears the first's widest words ({second} > {widest})"
    );
}

pub fn the_header_is_bold_and_a_grid_is_drawn_around_the_cells() {
    let shown = typed_table();
    let view = shown.surface.view();
    let buffer = view.buffer();
    let weight = |offset: i32| {
        buffer
            .iter_at_offset(offset)
            .tags()
            .iter()
            .filter(|tag| tag.is_weight_set())
            .map(|tag| tag.weight())
            .max()
            .unwrap_or(400)
    };
    assert!(weight(2) >= 700, "the header's words are bold");
    assert!(weight(12) < 700, "a body cell's are not");
    let grid = || {
        let children =
            |w: &gtk::Widget| std::iter::successors(w.first_child(), |c| c.next_sibling());
        children(view.upcast_ref())
            .flat_map(|layer| children(&layer).collect::<Vec<_>>())
            .find(|w| w.has_css_class("postio-table-grid") && w.is_visible())
    };
    let window_y = |y: i32| {
        view.buffer_to_window_coords(gtk::TextWindowType::Widget, 0, y)
            .1
    };
    let spans = || {
        let first = view.line_yrange(&buffer.iter_at_line(0).unwrap());
        let last = view.line_yrange(&buffer.iter_at_line(2).unwrap());
        let words = view.iter_location(&buffer.iter_at_line(2).unwrap());
        let (top, words_bottom, line_bottom) = (
            window_y(first.0),
            window_y(words.y() + words.height()),
            window_y(last.0 + last.1),
        );
        let bounds = grid()?.compute_bounds(view)?;
        let (grid_top, grid_bottom) = (bounds.y() as i32, bounds.bottom_right().y() as i32);
        let after = window_y(view.iter_location(&buffer.iter_at_line(3).unwrap()).y());
        let fits = (grid_top - top).abs() <= 1
            && grid_bottom > words_bottom
            && grid_bottom <= line_bottom
            && after - grid_bottom >= 8;
        Some((
            fits,
            format!("{grid_top}..{grid_bottom} against {top}..{words_bottom}, next at {after}"),
        ))
    };
    assert!(
        until(|| spans().is_some_and(|(fits, _)| fits)),
        "the grid spans the three rows' words and keeps a block's margin from the next: {:?}",
        spans()
    );
}
