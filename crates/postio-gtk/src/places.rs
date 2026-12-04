//! The folders popover: `g l`, or a click on "Inbox ▾", lists places with counts; typing filters
//! and `Enter` goes to the first.
//! Focus has no folder sidebar. Which places there are, their counts and where each goes are the
//! controller's.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::glib;
use gtk::prelude::*;
use postio_core::{CommandId, Keymap};
use postio_model::MailboxRole;
use postio_ui::keymap::Binding;
use postio_ui::label_colour::{Rgb, label_colour};
use postio_ui::places as rules;
use postio_widgets::widgets::space::S2;
use postio_widgets::widgets::{button, keyhint};

const WIDTH: i32 = 400;

const TALLEST: i32 = 640;

const SHORTEST: i32 = 120;

const CLEAR_OF_THE_EDGE: i32 = 12;

const DOT_BOX: i32 = 16;

const DOT_RADIUS: f64 = 4.0;

use postio_ui::places::{Entry, Mark};
pub use postio_ui::places::{OUTBOX, go_to, place_name};

type Source = Rc<dyn Fn(&str) -> Vec<(u64, Entry)>>;

type Handler = Rc<dyn Fn(u64)>;

type Verb = Rc<dyn Fn(u64, CommandId)>;

type Renamed = Rc<dyn Fn(u64, String)>;

pub struct Places {
    popover: gtk::Popover,
    entry: gtk::SearchEntry,
    list: gtk::ListBox,
    scrolled: gtk::ScrolledWindow,
    footer: gtk::Label,
    rename: gtk::Button,
    delete: gtk::Button,
    source: RefCell<Option<Source>>,
    shown: RefCell<Vec<Entry>>,
    tokens: RefCell<Vec<u64>>,
    rows: RefCell<Vec<Option<usize>>>,
    /// A count that moves is written here rather than redrawn.
    counts: RefCell<Vec<gtk::Label>>,
    keymap: RefCell<Keymap>,
    handler: RefCell<Option<Handler>>,
    verb: RefCell<Option<Verb>>,
    renamed: RefCell<Option<Renamed>>,
    me: RefCell<std::rc::Weak<Places>>,
}

impl Places {
    pub fn controls() -> Vec<CommandId> {
        let mut controls = rules::direct_commands();
        controls.extend([CommandId::RenameFolder, CommandId::DeleteFolder]);
        controls
    }

    pub fn new(keymap: &Keymap, anchor: &impl IsA<gtk::Widget>) -> Rc<Self> {
        let entry = gtk::SearchEntry::new();
        entry.set_placeholder_text(Some(rules::FILTER_PLACEHOLDER));
        let list = gtk::ListBox::new();
        list.add_css_class("focus-places-list");
        list.set_selection_mode(gtk::SelectionMode::Single);
        let nothing = gtk::Label::new(Some(rules::NO_MATCH));
        nothing.add_css_class("dim-label");
        nothing.add_css_class("focus-places-empty");
        list.set_placeholder(Some(&nothing));
        let scrolled = gtk::ScrolledWindow::builder()
            .child(&list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(TALLEST)
            .build();
        let footer = gtk::Label::new(Some(&rules::footer(None)));
        footer.add_css_class("dim-label");
        footer.add_css_class("focus-places-footer");
        footer.set_xalign(0.0);
        footer.set_hexpand(true);
        footer.set_wrap(true);
        let rename = button::button("", button::Kind::Ghost, button::Size::Small);
        let delete = button::button("", button::Kind::Ghost, button::Size::Small);
        let foot = gtk::Box::new(gtk::Orientation::Horizontal, S2);
        foot.append(&footer);
        foot.append(&rename);
        foot.append(&delete);
        let content = gtk::Box::new(gtk::Orientation::Vertical, S2);
        content.add_css_class("focus-places");
        content.set_width_request(WIDTH);
        content.append(&entry);
        content.append(&scrolled);
        content.append(&foot);
        let popover = gtk::Popover::builder()
            .child(&content)
            .has_arrow(false)
            .position(gtk::PositionType::Bottom)
            .halign(gtk::Align::Start)
            .build();
        popover.set_parent(anchor);
        // The popover goes with the button it hangs from, before GTK would
        // finalize the button with a child still attached.
        anchor.as_ref().connect_destroy({
            let popover = popover.downgrade();
            move |_| {
                if let Some(popover) = popover.upgrade() {
                    popover.unparent();
                }
            }
        });

        let places = Rc::new(Places {
            popover,
            entry,
            list,
            scrolled,
            footer,
            rename,
            delete,
            source: RefCell::default(),
            shown: RefCell::default(),
            tokens: RefCell::default(),
            rows: RefCell::default(),
            counts: RefCell::default(),
            keymap: RefCell::new(keymap.clone()),
            handler: RefCell::default(),
            verb: RefCell::default(),
            renamed: RefCell::default(),
            me: RefCell::default(),
        });
        places.dress_verbs();
        for (button, verb) in [
            (&places.rename, CommandId::RenameFolder),
            (&places.delete, CommandId::DeleteFolder),
        ] {
            button.connect_clicked({
                let weak = Rc::downgrade(&places);
                move |_| {
                    if let Some(places) = weak.upgrade() {
                        places.run_verb(verb);
                    }
                }
            });
        }
        places.me.replace(Rc::downgrade(&places));
        let weak = Rc::downgrade(&places);
        places.entry.connect_search_changed({
            let weak = weak.clone();
            move |_| {
                if let Some(places) = weak.upgrade() {
                    places.show();
                }
            }
        });
        places.entry.connect_activate({
            let weak = weak.clone();
            move |_| {
                if let Some(places) = weak.upgrade() {
                    places.activate();
                }
            }
        });
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed({
            let weak = weak.clone();
            move |_, key, _, state| {
                let Some(places) = weak.upgrade() else {
                    return glib::Propagation::Proceed;
                };
                let by = match key {
                    gtk::gdk::Key::Down => 1,
                    gtk::gdk::Key::Up => -1,
                    _ => match places.verb_of(key, state) {
                        Some(verb) => {
                            places.run_verb(verb);
                            return glib::Propagation::Stop;
                        }
                        None => return glib::Propagation::Proceed,
                    },
                };
                places.step(by);
                glib::Propagation::Stop
            }
        });
        places.entry.add_controller(keys);
        places.list.connect_row_selected({
            let weak = weak.clone();
            move |_, row| {
                if let Some(places) = weak.upgrade() {
                    places.say_footer(row);
                }
            }
        });
        places.list.connect_row_activated({
            let weak = weak.clone();
            move |_, row| {
                if let Some(places) = weak.upgrade()
                    && let Some(index) = places.place_at(row)
                {
                    places.go(index);
                }
            }
        });
        places
    }

    pub fn connect_source(&self, source: impl Fn(&str) -> Vec<(u64, Entry)> + 'static) {
        self.source.replace(Some(Rc::new(source)));
    }

    pub fn connect_go(&self, handler: impl Fn(u64) + 'static) {
        self.handler.replace(Some(Rc::new(handler)));
    }

    pub fn connect_verb(&self, handler: impl Fn(u64, CommandId) + 'static) {
        self.verb.replace(Some(Rc::new(handler)));
    }

    pub fn connect_renamed(&self, handler: impl Fn(u64, String) + 'static) {
        self.renamed.replace(Some(Rc::new(handler)));
    }

    fn dress_verbs(&self) {
        let keymap = self.keymap.borrow();
        for (button, verb, words) in [
            (&self.rename, CommandId::RenameFolder, "Rename"),
            (&self.delete, CommandId::DeleteFolder, "Delete"),
        ] {
            keyhint::dress(
                button,
                words,
                postio_ui::hints::key(&keymap, verb).as_deref(),
            );
        }
    }

    fn verb_of(&self, key: gtk::gdk::Key, state: gtk::gdk::ModifierType) -> Option<CommandId> {
        let pressed = postio_widgets::keys::chord(key, state)?;
        let keymap = self.keymap.borrow();
        [CommandId::RenameFolder, CommandId::DeleteFolder]
            .into_iter()
            .find(|verb| {
                keymap
                    .binding(*verb)
                    .and_then(|binding| binding.parse::<Binding>().ok())
                    .is_some_and(|binding| binding.chords() == [pressed.clone()])
            })
    }

    pub fn run_verb(&self, verb: CommandId) {
        let token = self
            .list
            .selected_row()
            .and_then(|row| self.place_at(&row))
            .and_then(|index| self.tokens.borrow().get(index).copied());
        let handler = self.verb.borrow().clone();
        if let (Some(token), Some(handler)) = (token, handler) {
            handler(token, verb);
        }
    }

    pub fn rename(&self, token: u64, name: &str) {
        let Some(index) = self.tokens.borrow().iter().position(|each| *each == token) else {
            return;
        };
        let Some(at) = self
            .rows
            .borrow()
            .iter()
            .position(|row| *row == Some(index))
        else {
            return;
        };
        let Some(item) = self
            .list
            .row_at_index(i32::try_from(at).unwrap_or(i32::MAX))
        else {
            return;
        };
        self.list.select_row(Some(&item));
        let field = gtk::Entry::new();
        field.add_css_class("focus-places-rename");
        field.set_text(name);
        field.update_property(&[gtk::accessible::Property::Label(&format!("Rename {name}"))]);
        let weak = self.me.borrow().clone();
        field.connect_activate({
            let weak = weak.clone();
            move |field| {
                if let Some(places) = weak.upgrade() {
                    let name = field.text().to_string();
                    places.entry.set_text(name.trim());
                    places.end_rename();
                    let handler = places.renamed.borrow().clone();
                    if let Some(handler) = handler {
                        handler(token, name);
                    }
                }
            }
        });
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(move |_, key, _, _| {
            if key != gtk::gdk::Key::Escape {
                return glib::Propagation::Proceed;
            }
            if let Some(places) = weak.upgrade() {
                places.end_rename();
            }
            glib::Propagation::Stop
        });
        field.add_controller(keys);
        item.set_child(Some(&field));
        self.footer.set_text(&rules::renaming_footer());
        self.rename.set_visible(false);
        self.delete.set_visible(false);
        field.grab_focus();
        field.select_region(0, -1);
    }

    pub fn renaming(&self) -> Option<String> {
        let row = self.list.selected_row()?;
        let field = row.child()?.downcast::<gtk::Entry>().ok()?;
        Some(field.text().to_string())
    }

    pub fn set_renaming(&self, text: &str) {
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
        self.draw(true);
        self.entry.grab_focus();
    }

    pub fn redraw(&self) {
        if self.is_open() {
            self.show();
        }
    }

    pub fn set_keymap(&self, keymap: &Keymap) {
        self.keymap.replace(keymap.clone());
        self.dress_verbs();
        // The keys are drawn on the rows but are not part of what is listed,
        // so a new keymap redraws even when the places are the same.
        self.draw(true);
    }

    pub fn open(&self) {
        self.entry.set_text("");
        self.show();
        self.highlight_first();
        self.fit();
        self.popover.popup();
        self.entry.grab_focus();
        self.fit_once_drawn();
    }

    fn fit_once_drawn(&self) {
        let weak = self.me.borrow().clone();
        self.popover.add_tick_callback(move |popover, _| {
            if popover.height() == 0 {
                return glib::ControlFlow::Continue;
            }
            if let Some(places) = weak.upgrade() {
                places.fit();
            }
            glib::ControlFlow::Break
        });
    }

    fn fit(&self) {
        let Some(anchor) = self.popover.parent() else {
            return;
        };
        let Some(window) = anchor.root().map(|root| root.upcast::<gtk::Widget>()) else {
            return;
        };
        let Some(bounds) = anchor.compute_bounds(&window) else {
            return;
        };
        self.scrolled.set_max_content_height(TALLEST);
        let Some(content) = self.popover.child() else {
            return;
        };
        let drawn = self.popover.height();
        let chrome = if drawn > 0 {
            drawn - self.scrolled.height()
        } else {
            let whole = content.measure(gtk::Orientation::Vertical, WIDTH).1;
            whole - self.scrolled.measure(gtk::Orientation::Vertical, WIDTH).1
        };
        let room = window.height() - (bounds.y() + bounds.height()) as i32 - CLEAR_OF_THE_EDGE;
        let fits = (room - chrome).clamp(SHORTEST, TALLEST);
        self.scrolled.set_max_content_height(fits);
    }

    pub fn connect_closed(&self, handler: impl Fn() + 'static) {
        self.popover.connect_closed(move |_| handler());
    }

    pub fn close(&self) {
        self.popover.popdown();
    }

    pub fn is_open(&self) -> bool {
        self.popover.is_visible()
    }

    pub fn set_filter(&self, text: &str) {
        self.entry.set_text(text);
        self.show();
    }

    pub fn footer(&self) -> String {
        self.footer.text().to_string()
    }

    fn step(&self, by: i32) {
        let mut at = self.list.selected_row().map_or(-1, |row| row.index());
        loop {
            at += by;
            let Some(row) = self.list.row_at_index(at) else {
                return;
            };
            if row.is_selectable() {
                self.list.select_row(Some(&row));
                return;
            }
        }
    }

    fn say_footer(&self, row: Option<&gtk::ListBoxRow>) {
        let shown = self.shown.borrow();
        let entry = row
            .and_then(|row| self.place_at(row))
            .and_then(|index| shown.get(index));
        self.footer.set_text(&rules::footer(entry));
        let verbs = entry.map(rules::folder_verbs).unwrap_or_default();
        self.rename
            .set_visible(verbs.contains(&CommandId::RenameFolder));
        self.delete
            .set_visible(verbs.contains(&CommandId::DeleteFolder));
    }

    pub fn verbs_shown(&self) -> Vec<CommandId> {
        [
            (&self.rename, CommandId::RenameFolder),
            (&self.delete, CommandId::DeleteFolder),
        ]
        .into_iter()
        .filter(|(button, _)| button.is_visible())
        .map(|(_, verb)| verb)
        .collect()
    }

    pub fn warnings(&self) -> Vec<(String, String)> {
        let mut warnings = Vec::new();
        let mut at = 0;
        while let Some(item) = self.list.row_at_index(at) {
            at += 1;
            let Some(row) = item.child() else { continue };
            let mut children =
                std::iter::successors(row.first_child(), |child| child.next_sibling());
            let name = children
                .clone()
                .find_map(|child| child.downcast::<gtk::Label>().ok())
                .map(|label| label.text().to_string());
            let warning = children.find(|child| {
                child
                    .downcast_ref::<gtk::Image>()
                    .is_some_and(|image| image.icon_name().as_deref() == Some(FAILED_ICON))
            });
            if let (Some(name), Some(warning)) = (name, warning) {
                warnings.push((name, warning.tooltip_text().unwrap_or_default().to_string()));
            }
        }
        warnings
    }

    pub fn says_nothing_matches(&self) -> bool {
        std::iter::successors(self.list.first_child(), |child| child.next_sibling())
            .any(|child| child.has_css_class("focus-places-empty") && child.is_mapped())
    }

    pub fn bottom_in(&self, window: &impl IsA<gtk::Widget>) -> Option<f32> {
        let anchor = self.popover.parent()?;
        let bounds = anchor.compute_bounds(window)?;
        Some(bounds.y() + bounds.height() + self.popover.height() as f32)
    }

    pub fn footer_in_view(&self) -> bool {
        let Some(child) = self.popover.child() else {
            return false;
        };
        self.footer.is_mapped()
            && self
                .footer
                .compute_bounds(&child)
                .is_some_and(|bounds| bounds.y() + bounds.height() <= child.height() as f32)
    }

    pub fn names(&self) -> Vec<String> {
        self.shown
            .borrow()
            .iter()
            .map(|entry| entry.name.clone())
            .collect()
    }

    pub fn count_of(&self, name: &str) -> Option<String> {
        let at = self
            .shown
            .borrow()
            .iter()
            .position(|entry| entry.name == name)?;
        let count = self.counts.borrow().get(at)?.clone();
        count.is_visible().then(|| count.text().to_string())
    }

    pub fn activate(&self) {
        let selected = self.list.selected_row().and_then(|row| self.place_at(&row));
        self.go(selected.unwrap_or(0));
    }

    fn place_at(&self, row: &gtk::ListBoxRow) -> Option<usize> {
        let index = usize::try_from(row.index()).ok()?;
        self.rows.borrow().get(index).copied().flatten()
    }

    fn go(&self, index: usize) {
        let Some(token) = self.tokens.borrow().get(index).copied() else {
            return;
        };
        self.popover.popdown();
        let handler = self.handler.borrow().clone();
        if let Some(handler) = handler {
            handler(token);
        }
    }

    fn show(&self) {
        self.draw(false);
    }

    fn highlight_first(&self) {
        let mut at = 0;
        while let Some(row) = self.list.row_at_index(at) {
            if row.is_selectable() {
                self.list.select_row(Some(&row));
                return;
            }
            at += 1;
        }
    }

    /// Drawing tears every row down, and a click landing across that is a click on a row that no
    /// longer exists. The guard is here, on the one thing every redraw calls (the entry's delayed
    /// `search-changed`, a read landing, the filtered count moving).
    fn draw(&self, force: bool) {
        let source = self.source.borrow().clone();
        let (tokens, shown): (Vec<u64>, Vec<Entry>) = source
            .map(|source| source(&self.entry.text()))
            .unwrap_or_default()
            .into_iter()
            .unzip();
        self.tokens.replace(tokens);
        if !force && self.list.row_at_index(0).is_some() {
            if *self.shown.borrow() == shown {
                return;
            }
            if same_but_counts(&self.shown.borrow(), &shown) {
                for (label, entry) in self.counts.borrow().iter().zip(&shown) {
                    label.set_text(entry.count.as_deref().unwrap_or_default());
                    label.set_visible(entry.count.is_some());
                }
                self.shown.replace(shown);
                return;
            }
        }
        while let Some(row) = self.list.row_at_index(0) {
            self.list.remove(&row);
        }
        let keymap = self.keymap.borrow();
        let accent_hue = accent_hue();
        let mut rows = Vec::new();
        let mut counts = Vec::new();
        let mut section = None;
        let mut first = None;
        for (index, entry) in shown.iter().enumerate() {
            if section != Some(entry.section) {
                section = Some(entry.section);
                let heading = gtk::Label::new(Some(entry.section.title()));
                heading.add_css_class("focus-places-section");
                heading.set_xalign(0.0);
                let item = gtk::ListBoxRow::new();
                item.set_child(Some(&heading));
                item.set_selectable(false);
                item.set_activatable(false);
                item.set_can_focus(false);
                self.list.append(&item);
                rows.push(None);
            }
            let row = gtk::Box::new(gtk::Orientation::Horizontal, S2);
            row.add_css_class("focus-places-row");
            row.append(&mark(&entry.mark, &entry.name, accent_hue));
            let name = gtk::Label::new(Some(&entry.name));
            name.set_xalign(0.0);
            name.set_hexpand(true);
            row.append(&name);
            // A folder whose last pass failed (#1731): the warning says why to the pointer and to a
            // screen reader; the row still opens the folder.
            if let Some(failure) = &entry.failure {
                let warning = gtk::Image::from_icon_name(FAILED_ICON);
                warning.add_css_class("warning");
                warning.set_tooltip_text(Some(failure));
                warning.update_property(&[
                    gtk::accessible::Property::Label(&format!("{} can't sync", entry.name)),
                    gtk::accessible::Property::Description(failure),
                ]);
                row.append(&warning);
            }
            let count = gtk::Label::new(entry.count.as_deref());
            count.add_css_class("dim-label");
            count.add_css_class("focus-places-count");
            count.set_visible(entry.count.is_some());
            row.append(&count);
            counts.push(count);
            if let Some(key) = entry
                .go
                .and_then(|command| postio_ui::hints::key(&keymap, command))
            {
                row.append(&keyhint::cap(&key));
            }
            let item = gtk::ListBoxRow::new();
            item.set_child(Some(&row));
            self.list.append(&item);
            first.get_or_insert(item);
            rows.push(Some(index));
        }
        self.rows.replace(rows);
        self.counts.replace(counts);
        self.shown.replace(shown);
        if let Some(first) = first {
            self.list.select_row(Some(&first));
        }
    }
}

const FAILED_ICON: &str = "dialog-warning-symbolic";

pub const FLAG_ICON: &str = "emoji-flags-symbolic";

/// "Has action" is mail waiting on a task, not flagging, so it does not wear the flag.
pub const HAS_ACTION_ICON: &str = "task-due-symbolic";

fn icon(role: MailboxRole) -> &'static str {
    match role {
        MailboxRole::Inbox => "mail-read-symbolic",
        MailboxRole::Drafts => "document-edit-symbolic",
        MailboxRole::Sent => "mail-send-symbolic",
        MailboxRole::Outbox => "send-to-symbolic",
        MailboxRole::Snoozed => "alarm-symbolic",
        MailboxRole::Flagged => FLAG_ICON,
        MailboxRole::Junk => "mail-mark-junk-symbolic",
        MailboxRole::Trash => "user-trash-symbolic",
        MailboxRole::Archive | MailboxRole::Regular => "folder-symbolic",
    }
}

fn mark(mark: &Mark, name: &str, accent_hue: f64) -> gtk::Widget {
    match mark {
        Mark::Role(role) => {
            let image = gtk::Image::from_icon_name(icon(*role));
            image.add_css_class("focus-places-icon");
            image.set_accessible_role(gtk::AccessibleRole::Presentation);
            image.upcast()
        }
        Mark::Dot(stored) => colour_dot(label_colour(
            name,
            stored.as_deref().and_then(Rgb::from_hex),
            accent_hue,
        ))
        .upcast(),
    }
}

pub(crate) fn colour_dot(colour: Rgb) -> gtk::DrawingArea {
    let dot = gtk::DrawingArea::new();
    dot.set_content_width(DOT_BOX);
    dot.set_content_height(DOT_BOX);
    dot.set_valign(gtk::Align::Center);
    dot.set_accessible_role(gtk::AccessibleRole::Presentation);
    dot.set_draw_func(move |_, cairo, width, height| {
        let unit = |channel: u8| f64::from(channel) / 255.0;
        cairo.set_source_rgb(unit(colour.r), unit(colour.g), unit(colour.b));
        cairo.arc(
            f64::from(width) / 2.0,
            f64::from(height) / 2.0,
            DOT_RADIUS,
            0.0,
            std::f64::consts::TAU,
        );
        let _ = cairo.fill();
    });
    dot
}

pub(crate) fn label_rgb(label: &postio_model::Label) -> Rgb {
    label_colour(
        &label.name,
        label.color.as_deref().and_then(Rgb::from_hex),
        accent_hue(),
    )
}

pub(crate) fn label_rgba(label: &postio_model::Label) -> gtk::gdk::RGBA {
    let colour = label_rgb(label);
    gtk::gdk::RGBA::new(
        f32::from(colour.r) / 255.0,
        f32::from(colour.g) / 255.0,
        f32::from(colour.b) / 255.0,
        1.0,
    )
}

fn accent_hue() -> f64 {
    let manager = adw::StyleManager::default();
    let accent = manager.accent_color().to_standalone_rgba(manager.is_dark());
    let byte = |channel: f32| (channel * 255.0).round().clamp(0.0, 255.0) as u8;
    Rgb::new(
        byte(accent.red()),
        byte(accent.green()),
        byte(accent.blue()),
    )
    .hue()
}

fn same_but_counts(was: &[Entry], now: &[Entry]) -> bool {
    was.len() == now.len()
        && was.iter().zip(now).all(|(was, now)| {
            Entry {
                count: None,
                ..was.clone()
            } == Entry {
                count: None,
                ..now.clone()
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flag_is_flagged_and_has_action_wears_another_mark() {
        assert_eq!(icon(MailboxRole::Flagged), FLAG_ICON);
        assert_ne!(HAS_ACTION_ICON, FLAG_ICON);
        for role in [MailboxRole::Inbox, MailboxRole::Snoozed, MailboxRole::Junk] {
            assert_ne!(icon(role), HAS_ACTION_ICON);
        }
    }

    #[test]
    fn no_two_roles_share_an_icon_but_the_folders() {
        use MailboxRole::*;
        let marked = [
            Inbox, Drafts, Sent, Outbox, Snoozed, Flagged, Junk, Trash, Archive,
        ];
        for (at, one) in marked.iter().enumerate() {
            for other in &marked[at + 1..] {
                assert_ne!(icon(*one), icon(*other), "{one:?} and {other:?}");
            }
        }
    }
}
