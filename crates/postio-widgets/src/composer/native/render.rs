use std::ops::Range;

use gtk::prelude::*;
use postio_body::projection::AtomicKind;
use postio_body::{LineKind, Run};

use super::Inner;

pub(super) const INDENT: i32 = 24;
const READER_PARAGRAPH_MARGIN: i32 = 12;
const HEADING_SCALE: [f64; 6] = [1.6, 1.35, 1.2, 1.1, 1.0, 0.9];
pub(super) const GROUND_ON_EITHER_SCHEME: gtk::gdk::RGBA = gtk::gdk::RGBA::new(0.5, 0.5, 0.5, 0.12);

pub(super) fn tags() -> gtk::TextTagTable {
    let table = gtk::TextTagTable::new();
    let add = |tag: gtk::TextTag| {
        table.add(&tag);
    };
    add(gtk::TextTag::builder().name("strong").weight(700).build());
    add(gtk::TextTag::builder()
        .name("emphasis")
        .style(gtk::pango::Style::Italic)
        .build());
    let muted_ink = gtk::gdk::RGBA::new(0.5, 0.5, 0.5, 1.0);
    add(gtk::TextTag::builder()
        .name("strikethrough")
        .strikethrough(true)
        .foreground_rgba(&muted_ink)
        .build());
    add(gtk::TextTag::builder()
        .name("code")
        .family("monospace")
        .background_rgba(&GROUND_ON_EITHER_SCHEME)
        .build());
    add(gtk::TextTag::builder()
        .name("link")
        .underline(gtk::pango::Underline::Single)
        .build());
    for (index, scale) in HEADING_SCALE.iter().enumerate() {
        add(gtk::TextTag::builder()
            .name(format!("heading-{}", index + 1))
            .scale(*scale)
            .weight(700)
            .pixels_above_lines(8)
            .build());
    }
    add(gtk::TextTag::builder()
        .name("code-block")
        .family("monospace")
        .paragraph_background_rgba(&GROUND_ON_EITHER_SCHEME)
        .build());
    add(gtk::TextTag::builder()
        .name("prefix")
        .editable(false)
        .build());
    add(gtk::TextTag::builder()
        .name("quoted")
        .editable(false)
        .paragraph_background_rgba(&GROUND_ON_EITHER_SCHEME)
        .left_margin(INDENT / 2)
        .build());
    add(gtk::TextTag::builder()
        .name("quote-folded")
        .invisible(true)
        .build());
    add(gtk::TextTag::builder()
        .name("quote-fold-edge")
        .pixels_below_lines(super::overlays::FOLD_NOTICE_ROOM)
        .build());
    add(gtk::TextTag::builder().name("rule").editable(false).build());
    add(gtk::TextTag::builder()
        .name("table-header")
        .weight(700)
        .build());
    // Before `block-end`, which must win on a table's last row: a later tag outranks an earlier.
    add(gtk::TextTag::builder()
        .name("table-row")
        .pixels_above_lines(super::table::ROW_PAD)
        .pixels_below_lines(super::table::ROW_PAD)
        .build());

    add(gtk::TextTag::builder()
        .name("block-end")
        .pixels_below_lines(READER_PARAGRAPH_MARGIN)
        .build());
    for depth in 1..=6 {
        add(gtk::TextTag::builder()
            .name(format!("list-{depth}"))
            .left_margin(INDENT * depth)
            .indent(-INDENT)
            .build());
        add(gtk::TextTag::builder()
            .name(format!("quote-{depth}"))
            .left_margin(INDENT * depth)
            .build());
    }
    table
}

pub(super) fn retag(inner: &Inner, range: Range<u32>) -> u32 {
    let buffer = &inner.buffer;
    let session = inner.session.borrow();
    let projection = session.projection();
    let span = |from: u32, to: u32| {
        (
            buffer.iter_at_offset(from as i32),
            buffer.iter_at_offset(to as i32),
        )
    };
    let (start, end) = span(range.start, range.end);
    buffer.remove_all_tags(&start, &end);
    let mut applied = 0;
    let mut tag = |name: &str, from: u32, to: u32| {
        if from < to {
            let (a, b) = span(from, to);
            buffer.apply_tag_by_name(name, &a, &b);
            applied += 1;
        }
    };
    for (at, run) in projection.runs_in(range.clone()) {
        let to = at + run.len();
        match run {
            Run::Text { marks, .. } => {
                for (on, name) in [
                    (marks.strong, "strong"),
                    (marks.emphasis, "emphasis"),
                    (marks.strikethrough, "strikethrough"),
                    (marks.code, "code"),
                    (marks.link.is_some(), "link"),
                ] {
                    if on {
                        tag(name, at, to);
                    }
                }
            }
            Run::Prefix { .. } => tag("prefix", at, to),
            Run::Atomic { kind, .. } => match kind {
                AtomicKind::Quoted => {
                    tag("quoted", at, to);
                    if inner.quote_folded.get() {
                        let text: String = buffer
                            .slice(
                                &buffer.iter_at_offset(at as i32),
                                &buffer.iter_at_offset(to as i32),
                                true,
                            )
                            .into();
                        if let Some((from, _)) = super::quoted::held_back(&text) {
                            tag("quote-folded", at + from, to);
                            let mut line = buffer.iter_at_offset((at + from) as i32);
                            line.set_line_offset(0);
                            tag("quote-fold-edge", line.offset() as u32, at + from);
                        }
                    }
                }
                AtomicKind::Rule => tag("rule", at, to),
            },
            _ => {}
        }
    }
    for end in projection.block_ends_in(range.clone()) {
        let mut paragraph_attributes_are_read_from_its_start = buffer.iter_at_offset(end as i32);
        paragraph_attributes_are_read_from_its_start.set_line_offset(0);
        let from = paragraph_attributes_are_read_from_its_start.offset() as u32;
        tag("block-end", from, end.max(from + 1));
    }
    for line in projection.lines_in(range) {
        let end = line.text_start + line.len;
        match line.style.kind {
            LineKind::Heading(level) => tag(&format!("heading-{}", level.digit()), line.start, end),
            LineKind::Code => tag("code-block", line.start, end.max(line.start + 1)),
            LineKind::Cell { row, .. } => {
                tag("table-row", line.start, end.max(line.start + 1));
                if row == 0 {
                    tag("table-header", line.start, end);
                }
            }
            LineKind::Paragraph => {}
        }
        if line.style.list_depth > 0 {
            tag(
                &format!("list-{}", line.style.list_depth.min(6)),
                line.start,
                end.max(line.start + 1),
            );
        } else if line.style.quote_depth > 0 {
            tag(
                &format!("quote-{}", line.style.quote_depth.min(6)),
                line.start,
                end.max(line.start + 1),
            );
        }
    }
    drop(session);
    super::table::refresh(inner);
    super::overlays::queue(inner);
    applied
}
