use gtk::glib;
use gtk::prelude::*;
use postio_body::projection::PrefixKind;
use postio_body::{EditIntent, Run, Selection, Task};

use super::Inner;

pub(super) fn queue(inner: &Inner) {
    let has_tasks = inner.projection.borrow().runs().any(|(_, run)| {
        matches!(
            run,
            Run::Prefix {
                kind: PrefixKind::Task(_),
                ..
            }
        )
    });
    if !has_tasks && inner.task_boxes.borrow().is_empty() || inner.boxes_queued.replace(true) {
        return;
    }
    let me = inner.me.clone();
    glib::idle_add_local_once(move || {
        if let Some(inner) = me.upgrade() {
            inner.boxes_queued.set(false);
            place(&inner);
        }
    });
}

fn place(inner: &Inner) {
    for old in inner.task_boxes.take() {
        inner.view.remove(&old);
    }
    let tasks: Vec<(u32, u32, Task)> = inner
        .projection
        .borrow()
        .runs()
        .filter_map(|(at, run)| match run {
            Run::Prefix {
                kind: PrefixKind::Task(task),
                len,
            } => Some((at, at + len, *task)),
            _ => None,
        })
        .collect();
    let title = postio_core::registry::get(postio_core::CommandId::ToggleTask).title;
    let mut boxes = Vec::with_capacity(tasks.len());
    for (at, text, task) in tasks {
        let check = gtk::CheckButton::new();
        check.set_active(task == Task::Done);
        check.set_can_focus(false);
        check.update_property(&[gtk::accessible::Property::Label(title)]);
        let where_ = inner
            .view
            .iter_location(&inner.buffer.iter_at_offset(at as i32));
        inner.view.add_overlay(&check, where_.x(), where_.y());
        let me = inner.me.clone();
        check.connect_toggled(move |_| {
            if let Some(inner) = me.upgrade() {
                let item = inner.projection.borrow().position_of(text);
                inner.dispatch_at(Selection::caret(item), EditIntent::ToggleTask);
            }
        });
        boxes.push(check);
    }
    inner.task_boxes.replace(boxes);
}
