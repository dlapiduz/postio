use std::cell::RefCell;

use gtk::prelude::*;
use postio_focus::{ThreadSummaryBody, ThreadSummaryView};
use postio_widgets::widgets::keyhint;
use postio_widgets::widgets::space;

pub struct SummaryCard {
    root: gtk::Box,
    said: RefCell<Vec<String>>,
    keys: RefCell<String>,
}

impl Default for SummaryCard {
    fn default() -> Self {
        Self::new()
    }
}

impl SummaryCard {
    pub fn new() -> Self {
        let root = gtk::Box::new(gtk::Orientation::Vertical, space::S2);
        root.add_css_class("focus-thread-summary");
        root.set_visible(false);
        SummaryCard {
            root,
            said: RefCell::default(),
            keys: RefCell::default(),
        }
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.root
    }

    pub fn keys_said(&self) -> String {
        self.keys.borrow().clone()
    }

    pub fn said(&self) -> Vec<String> {
        self.said.borrow().clone()
    }

    pub fn set(&self, view: Option<&ThreadSummaryView>) {
        while let Some(child) = self.root.first_child() {
            self.root.remove(&child);
        }
        self.said.borrow_mut().clear();
        self.keys.borrow_mut().clear();
        let Some(view) = view else {
            self.root.set_visible(false);
            return;
        };
        if let Some(title) = &view.title {
            self.line(title, Some("focus-thread-summary-heading"));
        }
        match &view.body {
            ThreadSummaryBody::Waiting(text) | ThreadSummaryBody::Notice(text) => {
                self.line(text, Some("dim-label"));
            }
            ThreadSummaryBody::Sections { sections, focused } => {
                for section in sections {
                    self.line(section.heading, Some("focus-thread-summary-heading"));
                    for line in &section.lines {
                        let class = (Some(line.index) == *focused)
                            .then_some("focus-thread-summary-focused");
                        self.line(&format!("{} [{}]", line.text, line.number), class);
                    }
                }
            }
            ThreadSummaryBody::Passage { title, quote } => {
                self.line(title, Some("focus-thread-summary-heading"));
                self.line(quote, Some("focus-thread-summary-quote"));
            }
        }
        if let Some(footer) = &view.footer {
            self.line(footer, Some("dim-label"));
        }
        let keys = gtk::Box::new(gtk::Orientation::Horizontal, space::S3);
        for (words, key) in &view.keys {
            keys.append(&keyhint::labelled(words, Some(key)));
        }
        self.keys.replace(
            view.keys
                .iter()
                .map(|(words, key)| format!("{words} {key}"))
                .collect::<Vec<_>>()
                .join(" | "),
        );
        keys.set_halign(gtk::Align::Start);
        self.root.append(&keys);
        self.root.set_visible(true);
    }

    fn line(&self, text: &str, class: Option<&str>) {
        let label = gtk::Label::new(Some(text));
        if let Some(class) = class {
            label.add_css_class(class);
        }
        label.set_wrap(true);
        label.set_xalign(0.0);
        label.set_selectable(false);
        self.root.append(&label);
        self.said.borrow_mut().push(text.to_owned());
    }
}
