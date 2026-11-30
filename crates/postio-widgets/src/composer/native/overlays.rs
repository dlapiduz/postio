use gtk::glib;
use gtk::prelude::*;
use postio_body::{Block, LineKind};

use super::Inner;

const RULE_STEP: i32 = 24;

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
    let wanted = inner.projection.borrow().lines().any(|line| {
        line.style.kind == LineKind::Code
            || line.style.quote_depth > 0 && line.style.list_depth == 0
    });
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
    for old in inner.overlays.take() {
        inner.view.remove(&old);
    }
    let mut placed = Vec::new();
    code_labels(inner, &mut placed);
    empty_code_grounds(inner, &mut placed);
    quote_rules(inner, &mut placed);
    inner.overlays.replace(placed);
}

fn code_labels(inner: &Inner, placed: &mut Vec<gtk::Widget>) {
    let document = inner.document.borrow();
    let mut last = None;
    let firsts: Vec<(u32, String)> = inner
        .projection
        .borrow()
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
        let label = gtk::Label::new(Some(&language));
        label.add_css_class("dim-label");
        label.add_css_class("postio-code-language");
        let (y, _) = inner
            .view
            .line_yrange(&inner.buffer.iter_at_offset(start as i32));
        let (_, natural, _, _) = label.measure(gtk::Orientation::Horizontal, -1);
        inner
            .view
            .add_overlay(&label, (width - natural - RULE_STEP / 2).max(0), y);
        placed.push(label.upcast());
    }
}

// GTK skips drawing a paragraph with no characters, so its paragraph background
// too: an empty code line gets its ground from here instead.
fn empty_code_grounds(inner: &Inner, placed: &mut Vec<gtk::Widget>) {
    let width = inner.view.visible_rect().width();
    let buffer = &inner.buffer;
    for line in inner.projection.borrow().lines() {
        if line.style.kind != LineKind::Code {
            continue;
        }
        let mut row = buffer.iter_at_offset(line.start as i32);
        let end = (line.text_start + line.len) as i32;
        loop {
            if row.ends_line() || row.is_end() {
                let (y, height) = inner.view.line_yrange(&row);
                let ground = gtk::DrawingArea::new();
                ground.set_can_target(false);
                ground.set_size_request(width, height);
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
                inner.view.add_overlay(&ground, 0, y);
                placed.push(ground.upcast());
            }
            if !row.forward_line() || row.offset() > end {
                break;
            }
        }
    }
}

fn quote_rules(inner: &Inner, placed: &mut Vec<gtk::Widget>) {
    let mut spans: Vec<(u32, i32, i32)> = Vec::new();
    for line in inner.projection.borrow().lines() {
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
        let rule = gtk::Separator::new(gtk::Orientation::Vertical);
        rule.add_css_class("postio-quote-rule");
        rule.set_size_request(-1, bottom - top);
        inner
            .view
            .add_overlay(&rule, RULE_STEP * (depth as i32 - 1) + RULE_STEP / 2, top);
        placed.push(rule.upcast());
    }
}
