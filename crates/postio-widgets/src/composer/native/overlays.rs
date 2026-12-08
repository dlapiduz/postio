use gtk::glib;
use gtk::prelude::*;
use postio_body::projection::AtomicKind;
use postio_body::{Block, LineKind, Run};

use super::Inner;

const RULE_STEP: i32 = 24;
pub(super) const FOLD_NOTICE_ROOM: i32 = 36;

pub(super) fn wire(inner: &Inner) {
    let me = inner.me.clone();
    inner
        .view
        .connect_notify_local(Some("hadjustment"), move |view, _| {
            let Some(across) = view.hadjustment() else {
                return;
            };
            let me = me.clone();
            across.connect_page_size_notify(move |_| {
                if let Some(inner) = me.upgrade() {
                    super::image::fit_rules(&inner);
                    queue(&inner);
                }
            });
        });
}

pub(super) fn queue(inner: &Inner) {
    let wanted = !inner.tables.borrow().is_empty()
        || inner.session.borrow().projection().lines().any(|line| {
            line.style.kind == LineKind::Code
                || line.style.quote_depth > 0 && line.style.list_depth == 0
        })
        || inner.quote_folded.get();
    if !wanted && inner.overlays.borrow().is_empty() || inner.overlays_queued.replace(true) {
        return;
    }
    let me = inner.me.clone();
    glib::idle_add_local_once(move || {
        if let Some(inner) = me.upgrade() {
            inner.overlays_queued.set(false);
            place(&inner);
        }
    });
}

fn place(inner: &Inner) {
    let mut overlays = Overlays {
        inner,
        spare: inner.overlays.take(),
        shown: Vec::new(),
    };
    code_labels(&mut overlays);
    empty_code_grounds(&mut overlays);
    quote_rules(&mut overlays);
    quote_fold_notices(&mut overlays);
    table_grids(&mut overlays);
    for spare in &overlays.spare {
        spare.set_visible(false);
    }
    let Overlays {
        mut shown, spare, ..
    } = overlays;
    shown.extend(spare);
    inner.overlays.replace(shown);
}

struct Overlays<'a> {
    inner: &'a Inner,
    spare: Vec<gtk::Widget>,
    shown: Vec<gtk::Widget>,
}

impl Overlays<'_> {
    fn reuse<W: IsA<gtk::Widget>>(&mut self, class: &str, make: impl FnOnce() -> W) -> W {
        let same = |spare: &gtk::Widget| spare.is::<W>() && spare.has_css_class(class);
        match self.spare.iter().position(same) {
            Some(at) => self.spare.remove(at).downcast().expect("checked its type"),
            None => {
                let made = make();
                made.add_css_class(class);
                made
            }
        }
    }

    fn show(&mut self, widget: &impl IsA<gtk::Widget>, x: i32, y: i32) {
        if widget.parent().is_some() {
            self.inner.view.move_overlay(widget, x, y);
        } else {
            self.inner.view.add_overlay(widget, x, y);
        }
        widget.set_visible(true);
        self.shown.push(widget.clone().upcast());
    }
}

fn code_labels(overlays: &mut Overlays) {
    let inner = overlays.inner;
    let session = inner.session.borrow();
    let document = session.document();
    let mut last = None;
    let firsts: Vec<(u32, String)> = session
        .projection()
        .lines()
        .filter(|line| line.style.kind == LineKind::Code)
        .filter_map(|line| {
            let first = last.as_ref() != Some(&line.path);
            last = Some(line.path.clone());
            let Some(Block::Code {
                language: Some(language),
                ..
            }) = postio_body::block_at(&document.blocks, &line.path)
            else {
                return None;
            };
            first.then(|| (line.start, language.as_str().to_owned()))
        })
        .collect();
    let width = inner.view.visible_rect().width();
    for (start, language) in firsts {
        let label = overlays.reuse("postio-code-language", || {
            let label = gtk::Label::new(None);
            label.add_css_class("dim-label");
            label
        });
        label.set_label(&language);
        let (y, _) = inner
            .view
            .line_yrange(&inner.buffer.iter_at_offset(start as i32));
        let (_, natural, _, _) = label.measure(gtk::Orientation::Horizontal, -1);
        overlays.show(&label, (width - natural - RULE_STEP / 2).max(0), y);
    }
}

fn empty_code_grounds(overlays: &mut Overlays) {
    let inner = overlays.inner;
    let width = inner.view.visible_rect().width();
    let buffer = &inner.buffer;
    for line in inner.session.borrow().projection().lines() {
        if line.style.kind != LineKind::Code {
            continue;
        }
        let mut row = buffer.iter_at_offset(line.start as i32);
        let end = (line.text_start + line.len) as i32;
        loop {
            if row.ends_line() || row.is_end() {
                let (y, height) = inner.view.line_yrange(&row);
                let ground = overlays.reuse("postio-code-ground", || {
                    let ground = gtk::DrawingArea::new();
                    ground.set_can_target(false);
                    ground.set_draw_func(|_, cairo, width, height| {
                        let ground = super::render::GROUND_ON_EITHER_SCHEME;
                        cairo.set_source_rgba(
                            ground.red().into(),
                            ground.green().into(),
                            ground.blue().into(),
                            ground.alpha().into(),
                        );
                        cairo.rectangle(0.0, 0.0, width.into(), height.into());
                        let _ = cairo.fill();
                    });
                    ground
                });
                ground.set_size_request(width, height);
                overlays.show(&ground, 0, y);
            }
            if !row.forward_line() || row.offset() > end {
                break;
            }
        }
    }
}

fn quote_rules(overlays: &mut Overlays) {
    let inner = overlays.inner;
    let mut spans: Vec<(u32, i32, i32)> = Vec::new();
    for line in inner.session.borrow().projection().lines() {
        if line.style.list_depth > 0 {
            continue;
        }
        let (y, height) = inner
            .view
            .line_yrange(&inner.buffer.iter_at_offset(line.start as i32));
        for depth in 1..=line.style.quote_depth.min(6) {
            match spans
                .iter_mut()
                .rev()
                .find(|(level, _, end)| *level == depth && *end == y)
            {
                Some(span) => span.2 = y + height,
                None => spans.push((depth, y, y + height)),
            }
        }
    }
    for (depth, top, bottom) in spans {
        let rule = overlays.reuse("postio-quote-rule", || {
            gtk::Separator::new(gtk::Orientation::Vertical)
        });
        rule.set_size_request(-1, bottom - top);
        overlays.show(&rule, RULE_STEP * (depth as i32 - 1) + RULE_STEP / 2, top);
    }
}

fn quote_fold_notices(overlays: &mut Overlays) {
    let inner = overlays.inner;
    if !inner.quote_folded.get() {
        return;
    }
    let buffer = &inner.buffer;
    let held: Vec<(u32, usize)> = inner
        .session
        .borrow()
        .projection()
        .runs()
        .filter(|(_, run)| {
            matches!(
                run,
                Run::Atomic {
                    kind: AtomicKind::Quoted,
                    ..
                }
            )
        })
        .map(|(at, run)| (at, at + run.len()))
        .filter_map(|(at, to)| {
            let text: String = buffer
                .slice(
                    &buffer.iter_at_offset(at as i32),
                    &buffer.iter_at_offset(to as i32),
                    true,
                )
                .into();
            super::quoted::held_back(&text).map(|(from, count)| (at + from, count))
        })
        .collect();
    for (at, count) in held {
        let start = buffer.iter_at_offset(at as i32);
        let (y, height) = inner.view.line_yrange(&start);
        let notice = overlays.reuse("postio-quote-fold", || {
            let button = gtk::Button::new();
            button.set_halign(gtk::Align::Start);
            let me = inner.me.clone();
            button.connect_clicked(move |_| {
                if let Some(inner) = me.upgrade() {
                    inner.fold(false);
                }
            });
            button
        });
        let words = postio_ui::compose::quote_fold_notice(count);
        let line = gtk::Box::new(gtk::Orientation::Horizontal, crate::widgets::space::S2);
        line.append(&gtk::Label::new(Some(&words)));
        if let Some(key) = inner.quote_fold_key.borrow().as_deref() {
            line.append(&crate::widgets::keyhint::cap(key));
        }
        notice.set_child(Some(&line));
        notice.update_property(&[gtk::accessible::Property::Label(&format!(
            "{words}. Show the whole quote"
        ))]);
        let mut line_start = start;
        line_start.set_line_offset(0);
        let x = inner.view.iter_location(&line_start).x();
        overlays.show(&notice, x, y + height - FOLD_NOTICE_ROOM);
    }
}

/// The rules around and between a table's cells, and the header's ground. Drawn over the text,
/// so the ground is the faint one the code blocks use.
fn table_grids(overlays: &mut Overlays) {
    let inner = overlays.inner;
    let grids = inner.tables.borrow().clone();
    let buffer = &inner.buffer;
    for grid in grids {
        let Some(&first) = grid.rows.first() else {
            continue;
        };
        let start = buffer.iter_at_offset(first as i32);
        let left = inner.view.iter_location(&start).x();
        let top = inner.view.line_yrange(&start).0;
        let mut edges: Vec<i32> = grid
            .rows
            .iter()
            .map(|row| {
                inner
                    .view
                    .line_yrange(&buffer.iter_at_offset(*row as i32))
                    .0
                    - top
            })
            .collect();
        let last = buffer.iter_at_offset(*grid.rows.last().expect("checked") as i32);
        let words = inner.view.iter_location(&last);
        edges.push(words.y() + words.height() + super::table::ROW_PAD - top);
        let mut columns = vec![0];
        for width in &grid.columns {
            columns.push(columns.last().expect("one at least") + width);
        }
        let (width, height) = (
            *columns.last().expect("one at least"),
            *edges.last().expect("rows"),
        );
        let area = overlays.reuse("postio-table-grid", || {
            let area = gtk::DrawingArea::new();
            area.set_can_target(false);
            area
        });
        area.set_draw_func(move |area, cairo, _, _| {
            let ink = area.color();
            let ground = super::render::GROUND_ON_EITHER_SCHEME;
            cairo.set_source_rgba(
                ground.red().into(),
                ground.green().into(),
                ground.blue().into(),
                ground.alpha().into(),
            );
            cairo.rectangle(0.0, 0.0, width.into(), edges[1].into());
            let _ = cairo.fill();
            cairo.set_source_rgba(ink.red().into(), ink.green().into(), ink.blue().into(), 0.3);
            cairo.set_line_width(1.0);
            let last = |at: i32, end: i32| f64::from(at.min(end - 1)) + 0.5;
            for y in &edges {
                cairo.move_to(0.0, last(*y, height));
                cairo.line_to(width.into(), last(*y, height));
            }
            for x in &columns {
                cairo.move_to(last(*x, width), 0.0);
                cairo.line_to(last(*x, width), height.into());
            }
            let _ = cairo.stroke();
        });
        area.set_size_request(width, height);
        area.queue_draw();
        overlays.show(&area, left, top);
    }
}
