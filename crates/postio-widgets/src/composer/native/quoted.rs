use std::rc::Rc;

use gtk::prelude::*;
use postio_body::Run;
use postio_body::projection::AtomicKind;

use super::{Inner, NativeSurface};

pub(super) const SHOWN_LINES: usize = 3;

pub(super) fn wire(inner: &Rc<Inner>) {
    let click = gtk::GestureClick::new();
    let weak = Rc::downgrade(inner);
    click.connect_released(move |_, _, x, y| {
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let (bx, by) =
            inner
                .view
                .window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
        let on_quote = inner.view.iter_at_location(bx, by).is_some_and(|iter| {
            iter.tags()
                .iter()
                .any(|tag| tag.name().as_deref() == Some("quoted"))
        });
        if on_quote {
            inner.fold(!inner.quote_folded.get());
        }
    });
    inner.view.add_controller(click);
}

pub(super) fn held_back(text: &str) -> Option<(u32, usize)> {
    let mut seen = 0;
    for (index, c) in text.chars().enumerate() {
        if c == '\n' {
            seen += 1;
            if seen == SHOWN_LINES {
                let rest = text.chars().skip(index + 1).collect::<String>();
                let lines = rest
                    .split('\n')
                    .filter(|line| !line.trim().is_empty())
                    .count();
                return (lines > 0).then_some((index as u32, lines));
            }
        }
    }
    None
}

impl Inner {
    pub(super) fn fold(&self, folded: bool) {
        self.quote_folded.set(folded);
        let quotes: Vec<std::ops::Range<u32>> = self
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
            .map(|(at, run)| at..at + run.len())
            .collect();
        for range in quotes {
            super::render::retag(self, range);
        }
    }
}

/// The notice a folded quote shows, `None` when nothing is held back.
pub fn fold_notice(root: &gtk::Widget) -> Option<gtk::Button> {
    let mut child = root.first_child();
    while let Some(widget) = child {
        if let Some(button) = widget.downcast_ref::<gtk::Button>()
            && button.has_css_class("postio-quote-fold")
            && button.is_visible()
        {
            return Some(button.clone());
        }
        if let Some(found) = fold_notice(&widget) {
            return Some(found);
        }
        child = widget.next_sibling();
    }
    None
}

impl NativeSurface {
    pub fn quote_folded(&self) -> bool {
        self.inner.quote_folded.get()
    }

    pub fn set_quote_folded(&self, folded: bool) {
        self.inner.fold(folded);
    }
}
