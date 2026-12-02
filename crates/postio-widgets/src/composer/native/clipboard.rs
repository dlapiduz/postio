use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use postio_body::EditIntent;

use super::Inner;

const HTML: &str = "text/html";

pub(super) fn wire(inner: &Rc<Inner>) {
    let weak = Rc::downgrade(inner);
    inner.view.connect_copy_clipboard(move |view| {
        view.stop_signal_emission_by_name("copy-clipboard");
        if let Some(inner) = weak.upgrade() {
            inner.copy();
        }
    });
    let weak = Rc::downgrade(inner);
    inner.view.connect_cut_clipboard(move |view| {
        view.stop_signal_emission_by_name("cut-clipboard");
        if let Some(inner) = weak.upgrade()
            && inner.copy()
        {
            inner.edit(|session, now| {
                session.edit(EditIntent::DeleteForward(postio_body::Unit::Char), now)
            });
        }
    });
    let weak = Rc::downgrade(inner);
    inner.view.connect_paste_clipboard(move |view| {
        view.stop_signal_emission_by_name("paste-clipboard");
        if let Some(inner) = weak.upgrade() {
            paste(&inner);
        }
    });
}

impl Inner {
    fn copy(&self) -> bool {
        let Some((html, text)) = self.session.borrow().copy() else {
            return false;
        };
        let html = glib::Bytes::from_owned(html.into_bytes());
        let provider = gdk::ContentProvider::new_union(&[
            gdk::ContentProvider::for_bytes(HTML, &html),
            gdk::ContentProvider::for_value(&text.to_value()),
        ]);
        self.view.clipboard().set_content(Some(&provider)).is_ok()
    }
}

pub(super) fn paste_markdown(inner: &Rc<Inner>) {
    let weak = Rc::downgrade(inner);
    inner
        .view
        .clipboard()
        .read_text_async(None::<&gio::Cancellable>, move |read| {
            if let (Some(inner), Ok(Some(text))) = (weak.upgrade(), read) {
                inner.edit(|session, now| session.paste_markdown(&text, now));
            }
        });
}

fn paste(inner: &Rc<Inner>) {
    let clipboard = inner.view.clipboard();
    let weak = Rc::downgrade(inner);
    if clipboard.formats().contain_mime_type(HTML) {
        clipboard.read_async(
            &[HTML],
            glib::Priority::DEFAULT,
            None::<&gio::Cancellable>,
            move |read| {
                let (Some(inner), Ok((stream, _))) = (weak.upgrade(), read) else {
                    return;
                };
                let sink = gio::MemoryOutputStream::new_resizable();
                let kept = sink.clone();
                sink.splice_async(
                    &stream,
                    gio::OutputStreamSpliceFlags::CLOSE_SOURCE
                        | gio::OutputStreamSpliceFlags::CLOSE_TARGET,
                    glib::Priority::DEFAULT,
                    None::<&gio::Cancellable>,
                    move |done| {
                        if done.is_ok() {
                            let bytes = kept.steal_as_bytes();
                            let html = String::from_utf8_lossy(&bytes);
                            inner.edit(|session, now| session.paste_html(&html, now));
                        }
                    },
                );
            },
        );
        return;
    }
    clipboard.read_text_async(None::<&gio::Cancellable>, move |read| {
        if let (Some(inner), Ok(Some(text))) = (weak.upgrade(), read) {
            inner.edit(|session, now| session.paste_text(&text, now));
        }
    });
}
