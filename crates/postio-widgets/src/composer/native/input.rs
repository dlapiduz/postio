use std::rc::Rc;

use gtk::glib;
use gtk::prelude::*;
use postio_body::{DocPosition, Selection};
use postio_ui::editor::keys::key_edit;

use super::Inner;

pub(super) fn wire(inner: &Rc<Inner>) {
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let weak = Rc::downgrade(inner);
    keys.connect_key_pressed(move |_, key, _, state| {
        let Some(inner) = weak.upgrade() else {
            return glib::Propagation::Proceed;
        };
        // An open composition owns its keys: Return or Escape is the input method's to commit.
        if inner.composing() {
            return glib::Propagation::Proceed;
        }
        let key = match key {
            gtk::gdk::Key::ISO_Left_Tab => gtk::gdk::Key::Tab,
            gtk::gdk::Key::KP_Enter | gtk::gdk::Key::ISO_Enter => gtk::gdk::Key::Return,
            other => other,
        };
        let Some(edit) = crate::keys::chord(key, state).and_then(|chord| key_edit(&chord)) else {
            return glib::Propagation::Proceed;
        };
        if inner.edit(|session, now| session.key(edit, now)) || !edit.falls_through() {
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
    inner.view.add_controller(keys);

    let weak = Rc::downgrade(inner);
    inner
        .buffer
        .connect_insert_text(move |buffer, location, text| {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            if inner.patching.get() {
                return;
            }
            buffer.stop_signal_emission_by_name("insert-text");
            let at = inner
                .session
                .borrow()
                .projection()
                .position_of(location.offset() as u32);
            let committed = inner.composing();
            enqueue(
                &inner,
                Pending::Typed {
                    at,
                    text: text.to_owned(),
                    committed,
                },
            );
        });

    let weak = Rc::downgrade(inner);
    inner
        .buffer
        .connect_delete_range(move |buffer, start, end| {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            if inner.patching.get() {
                return;
            }
            buffer.stop_signal_emission_by_name("delete-range");
            let range = {
                let session = inner.session.borrow();
                let projection = session.projection();
                Selection::range(
                    projection.position_of(start.offset() as u32),
                    projection.position_of(end.offset() as u32),
                )
            };
            if !range.is_collapsed() {
                enqueue(&inner, Pending::Deleted(range));
            }
        });

    super::preedit::wire(inner);
}

/// Writing the buffer inside its own handlers re-enters an input method's commit, which crashed
/// GTK, so text and deletions queue in order and run before the next event.
pub(super) enum Pending {
    Typed {
        at: DocPosition,
        text: String,
        committed: bool,
    },
    Deleted(Selection),
}

fn enqueue(inner: &Rc<Inner>, item: Pending) {
    let mut pending = inner.pending.borrow_mut();
    if let (
        Some(Pending::Typed { at, text, .. }),
        Pending::Typed {
            at: next,
            text: more,
            ..
        },
    ) = (pending.last_mut(), &item)
        && at == next
    {
        text.push_str(more);
        return;
    }
    let first = pending.is_empty();
    pending.push(item);
    drop(pending);
    if first {
        let weak = Rc::downgrade(inner);
        glib::idle_add_local_full(glib::Priority::HIGH, move || {
            if let Some(inner) = weak.upgrade() {
                inner.flush();
            }
            glib::ControlFlow::Break
        });
    }
}

impl Inner {
    pub(super) fn flush(&self) {
        let items = std::mem::take(&mut *self.pending.borrow_mut());
        for item in items {
            match item {
                Pending::Typed {
                    at,
                    text,
                    committed,
                } => self.edit(|session, now| {
                    let offset = session.projection().offset_of(&at);
                    session.select(offset, offset);
                    if committed {
                        session.commit_preedit(&text, now);
                    } else {
                        session.typed(&text, now);
                    }
                }),
                Pending::Deleted(range) => self.edit(|session, now| {
                    let from = session.projection().offset_of(&range.anchor);
                    let to = session.projection().offset_of(&range.head);
                    session.replace(from, to, "", now);
                }),
            }
        }
    }
}
