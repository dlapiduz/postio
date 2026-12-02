//! A 380 px popover anchored to the focused row: title, short list, a field and a footnote.
//! `Picker` is the frame all four pickers share; its keys come from the keymap's `Context::Picker`.
//! It decides nothing: the picker built on it gives a choice meaning.

mod when;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use gtk::prelude::*;
use gtk::{gdk, glib};
use postio_core::{CommandId, Frontend, Keymap};
use postio_ui::keymap::{KeyContext, Outcome, Resolver};

use crate::widgets::keyhint;
use crate::widgets::space::{S1, S2};

pub use when::{When, WhenPicker};

pub const WIDTH: i32 = 380;

const CHOOSE: [CommandId; 10] = [
    CommandId::PickerChoose0,
    CommandId::PickerChoose1,
    CommandId::PickerChoose2,
    CommandId::PickerChoose3,
    CommandId::PickerChoose4,
    CommandId::PickerChoose5,
    CommandId::PickerChoose6,
    CommandId::PickerChoose7,
    CommandId::PickerChoose8,
    CommandId::PickerChoose9,
];

const NUMBERED: std::ops::RangeInclusive<usize> = 1..=4;

#[derive(Debug, Clone)]
pub enum Mark {
    Dot(gdk::RGBA),
}

#[derive(Debug, Clone, Default)]
pub struct Row {
    pub section: Option<String>,
    pub mark: Option<Mark>,
    pub name: String,
    pub detail: String,
    /// The first four numbered rows answer to `1`-`4`, in order.
    pub numbered: bool,
    pub checked: bool,
    pub command: Option<CommandId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// No field: the list holds the keyboard from the start.
    None,
    Date,
    /// Holds the keyboard from the start; its placeholder says what it filters.
    Filter(&'static str),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Picked {
    Choose(usize),
    Confirm {
        typed: String,
        selected: Option<usize>,
    },
    Toggle(usize),
    Verb {
        index: usize,
        verb: CommandId,
    },
    Renamed {
        index: usize,
        name: String,
    },
}

type Handler = Rc<dyn Fn(Picked)>;
type Unanswered = Rc<dyn Fn(gdk::Key, gdk::ModifierType) -> bool>;

pub struct Picker {
    popover: gtk::Popover,
    target: gtk::Label,
    entry: gtk::Entry,
    field_hint: gtk::Label,
    list: gtk::ListBox,
    scrolled: gtk::ScrolledWindow,
    footnote: gtk::Label,
    field: Field,
    keymap: RefCell<Keymap>,
    resolver: RefCell<Resolver>,
    rows: RefCell<Vec<Row>>,
    shown: RefCell<Vec<Option<usize>>>,
    handler: RefCell<Option<Handler>>,
    unanswered: RefCell<Option<Unanswered>>,
    own_keys: RefCell<Option<Unanswered>>,
    digits: RefCell<Vec<(usize, usize)>>,
    outside: RefCell<Option<(glib::WeakRef<gtk::Widget>, gtk::GestureClick)>>,
    /// Where the keyboard returns when the picker closes.
    before: RefCell<Option<glib::WeakRef<gtk::Widget>>>,
    renaming: RefCell<Option<String>>,
    me: RefCell<std::rc::Weak<Picker>>,
}

/// Below the point, or above it when the window has no room below for the whole picker: a
/// popover never covers the line it points at.
fn side_with_room(
    parent: &gtk::Widget,
    rect: Option<&gdk::Rectangle>,
    popover: &gtk::Popover,
) -> gtk::PositionType {
    let (Some(rect), Some(root)) = (rect, parent.root()) else {
        return gtk::PositionType::Bottom;
    };
    let root = root.upcast::<gtk::Widget>();
    let Some(top) = parent.compute_point(
        &root,
        &gtk::graphene::Point::new(rect.x() as f32, rect.y() as f32),
    ) else {
        return gtk::PositionType::Bottom;
    };
    // The popover measures nothing until it is shown, so its content is asked.
    let needed = popover.child().map_or(0, |content| {
        content.measure(gtk::Orientation::Vertical, WIDTH).1
    });
    let above = top.y() as i32;
    let below = root.height() - above - rect.height();
    if below < needed && above > below {
        gtk::PositionType::Top
    } else {
        gtk::PositionType::Bottom
    }
}

impl Picker {
    pub fn new(keymap: &Keymap, title: &str, field: Field, footnote: &str) -> Rc<Self> {
        let heading = gtk::Label::new(Some(title));
        heading.add_css_class("postio-picker-title");
        heading.set_xalign(0.0);
        let target = gtk::Label::new(None);
        target.add_css_class("postio-picker-target");
        target.set_hexpand(true);
        target.set_xalign(1.0);
        target.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let title_row = gtk::Box::new(gtk::Orientation::Horizontal, S2);
        title_row.add_css_class("postio-picker-head");
        title_row.append(&heading);
        title_row.append(&target);

        let entry = gtk::Entry::new();
        entry.add_css_class("postio-picker-entry");
        let field_hint = gtk::Label::new(None);
        field_hint.add_css_class("postio-picker-field-hint");
        field_hint.set_xalign(0.0);
        let list = gtk::ListBox::new();
        list.add_css_class("postio-picker-list");
        list.set_selection_mode(gtk::SelectionMode::Single);
        let scrolled = gtk::ScrolledWindow::builder()
            .child(&list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(320)
            .build();
        let footnote_label = gtk::Label::new(Some(footnote));
        footnote_label.add_css_class("postio-picker-footnote");
        footnote_label.set_wrap(true);
        footnote_label.set_xalign(0.0);
        footnote_label.set_max_width_chars(1);
        footnote_label.set_visible(!footnote.is_empty());

        let content = gtk::Box::new(gtk::Orientation::Vertical, S1);
        content.add_css_class("postio-picker");
        content.set_width_request(WIDTH);
        content.append(&title_row);
        match field {
            Field::Filter(placeholder) => {
                entry.set_placeholder_text(Some(placeholder));
                entry.set_primary_icon_name(Some("system-search-symbolic"));
                content.append(&entry);
                field_hint.set_visible(false);
                content.append(&field_hint);
                content.append(&scrolled);
            }
            Field::None => content.append(&scrolled),
            Field::Date => {
                entry.set_placeholder_text(Some(postio_ui::pickers::DATE_PLACEHOLDER));
                let date = gtk::Box::new(gtk::Orientation::Vertical, 0);
                date.add_css_class("postio-picker-date");
                date.append(&entry);
                date.append(&field_hint);
                content.append(&scrolled);
                content.append(&date);
            }
        }
        content.append(&footnote_label);

        let popover = gtk::Popover::builder()
            .child(&content)
            .has_arrow(false)
            .position(gtk::PositionType::Bottom)
            .halign(gtk::Align::Start)
            .build();
        popover.add_css_class("postio-picker-popover");
        // No grab: a key-opened grabbing popup is dismissed at once where nothing gave the window a
        // pointer serial (every headless run). The root focus holds the keyboard and a press
        // outside closes it (see `open`).
        popover.set_autohide(false);

        let (resolver, _) = Resolver::from_commands_for(keymap, Frontend::Focus);
        let picker = Rc::new(Picker {
            popover,
            target,
            entry,
            field_hint,
            list,
            scrolled: scrolled.clone(),
            footnote: footnote_label,
            field,
            keymap: RefCell::new(keymap.clone()),
            resolver: RefCell::new(resolver),
            rows: RefCell::default(),
            shown: RefCell::default(),
            handler: RefCell::default(),
            unanswered: RefCell::default(),
            own_keys: RefCell::default(),
            digits: RefCell::default(),
            outside: RefCell::default(),
            before: RefCell::default(),
            renaming: RefCell::default(),
            me: RefCell::default(),
        });
        picker.me.replace(Rc::downgrade(&picker));
        picker.popover.connect_closed({
            let weak = Rc::downgrade(&picker);
            move |popover| {
                let Some(picker) = weak.upgrade() else { return };
                let before = picker.before.take().and_then(|before| before.upgrade());
                // Only when the keyboard is still in the picker (or nowhere):
                // a close that already put it somewhere has said where.
                let held = popover
                    .root()
                    .and_then(|root| root.focus())
                    .is_none_or(|focus| {
                        focus == *popover.upcast_ref::<gtk::Widget>() || focus.is_ancestor(popover)
                    });
                if held && let Some(before) = before.filter(|before| before.is_mapped()) {
                    before.grab_focus();
                }
            }
        });
        let weak = Rc::downgrade(&picker);
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed({
            let weak = weak.clone();
            move |_, key, _, state| match weak.upgrade() {
                Some(picker) if picker.press(key, state) => glib::Propagation::Stop,
                _ => glib::Propagation::Proceed,
            }
        });
        content.add_controller(keys);
        picker.entry.connect_activate({
            let weak = weak.clone();
            move |entry| {
                if let Some(picker) = weak.upgrade() {
                    picker.emit(Picked::Confirm {
                        typed: entry.text().to_string(),
                        selected: picker.selected(),
                    });
                }
            }
        });
        picker.list.connect_row_activated({
            let weak = weak.clone();
            move |_, row| {
                if let Some(picker) = weak.upgrade()
                    && let Some(index) = picker.row_at(row)
                {
                    picker.emit(Picked::Choose(index));
                }
            }
        });
        picker
    }

    pub fn connect_picked(&self, handler: impl Fn(Picked) + 'static) {
        self.handler.replace(Some(Rc::new(handler)));
    }

    pub fn connect_unanswered(
        &self,
        handler: impl Fn(gdk::Key, gdk::ModifierType) -> bool + 'static,
    ) {
        self.unanswered.replace(Some(Rc::new(handler)));
    }

    /// Asked before the frame's own keys, for a picker whose keys live in a context of their own.
    pub fn connect_own_keys(
        &self,
        handler: impl Fn(gdk::Key, gdk::ModifierType) -> bool + 'static,
    ) {
        self.own_keys.replace(Some(Rc::new(handler)));
    }

    pub fn set_digits(&self, digit_to_row: Vec<(usize, usize)>) {
        self.digits.replace(digit_to_row);
    }

    pub fn connect_field_changed(&self, handler: impl Fn(&str) + 'static) {
        self.entry
            .connect_changed(move |entry| handler(entry.text().as_str()));
    }

    pub fn connect_closed(&self, handler: impl Fn() + 'static) {
        self.popover.connect_closed(move |_| handler());
    }

    pub fn set_keymap(&self, keymap: &Keymap) {
        self.keymap.replace(keymap.clone());
        self.resolver
            .replace(Resolver::from_commands_for(keymap, Frontend::Focus).0);
        self.show_rows();
    }

    pub fn set_target(&self, target: &str) {
        self.target.set_text(target);
    }

    pub fn set_field_hint(&self, hint: &str) {
        self.field_hint.set_text(hint);
        if self.field != Field::Date {
            self.field_hint.set_visible(!hint.is_empty());
        }
    }

    pub fn set_footnote(&self, footnote: &str) {
        self.footnote.set_text(footnote);
        self.footnote.set_visible(!footnote.is_empty());
    }

    pub fn set_list_height(&self, px: i32) {
        self.scrolled.set_max_content_height(px);
        self.scrolled.set_overlay_scrolling(false);
    }

    pub fn select_and_reveal(&self, index: usize) {
        self.select(index);
        let Some(at) = self
            .shown
            .borrow()
            .iter()
            .position(|row| *row == Some(index))
        else {
            return;
        };
        let (list, scrolled) = (self.list.clone(), self.scrolled.clone());
        glib::idle_add_local_once(move || {
            if let Some(row) = list.row_at_index(at as i32)
                && let Some(bounds) = row.compute_bounds(&list)
            {
                scrolled.vadjustment().clamp_page(
                    f64::from(bounds.y()),
                    f64::from(bounds.y() + bounds.height()),
                );
            }
        });
    }

    pub fn set_rows(&self, rows: Vec<Row>) {
        self.rows.replace(rows);
        self.show_rows();
        // A popup is sized when presented: rows arriving after it opened would scroll inside the
        // empty height.
        if self.popover.is_visible() {
            self.popover.present();
        }
    }

    /// `rect` is in `parent`'s coordinates; `None` is the whole of `parent`.
    pub fn open(&self, parent: &impl IsA<gtk::Widget>, rect: Option<&gdk::Rectangle>) {
        let parent = parent.as_ref();
        if self.popover.parent().as_ref() != Some(parent) {
            if self.popover.parent().is_some() {
                self.popover.unparent();
            }
            self.popover.set_parent(parent);
            // The popover goes with its parent, before GTK finalizes the parent with a child still
            // attached.
            parent.connect_destroy({
                let popover = self.popover.downgrade();
                move |_| {
                    if let Some(popover) = popover.upgrade() {
                        popover.unparent();
                    }
                }
            });
        }
        self.popover.set_pointing_to(rect);
        self.popover
            .set_position(side_with_room(parent, rect, &self.popover));
        self.before.replace(
            parent
                .root()
                .and_then(|root| root.focus())
                .filter(|focus| !focus.is_ancestor(&self.popover))
                .map(|focus| focus.downgrade()),
        );
        self.watch_outside(parent);
        self.entry.set_text("");
        self.popover.popup();
        match self.field {
            Field::Filter(_) => {
                self.entry.grab_focus();
            }
            Field::None | Field::Date => {
                self.list.grab_focus();
                if let Some(row) = self.list.selected_row() {
                    row.grab_focus();
                }
            }
        }
    }

    /// The popup is its own surface, so a press the window sees is outside it.
    fn watch_outside(&self, parent: &gtk::Widget) {
        let Some(root) = parent.root().map(|root| root.upcast::<gtk::Widget>()) else {
            return;
        };
        let watching = self
            .outside
            .borrow()
            .as_ref()
            .and_then(|(window, _)| window.upgrade())
            .is_some_and(|window| window == root);
        if watching {
            return;
        }
        if let Some((window, gesture)) = self.outside.take()
            && let Some(window) = window.upgrade()
        {
            window.remove_controller(&gesture);
        }
        let gesture = gtk::GestureClick::new();
        gesture.set_propagation_phase(gtk::PropagationPhase::Capture);
        gesture.connect_pressed({
            let popover = self.popover.downgrade();
            move |_, _, _, _| {
                if let Some(popover) = popover.upgrade().filter(|popover| popover.is_visible()) {
                    popover.popdown();
                }
            }
        });
        root.add_controller(gesture.clone());
        self.outside.replace(Some((root.downgrade(), gesture)));
    }

    pub fn close(&self) {
        self.popover.popdown();
    }

    pub fn is_open(&self) -> bool {
        self.popover.is_visible()
    }

    /// Up and drawn: what a caller waits for before reading it.
    pub fn is_shown(&self) -> bool {
        self.popover
            .child()
            .is_some_and(|child| child.is_mapped() && child.width() > 0)
    }

    pub fn entry(&self) -> &gtk::Entry {
        &self.entry
    }

    /// The text is what takes focus inside an entry, so check it as well as the entry.
    pub fn field_has_keyboard(&self) -> bool {
        self.entry
            .root()
            .and_then(|root| gtk::prelude::RootExt::focus(&root))
            .is_some_and(|focus| {
                focus == *self.entry.upcast_ref::<gtk::Widget>() || focus.is_ancestor(&self.entry)
            })
    }

    pub fn popover(&self) -> &gtk::Popover {
        &self.popover
    }

    pub fn selected(&self) -> Option<usize> {
        self.list.selected_row().and_then(|row| self.row_at(&row))
    }

    pub fn select(&self, index: usize) {
        let at = self
            .shown
            .borrow()
            .iter()
            .position(|shown| *shown == Some(index));
        if let Some(row) = at
            .and_then(|at| i32::try_from(at).ok())
            .and_then(|at| self.list.row_at_index(at))
        {
            self.list.select_row(Some(&row));
        }
    }

    pub fn selected_name(&self) -> Option<String> {
        let index = self.selected()?;
        self.rows.borrow().get(index).map(|row| row.name.clone())
    }

    pub fn rename(&self, index: usize, name: &str, footnote: &str) {
        self.select(index);
        let Some(row) = self
            .list
            .selected_row()
            .filter(|row| self.row_at(row) == Some(index))
        else {
            return;
        };
        let field = gtk::Entry::new();
        field.add_css_class("postio-picker-rename");
        field.set_text(name);
        field.update_property(&[gtk::accessible::Property::Label(&format!("Rename {name}"))]);
        let me = self.me();
        field.connect_activate({
            let me = me.clone();
            move |field| {
                if let Some(picker) = me.upgrade() {
                    let name = field.text().to_string();
                    picker.end_rename();
                    picker.emit(Picked::Renamed { index, name });
                }
            }
        });
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(move |_, key, _, _| {
            if key != gdk::Key::Escape {
                return glib::Propagation::Proceed;
            }
            if let Some(picker) = me.upgrade() {
                picker.end_rename();
            }
            glib::Propagation::Stop
        });
        field.add_controller(keys);
        row.set_child(Some(&field));
        self.renaming
            .replace(Some(self.footnote.text().to_string()));
        self.footnote.set_text(footnote);
        field.grab_focus();
        field.select_region(0, -1);
    }

    pub fn renaming(&self) -> Option<String> {
        self.renaming.borrow().as_ref()?;
        let field = self
            .list
            .selected_row()?
            .child()?
            .downcast::<gtk::Entry>()
            .ok()?;
        Some(field.text().to_string())
    }

    pub fn set_renaming(&self, text: &str) {
        if self.renaming.borrow().is_none() {
            return;
        }
        if let Some(field) = self
            .list
            .selected_row()
            .and_then(|row| row.child())
            .and_then(|child| child.downcast::<gtk::Entry>().ok())
        {
            field.set_text(text);
        }
    }

    fn end_rename(&self) {
        let Some(footnote) = self.renaming.take() else {
            return;
        };
        self.footnote.set_text(&footnote);
        let selected = self.selected();
        self.show_rows();
        if let Some(index) = selected {
            self.select(index);
        }
        self.entry.grab_focus();
    }

    fn me(&self) -> std::rc::Weak<Picker> {
        self.me.borrow().clone()
    }

    pub fn texts(&self) -> Vec<String> {
        let mut said = Vec::new();
        let mut stack: Vec<gtk::Widget> = self.popover.child().into_iter().collect();
        while let Some(widget) = stack.pop() {
            if let Some(label) = widget.downcast_ref::<gtk::Label>()
                && label.is_visible()
                && !label.text().is_empty()
            {
                said.push(label.text().to_string());
            }
            let mut child = widget.last_child();
            while let Some(previous) = child {
                child = previous.prev_sibling();
                stack.push(previous);
            }
        }
        said
    }

    /// In the field typing wins: a digit or space in a non-empty filter is text; in an empty one
    /// `1` and `Space` are the picker's.
    pub fn press(&self, key: gdk::Key, state: gdk::ModifierType) -> bool {
        if self.renaming.borrow().is_some() {
            return false;
        }
        match key {
            gdk::Key::Down => return self.step(1),
            gdk::Key::Up => return self.step(-1),
            _ => {}
        }
        let Some(chord) = crate::keys::chord(key, state) else {
            return false;
        };
        let own_keys = self.own_keys.borrow().clone();
        if own_keys.is_some_and(|handler| handler(key, state)) {
            return true;
        }
        let in_field = self.field_has_keyboard();
        let bare = state.difference(gdk::ModifierType::SHIFT_MASK).is_empty();
        let empty_filter = matches!(self.field, Field::Filter(_)) && self.entry.text().is_empty();
        let digit_or_space = key
            .to_unicode()
            .is_some_and(|c| c.is_ascii_digit() || c == ' ');
        let typing = postio_ui::pickers::is_typing(in_field, empty_filter, bare, digit_or_space);
        let outcome =
            self.resolver
                .borrow_mut()
                .press(&chord, KeyContext::Picker, typing, Instant::now());
        let command = match outcome {
            Outcome::Command(id) => id.parse::<CommandId>().ok(),
            _ => None,
        };
        if let Some(command) = command
            && self.command(command)
        {
            return true;
        }
        let unanswered = self.unanswered.borrow().clone();
        unanswered.is_some_and(|handler| handler(key, state))
    }

    pub fn command(&self, command: CommandId) -> bool {
        if let Some(digit) = CHOOSE.iter().position(|choose| *choose == command) {
            let own = self.digits.borrow().clone();
            if !own.is_empty() {
                if let Some((_, index)) = own.iter().find(|(held, _)| *held == digit) {
                    self.emit(Picked::Choose(*index));
                }
                return true;
            }
            if let Some(index) = NUMBERED
                .contains(&digit)
                .then(|| self.numbered(digit - 1))
                .flatten()
            {
                self.emit(Picked::Choose(index));
            }
            return true;
        }
        match command {
            CommandId::PickerTypeDate => {
                if self.field == Field::Date {
                    self.entry.grab_focus();
                }
                true
            }
            CommandId::PickerToggle => {
                if let Some(index) = self.selected() {
                    self.emit(Picked::Toggle(index));
                }
                true
            }
            CommandId::PickerConfirm => {
                match self.selected() {
                    Some(index) => self.emit(Picked::Choose(index)),
                    None => self.emit(Picked::Confirm {
                        typed: self.entry.text().to_string(),
                        selected: None,
                    }),
                }
                true
            }
            CommandId::Back => {
                self.close();
                true
            }
            CommandId::RenameFolder | CommandId::DeleteFolder => {
                if let Some(index) = self.selected() {
                    self.emit(Picked::Verb {
                        index,
                        verb: command,
                    });
                }
                true
            }
            _ => false,
        }
    }

    fn numbered(&self, number: usize) -> Option<usize> {
        self.rows
            .borrow()
            .iter()
            .enumerate()
            .filter(|(_, row)| row.numbered)
            .nth(number)
            .map(|(index, _)| index)
    }

    fn step(&self, by: i32) -> bool {
        let rows = self.shown.borrow();
        let current = self.list.selected_row().map_or(-1, |row| row.index());
        let mut at = current;
        loop {
            at += by;
            let Some(slot) = usize::try_from(at).ok().and_then(|at| rows.get(at)) else {
                return true;
            };
            if slot.is_some() {
                if let Some(row) = self.list.row_at_index(at) {
                    self.list.select_row(Some(&row));
                }
                return true;
            }
        }
    }

    /// `None` for a heading.
    fn row_at(&self, row: &gtk::ListBoxRow) -> Option<usize> {
        let at = usize::try_from(row.index()).ok()?;
        self.shown.borrow().get(at).copied().flatten()
    }

    fn emit(&self, picked: Picked) {
        let handler = self.handler.borrow().clone();
        if let Some(handler) = handler {
            handler(picked);
        }
    }

    fn show_rows(&self) {
        while let Some(child) = self.list.first_child() {
            self.list.remove(&child);
        }
        let keymap = self.keymap.borrow();
        let rows = self.rows.borrow();
        let mut shown = Vec::new();
        let mut first = None;
        let mut number = 0;
        for (index, row) in rows.iter().enumerate() {
            if let Some(section) = &row.section {
                let heading = gtk::Label::new(Some(section));
                heading.add_css_class("postio-picker-section");
                heading.set_xalign(0.0);
                let item = gtk::ListBoxRow::new();
                item.set_child(Some(&heading));
                item.set_selectable(false);
                item.set_activatable(false);
                item.set_can_focus(false);
                self.list.append(&item);
                shown.push(None);
            }
            let line = gtk::Box::new(gtk::Orientation::Horizontal, S2);
            line.add_css_class("postio-picker-row");
            if let Some(Mark::Dot(colour)) = &row.mark {
                line.append(&dot(*colour));
            }
            let name = gtk::Label::new(Some(&row.name));
            name.add_css_class("postio-picker-name");
            name.set_xalign(0.0);
            name.set_hexpand(true);
            name.set_ellipsize(gtk::pango::EllipsizeMode::End);
            line.append(&name);
            if !row.detail.is_empty() {
                let detail = gtk::Label::new(Some(&row.detail));
                detail.add_css_class("postio-picker-detail");
                line.append(&detail);
            }
            if row.checked {
                let check = gtk::Label::new(Some("\u{2713}"));
                check.add_css_class("postio-picker-check");
                line.append(&check);
            }
            let key = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            key.add_css_class("postio-picker-key");
            if row.numbered {
                let digit = number + 1;
                if let Some(cap) = NUMBERED
                    .contains(&digit)
                    .then(|| postio_ui::hints::key(&keymap, CHOOSE[digit]))
                    .flatten()
                {
                    key.append(&keyhint::cap(&cap));
                }
                number += 1;
            } else if let Some(bound) = row
                .command
                .and_then(|command| postio_ui::hints::key(&keymap, command))
            {
                key.append(&keyhint::cap(&postio_ui::hints::short(&bound)));
            }
            line.append(&key);
            let item = gtk::ListBoxRow::new();
            item.set_child(Some(&line));
            self.list.append(&item);
            first.get_or_insert(item);
            shown.push(Some(index));
        }
        self.shown.replace(shown);
        if let Some(first) = first {
            self.list.select_row(Some(&first));
        }
    }
}

fn dot(colour: gdk::RGBA) -> gtk::DrawingArea {
    let dot = gtk::DrawingArea::new();
    dot.add_css_class("postio-picker-dot");
    dot.set_content_width(12);
    dot.set_content_height(12);
    dot.set_valign(gtk::Align::Center);
    dot.set_accessible_role(gtk::AccessibleRole::Presentation);
    dot.set_draw_func(move |_, cairo, width, height| {
        cairo.set_source_rgba(
            f64::from(colour.red()),
            f64::from(colour.green()),
            f64::from(colour.blue()),
            f64::from(colour.alpha()),
        );
        cairo.arc(
            f64::from(width) / 2.0,
            f64::from(height) / 2.0,
            4.0,
            0.0,
            std::f64::consts::TAU,
        );
        let _ = cairo.fill();
    });
    dot
}
