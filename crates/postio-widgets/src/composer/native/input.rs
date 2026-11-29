use std::rc::Rc;

use gtk::glib;
use gtk::prelude::*;
use postio_body::{DocPosition, EditIntent, Selection};
use postio_ui::editor::keys::{KeyEdit, key_edit};
use postio_ui::editor::markdown::{Typed, autolink_before, conversion_before, escape_before};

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
        if inner.key(edit) || !edit.falls_through() {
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
                .projection
                .borrow()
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
                let projection = inner.projection.borrow();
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
                } => self.typed(at, &text, committed),
                Pending::Deleted(range) => {
                    self.dispatch_at(range, EditIntent::DeleteForward(postio_body::Unit::Char));
                }
            }
        }
    }

    fn key(&self, edit: KeyEdit) -> bool {
        if edit == KeyEdit::SplitBlock
            && let Some(conversion) = self.conversion(Typed::Enter)
        {
            return self.dispatch(EditIntent::Convert(conversion));
        }
        self.dispatch(edit.intent())
    }

    fn typed(&self, at: DocPosition, text: &str, committed: bool) {
        let now = self.selection_now();
        let selection = if now.is_collapsed() && now.head == at {
            now
        } else {
            Selection::caret(at)
        };
        if committed {
            self.dispatch_at(selection, EditIntent::CommitPreedit(text.to_owned()));
            return;
        }
        let mut selection = Some(selection);
        for c in text.chars() {
            let intent = EditIntent::Insert(c.to_string());
            match selection.take() {
                Some(first) => self.dispatch_at(first, intent),
                None => self.dispatch(intent),
            };
            if self.escape() {
                continue;
            }
            if let Some(conversion) = self.conversion(Typed::Text) {
                self.dispatch(EditIntent::Convert(conversion));
            } else if c.is_whitespace() {
                self.autolink();
            }
        }
    }

    fn escape(&self) -> bool {
        let head = self.selection_now().head;
        let Some((text, escaped)) = self.typing_line(&Selection::caret(head.clone())) else {
            return false;
        };
        if !escape_before(&text, head.offset as usize, &escaped) {
            return false;
        }
        let at = |offset| DocPosition::new(head.path.clone(), offset);
        let backslash = Selection::range(at(head.offset - 2), at(head.offset - 1));
        self.dispatch_at(
            backslash,
            EditIntent::DeleteBackward(postio_body::Unit::Char),
        );
        let offset = self.projection.borrow().offset_of(&at(head.offset - 2));
        self.escapes.borrow_mut().mark(offset);
        let after_the_marker = Selection::caret(at(head.offset - 1));
        self.place(&after_the_marker);
        *self.selection.borrow_mut() = after_the_marker;
        true
    }

    fn autolink(&self) {
        let head = self.selection_now().head;
        let Some((text, _)) = self.typing_line(&Selection::caret(head.clone())) else {
            return;
        };
        let Some((end, conversion)) = autolink_before(&text, head.offset as usize - 1) else {
            return;
        };
        let address_end = Selection::caret(DocPosition::new(head.path.clone(), end as u32));
        self.dispatch_at(address_end, EditIntent::Convert(conversion));
        let after_the_space = Selection::caret(head);
        self.place(&after_the_space);
        *self.selection.borrow_mut() = after_the_space;
    }

    fn conversion(&self, typed: Typed) -> Option<postio_body::Conversion> {
        let selection = self.selection_now();
        let (text, escaped) = self.typing_line(&selection)?;
        conversion_before(&text, selection.head.offset as usize, typed, &escaped)
    }

    /// The caret's line, and the offsets in it a `\\` made literal.
    fn typing_line(&self, selection: &Selection) -> Option<(String, Vec<usize>)> {
        if !selection.is_collapsed()
            || postio_ui::editor::format::format_state(&self.document.borrow(), selection)
                .inline_code
        {
            return None;
        }
        let projection = self.projection.borrow();
        let line = projection
            .lines_in(projection.offset_of(&selection.head)..projection.offset_of(&selection.head))
            .find(|line| line.path == selection.head.path)?;
        let from = self.buffer.iter_at_offset(line.text_start as i32);
        let to = self
            .buffer
            .iter_at_offset((line.text_start + line.len) as i32);
        let escaped = self
            .escapes
            .borrow()
            .within(line.text_start..line.text_start + line.len);
        Some((self.buffer.slice(&from, &to, true).to_string(), escaped))
    }
}
