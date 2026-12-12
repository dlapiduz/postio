use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;
use postio_core::CommandId;
use postio_focus::Input;
use postio_ui::calendar::quick_add::QuickAddView;
use postio_widgets::widgets::space::{S2, S3, S8};

use crate::list::Feed;

pub struct QuickAddCard {
    card: gtk::Box,
    entry: gtk::Entry,
    rows: gtk::Grid,
    strip: gtk::Label,
    keys: gtk::Box,
    shown: RefCell<Option<QuickAddView>>,
}

impl QuickAddCard {
    pub fn new(feed: &Feed, act: Rc<dyn Fn(CommandId)>) -> Rc<Self> {
        let heading = gtk::Label::new(Some("New event"));
        heading.add_css_class("focus-quick-heading");
        heading.set_xalign(0.0);
        let entry = gtk::Entry::new();
        entry.set_hexpand(true);
        entry.add_css_class("focus-quick-entry");
        entry.set_placeholder_text(Some("Lunch with Ana thursday 12:30 at Harbor Café"));
        entry.update_property(&[gtk::accessible::Property::Label(
            "New event, in plain words",
        )]);
        let rows = gtk::Grid::new();
        rows.set_row_spacing(S2 as u32);
        rows.set_column_spacing(S3 as u32);
        let strip = gtk::Label::new(None);
        strip.add_css_class("focus-quick-strip");
        strip.set_xalign(0.0);
        strip.set_wrap(true);
        let keys = gtk::Box::new(gtk::Orientation::Horizontal, S3);
        let card = gtk::Box::new(gtk::Orientation::Vertical, S3);
        card.add_css_class("focus-calendar-card");
        card.add_css_class("focus-quick");
        card.set_halign(gtk::Align::Center);
        card.set_valign(gtk::Align::Start);
        card.set_margin_top(S8 * 3);
        card.set_accessible_role(gtk::AccessibleRole::Dialog);
        card.update_property(&[gtk::accessible::Property::Label("New event")]);
        card.append(&heading);
        card.append(&entry);
        card.append(&rows);
        card.append(&strip);
        card.append(&keys);
        card.set_visible(false);

        let typed = feed.clone();
        entry.connect_changed(move |entry| {
            typed.input(Input::QuickAddTyped(entry.text().to_string()));
        });
        let save = Rc::clone(&act);
        entry.connect_activate(move |_| save(CommandId::SaveEvent));
        let tabbed = feed.clone();
        let keys_the_entry_would_eat = gtk::EventControllerKey::new();
        keys_the_entry_would_eat.connect_key_pressed(move |_, key, _, state| match key {
            gtk::gdk::Key::Tab if state.is_empty() => {
                tabbed.input(Input::QuickAddNextCalendar);
                gtk::glib::Propagation::Stop
            }
            // The entry activates on a bare Return only, so the chord never reaches the keymap.
            gtk::gdk::Key::Return | gtk::gdk::Key::KP_Enter
                if state.intersects(
                    gtk::gdk::ModifierType::CONTROL_MASK
                        | gtk::gdk::ModifierType::ALT_MASK
                        | gtk::gdk::ModifierType::META_MASK,
                ) =>
            {
                act(CommandId::SaveAndSendEvent);
                gtk::glib::Propagation::Stop
            }
            gtk::gdk::Key::Escape => {
                act(CommandId::Back);
                gtk::glib::Propagation::Stop
            }
            _ => gtk::glib::Propagation::Proceed,
        });
        keys_the_entry_would_eat.set_propagation_phase(gtk::PropagationPhase::Capture);
        card.add_controller(keys_the_entry_would_eat);
        Rc::new(QuickAddCard {
            card,
            entry,
            rows,
            strip,
            keys,
            shown: RefCell::new(None),
        })
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.card
    }

    pub fn entry(&self) -> &gtk::Entry {
        &self.entry
    }

    pub fn is_open(&self) -> bool {
        self.card.is_visible()
    }

    pub fn rows_said(&self) -> Vec<(String, String)> {
        self.shown
            .borrow()
            .as_ref()
            .map(|view| {
                view.rows
                    .iter()
                    .map(|row| (row.label.clone(), row.value.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn show(&self, view: Option<&QuickAddView>) {
        if self.shown.borrow().as_ref() == view {
            return;
        }
        self.shown.replace(view.cloned());
        let Some(view) = view else {
            self.card.set_visible(false);
            self.entry.set_text("");
            return;
        };
        let opening = !self.card.is_visible();
        self.card.set_visible(true);
        if self.entry.text() != view.text {
            self.entry.set_text(&view.text);
        }
        while let Some(child) = self.rows.first_child() {
            self.rows.remove(&child);
        }
        for (at, row) in view.rows.iter().enumerate() {
            let name = gtk::Label::new(Some(&row.label));
            name.add_css_class("dim-label");
            name.set_xalign(1.0);
            let value = gtk::Label::new(Some(&row.value));
            value.add_css_class("focus-quick-value");
            value.set_xalign(0.0);
            let from = gtk::Label::new(Some(&row.from));
            from.add_css_class("dim-label");
            from.set_xalign(0.0);
            from.set_wrap(true);
            self.rows.attach(&name, 0, at as i32, 1, 1);
            self.rows.attach(&value, 1, at as i32, 1, 1);
            self.rows.attach(&from, 2, at as i32, 1, 1);
        }
        self.strip.set_visible(view.strip.is_some());
        self.strip
            .set_label(view.strip.as_deref().unwrap_or_default());
        while let Some(child) = self.keys.first_child() {
            self.keys.remove(&child);
        }
        for hint in &view.keys {
            self.keys.append(&postio_widgets::widgets::keyhint::chip(
                hint,
                "focus-calendar-card-key",
            ));
        }
        if opening {
            self.entry.grab_focus();
        }
    }
}
