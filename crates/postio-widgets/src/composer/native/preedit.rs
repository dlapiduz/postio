use std::rc::Rc;

use gtk::prelude::*;

use super::Inner;

pub(super) fn wire(inner: &Rc<Inner>) {
    let weak = Rc::downgrade(inner);
    inner.view.connect_preedit_changed(move |_, preedit| {
        if let Some(inner) = weak.upgrade() {
            inner.session.borrow_mut().set_preedit(Some(preedit));
        }
    });
}

impl Inner {
    pub(super) fn composing(&self) -> bool {
        self.session.borrow().composing()
    }
}
