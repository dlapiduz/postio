use gtk::prelude::*;
use postio_body::Run;

use super::Inner;

pub(super) fn anchor(inner: &Inner, range: std::ops::Range<u32>) -> u32 {
    let objects: Vec<(u32, Run)> = inner
        .projection
        .borrow()
        .runs_in(range)
        .filter(|(_, run)| {
            matches!(
                run,
                Run::Image { .. }
                    | Run::RemoteImage { .. }
                    | Run::Prefix {
                        kind: postio_body::projection::PrefixKind::Task(_),
                        ..
                    }
                    | Run::Atomic {
                        kind: postio_body::projection::AtomicKind::Rule,
                        ..
                    }
            )
        })
        .map(|(at, run)| (at, run.clone()))
        .collect();
    let buffer = &inner.buffer;
    let mut made = 0;
    for (at, run) in objects {
        if buffer.iter_at_offset(at as i32).child_anchor().is_some() {
            continue;
        }
        let mut from = buffer.iter_at_offset(at as i32);
        let mut to = buffer.iter_at_offset(at as i32 + 1);
        buffer.delete(&mut from, &mut to);
        let mut here = buffer.iter_at_offset(at as i32);
        let anchor = buffer.create_child_anchor(&mut here);
        inner
            .view
            .add_child_at_anchor(&widget(inner, at, &run), &anchor);
        made += 1;
    }
    if made > 0 {
        fit_rules(inner);
    }
    made
}

pub(super) fn fit_rules(inner: &Inner) {
    let view = &inner.view;
    let width = view.visible_rect().width() - view.left_margin() - view.right_margin();
    let projection = inner.projection.borrow();
    for (at, run) in projection.runs() {
        if !matches!(
            run,
            Run::Atomic {
                kind: postio_body::projection::AtomicKind::Rule,
                ..
            }
        ) {
            continue;
        }
        let depth = projection
            .lines()
            .find(|line| line.start <= at && at <= line.text_start + line.len)
            .map_or(0, |line| line.style.list_depth.max(line.style.quote_depth));
        let Some(anchor) = inner.buffer.iter_at_offset(at as i32).child_anchor() else {
            continue;
        };
        for rule in anchor.widgets() {
            rule.set_size_request((width - super::render::INDENT * depth as i32).max(1), -1);
        }
    }
}

fn widget(inner: &Inner, at: u32, run: &Run) -> gtk::Widget {
    match run {
        Run::Prefix {
            kind: postio_body::projection::PrefixKind::Task(task),
            len,
        } => {
            let check = gtk::CheckButton::new();
            check.set_active(*task == postio_body::Task::Done);
            check.set_can_focus(false);
            check.add_css_class("postio-task-box");
            let title = postio_core::registry::get(postio_core::CommandId::ToggleTask).title;
            check.update_property(&[gtk::accessible::Property::Label(title)]);
            let me = inner.me.clone();
            let text = at + len;
            check.connect_toggled(move |_| {
                if let Some(inner) = me.upgrade() {
                    let item = inner.projection.borrow().position_of(text);
                    inner.dispatch_at(
                        postio_body::Selection::caret(item),
                        postio_body::EditIntent::ToggleTask,
                    );
                }
            });
            check.upcast()
        }
        Run::Image { content_id, alt } => {
            let picture = gtk::Picture::new();
            picture.set_can_shrink(true);
            picture.set_alternative_text(Some(alt));
            picture.add_css_class("postio-compose-image");
            if let Some((bytes, _)) = inner.source.resolve(content_id.as_str())
                && let Ok(texture) =
                    gtk::gdk::Texture::from_bytes(&gtk::glib::Bytes::from_owned(bytes))
            {
                picture.set_paintable(Some(&texture));
            }
            super::a11y::name_object(&picture, if alt.is_empty() { "Image" } else { alt });
            picture.upcast()
        }
        Run::RemoteImage { alt, href } => {
            let words = if alt.is_empty() { href.as_str() } else { alt };
            let chip = gtk::Label::new(Some(&format!("Image: {words}")));
            chip.add_css_class("postio-compose-remote-image");
            super::a11y::name_object(&chip, &format!("Image not downloaded: {words}"));
            chip.upcast()
        }
        _ => {
            let rule = gtk::Separator::new(gtk::Orientation::Horizontal);
            rule.set_margin_top(crate::widgets::space::S3);
            rule.set_margin_bottom(crate::widgets::space::S3);
            super::a11y::name_object(&rule, "Divider");
            rule.upcast()
        }
    }
}
