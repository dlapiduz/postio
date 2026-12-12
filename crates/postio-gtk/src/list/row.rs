//! One row of Focus's list, drawn in one `snapshot()`: nested boxes per row are the usual reason a
//! GTK list feels slow, and a jump rebinds
//! GTK's whole resident window (about 205 rows) in one frame, so binding one is replacing what it
//! holds.
//! Drawn from the row's own data, never a message body. At a narrow width the first line gives way
//! first, then the labels; nothing wraps and the height never changes.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::gdk;
use gtk::glib;
use gtk::graphene;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use postio_core::Keymap;
use postio_model::DraftState;
use postio_ui::focus_row::{MAX_PILLS, count_badge, marker_line};
use postio_ui::label_colour::{Rgb, label_colour};

use super::model::RowObject;
use postio_ui::focus_list::FocusRow;
use postio_ui::thread_list::ChildRowView;

#[derive(Debug, Clone, PartialEq)]
pub struct Drawn {
    pub texts: Vec<String>,
    pub pills: Vec<(String, gdk::RGBA)>,
    pub bold: bool,
    pub picked: bool,
    /// A picked row never draws it: the checked box takes its place.
    pub dot: bool,
    pub ink: gdk::RGBA,
    pub accent: Option<gdk::RGBA>,
    pub actions: Vec<(postio_core::CommandId, String, [f32; 4])>,
    /// The visible "Code: …" value and the real copy button's bounds.
    pub code: Option<String>,
    pub copy_code_bounds: Option<[f32; 4]>,
}

impl Drawn {
    pub fn action(&self, words: &str) -> Option<(f32, f32)> {
        self.actions
            .iter()
            .find(|(_, said, _)| said == words)
            .map(|(_, _, [x, y, width, height])| (x + width / 2.0, y + height / 2.0))
    }

    pub fn action_at(&self, x: f32, y: f32) -> Option<postio_core::CommandId> {
        self.actions
            .iter()
            .find(|(_, _, [left, top, width, height])| {
                (*left..=left + width).contains(&x) && (*top..=top + height).contains(&y)
            })
            .map(|(command, _, _)| *command)
    }
}

impl Default for Drawn {
    fn default() -> Self {
        Drawn {
            texts: Vec::new(),
            pills: Vec::new(),
            bold: false,
            picked: false,
            dot: false,
            ink: gdk::RGBA::TRANSPARENT,
            accent: None,
            actions: Vec::new(),
            code: None,
            copy_code_bounds: None,
        }
    }
}

impl Drawn {
    pub fn code(&self) -> Option<&str> {
        self.code.as_deref()
    }
}

pub const ONE_LINE: i32 = 40;

pub const TWO_LINES: i32 = 72;

pub(super) const TRAILING: f32 = postio_ui::focus_row::ROW_TRAILING;
pub(super) const GAP: f32 = postio_ui::focus_row::COLUMN_GAP;

pub fn subject_x(width: i32) -> f32 {
    postio_ui::focus_row::row_columns(width as f32).subject_x
}
const PILL_HEIGHT: f32 = 20.0;
const PILL_DOT: f32 = 6.0;
const PILL_PAD: f32 = 7.0;
pub(super) const ICON: f32 = 16.0;
/// Below this, a first line is not worth drawing: it would be a letter.
const LEAST_FIRST_LINE: f32 = 40.0;
const FIRST_LINE: f32 = 22.0;
const SECOND_LINE: f32 = 51.0;
pub(super) const GUTTER_CENTRE: f32 = 30.0;

pub const CHEVRON_X: f32 = 38.0;
const GUTTER_HIT: f32 = 14.0;
pub(super) const DOT: f32 = 7.0;
const ACTION_HEIGHT: f32 = 24.0;
const ACTION_PAD: f32 = 9.0;
pub(super) const KEYCAP_PAD: f32 = 4.0;

pub type SharedKeymap = Rc<RefCell<Keymap>>;

pub type ActionHandler = Rc<dyn Fn(&FocusRow, postio_core::CommandId)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Toggle,
    Range,
}

pub type PickHandler = Rc<dyn Fn(&FocusRow, Pick)>;

pub type ChevronHandler = Rc<dyn Fn(&FocusRow, bool)>;

pub type SharedMe = Rc<RefCell<Vec<postio_model::EmailAddress>>>;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct RowWidget {
        pub item: RefCell<Option<FocusRow>>,
        pub bound: RefCell<Option<(RowObject, glib::SignalHandlerId)>>,
        pub drawn: RefCell<Drawn>,
        pub keymap: RefCell<Option<SharedKeymap>>,
        pub picked: RefCell<Option<postio_ui::selection::SelectionState>>,
        pub on_action: RefCell<Option<ActionHandler>>,
        pub on_pick: RefCell<Option<PickHandler>>,
        pub on_chevron: RefCell<Option<ChevronHandler>>,
        pub me: RefCell<Option<SharedMe>>,
        /// Modifiers counted as held on top of the click's own event: the seam a headless test
        /// drives a Ctrl- or Shift-click through.
        pub held: std::cell::Cell<Option<gdk::ModifierType>>,
        pub capture: RefCell<Option<Rc<std::cell::Cell<bool>>>>,
        pub child: RefCell<Option<(ChildRowView, bool)>>,
        pub expanded: std::cell::Cell<bool>,
        pub here: std::cell::Cell<bool>,
        /// A real button, so the row's contextual action works with the keyboard.
        pub copy_code: RefCell<Option<gtk::Button>>,
        pub copy_code_value: RefCell<String>,
        pub copy_code_bounds: std::cell::Cell<[f32; 4]>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for RowWidget {
        const NAME: &'static str = "PostioFocusRow";
        type Type = super::RowWidget;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_css_name("focusrow");
            class.set_accessible_role(gtk::AccessibleRole::Row);
        }
    }

    impl ObjectImpl for RowWidget {
        fn constructed(&self) {
            self.parent_constructed();
            let click = gtk::GestureClick::new();
            click.connect_pressed(glib::clone!(
                #[weak(rename_to = row)]
                self.obj(),
                move |gesture, _, x, y| {
                    if row.press_at(x as f32, y as f32) || row.press_chevron(x as f32, y as f32) {
                        gesture.set_state(gtk::EventSequenceState::Claimed);
                        return;
                    }
                    let held = gesture.current_event_state()
                        | row
                            .imp()
                            .held
                            .get()
                            .unwrap_or_else(gdk::ModifierType::empty);
                    let pick = if held.contains(gdk::ModifierType::CONTROL_MASK) {
                        Some(Pick::Toggle)
                    } else if held.contains(gdk::ModifierType::SHIFT_MASK) {
                        Some(Pick::Range)
                    } else {
                        None
                    };
                    if let (Some(pick), Some(item), Some(handler)) = (
                        pick,
                        row.item().filter(|item| item.as_conversation().is_some()),
                        row.imp().on_pick.borrow().clone(),
                    ) {
                        handler(&item, pick);
                        gesture.set_state(gtk::EventSequenceState::Claimed);
                    }
                }
            ));
            self.obj().add_controller(click);
        }

        fn dispose(&self) {
            self.obj().unbind();
            if let Some(button) = self.copy_code.take() {
                button.unparent();
            }
        }
    }

    impl WidgetImpl for RowWidget {
        fn measure(&self, orientation: gtk::Orientation, _for_size: i32) -> (i32, i32, i32, i32) {
            match orientation {
                gtk::Orientation::Vertical => {
                    let height = self.obj().height();
                    (height, height, -1, -1)
                }
                _ => (0, 0, -1, -1),
            }
        }

        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            self.parent_size_allocate(width, height, baseline);
            let Some(button) = self.copy_code.borrow().as_ref().cloned() else {
                return;
            };
            let [x, y, width, height] = self.copy_code_bounds.get();
            if width <= 0.0 || height <= 0.0 {
                return;
            }
            let (_, natural_width, _, _) = button.measure(gtk::Orientation::Horizontal, -1);
            let (_, natural_height, _, _) = button.measure(gtk::Orientation::Vertical, -1);
            let width = width.max(natural_width as f32);
            let height = height.max(natural_height as f32);
            button.size_allocate(
                &gtk::Allocation::new(x as i32, y as i32, width as i32, height as i32),
                -1,
            );
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            self.obj().draw(snapshot);
            let [_, _, width, height] = self.copy_code_bounds.get();
            if width <= 0.0 || height <= 0.0 {
                return;
            }
            if let Some(button) = self.copy_code.borrow().as_ref() {
                self.obj().snapshot_child(button, snapshot);
            }
        }

        /// The row's height follows the text scale, and a change to it is a system setting: say so,
        /// or the measured height is kept.
        fn system_setting_changed(&self, setting: &gtk::SystemSetting) {
            self.parent_system_setting_changed(setting);
            if matches!(
                *setting,
                gtk::SystemSetting::Dpi | gtk::SystemSetting::FontName
            ) {
                self.obj().queue_resize();
            }
        }
    }
}

glib::wrapper! {
    pub struct RowWidget(ObjectSubclass<imp::RowWidget>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for RowWidget {
    fn default() -> Self {
        glib::Object::new()
    }
}

pub(super) struct Palette {
    pub(super) ink: gdk::RGBA,
    pub(super) dim: gdk::RGBA,
    pub(super) rule: gdk::RGBA,
    pub(super) raised: gdk::RGBA,
    pub(super) accent: gdk::RGBA,
    pub(super) accent_hue: f64,
    pub(super) ground: gdk::RGBA,
}

impl Palette {
    pub(super) fn of(widget: &RowWidget) -> Self {
        let ink = widget.color();
        let faded = |by: f32| {
            let mut colour = ink;
            colour.set_alpha(ink.alpha() * by);
            colour
        };
        let manager = adw::StyleManager::default();
        let accent = manager.accent_color().to_standalone_rgba(manager.is_dark());
        Palette {
            ink,
            dim: faded(0.55),
            rule: faded(0.18),
            raised: faded(0.06),
            accent,
            accent_hue: rgb(&accent).hue(),
            #[allow(deprecated)]
            ground: widget
                .style_context()
                .lookup_color("window_bg_color")
                .unwrap_or(ink),
        }
    }
}

fn rgb(colour: &gdk::RGBA) -> Rgb {
    let byte = |channel: f32| (channel * 255.0).round().clamp(0.0, 255.0) as u8;
    Rgb::new(
        byte(colour.red()),
        byte(colour.green()),
        byte(colour.blue()),
    )
}

pub(super) fn rgba(colour: Rgb) -> gdk::RGBA {
    gdk::RGBA::new(
        f32::from(colour.r) / 255.0,
        f32::from(colour.g) / 255.0,
        f32::from(colour.b) / 255.0,
        1.0,
    )
}

impl RowWidget {
    pub fn set_keymap(&self, keymap: SharedKeymap) {
        self.imp().keymap.replace(Some(keymap));
        self.announce();
        self.queue_draw();
    }

    pub fn set_capture(&self, capture: Rc<std::cell::Cell<bool>>) {
        self.imp().capture.replace(Some(capture));
        self.announce();
        self.queue_draw();
    }

    pub fn set_selection(&self, picked: postio_ui::selection::SelectionState) {
        self.imp().picked.replace(Some(picked));
        self.queue_draw();
    }

    pub fn is_picked(&self) -> bool {
        let Some(id) = self.imp().item.borrow().as_ref().map(FocusRow::id) else {
            return false;
        };
        self.imp()
            .picked
            .borrow()
            .as_ref()
            .is_some_and(|picked| picked.contains(id))
    }

    pub fn bind(&self, row: &RowObject) {
        self.unbind();
        let handler = row.connect_changed({
            let widget = self.downgrade();
            move |row| {
                if let Some(widget) = widget.upgrade() {
                    widget.show(row);
                }
            }
        });
        self.imp().bound.replace(Some((row.clone(), handler)));
        self.show(row);
    }

    pub fn set_cursor_here(&self, here: bool) {
        if self.imp().here.replace(here) != here {
            self.queue_draw();
        }
    }

    pub fn set_on_chevron(&self, handler: ChevronHandler) {
        self.imp().on_chevron.replace(Some(handler));
    }

    pub fn set_identities(&self, me: SharedMe) {
        self.imp().me.replace(Some(me));
        self.queue_draw();
    }

    fn press_chevron(&self, x: f32, y: f32) -> bool {
        let Some(item) = self.item() else {
            return false;
        };
        if item
            .as_conversation()
            .is_none_or(|row| row.summary.message_count < 2)
            || !(CHEVRON_X - 6.0..=CHEVRON_X + ICON + 6.0).contains(&x)
            || y < 0.0
            || y > self.height() as f32
        {
            return false;
        }
        let handler = self.imp().on_chevron.borrow().clone();
        let expanded = self.imp().expanded.get();
        match handler {
            Some(handler) => {
                handler(&item, expanded);
                true
            }
            None => false,
        }
    }

    pub fn is_cursor_here(&self) -> bool {
        self.imp().here.get()
    }

    pub fn child(&self) -> Option<ChildRowView> {
        self.imp()
            .child
            .borrow()
            .as_ref()
            .map(|(view, _)| view.clone())
    }

    pub fn is_expanded(&self) -> bool {
        self.imp().expanded.get()
    }

    pub(super) fn set_drawn(&self, drawn: Drawn) {
        self.imp().drawn.replace(drawn);
    }

    pub fn unbind(&self) {
        if let Some((row, handler)) = self.imp().bound.take() {
            row.disconnect(handler);
        }
    }

    /// "Loading" while its page has not arrived.
    pub fn spoken(&self) -> String {
        if let Some((child, _)) = self.imp().child.borrow().as_ref() {
            return super::child::spoken(child);
        }
        self.imp()
            .item
            .borrow()
            .as_ref()
            .map_or_else(|| "Loading".to_owned(), spoken)
    }

    fn sync_copy_code(&self) {
        let code = self
            .imp()
            .item
            .borrow()
            .as_ref()
            .and_then(FocusRow::as_conversation)
            .and_then(|row| row.summary.representative.validation_code.clone());
        let mut held = self.imp().copy_code.borrow_mut();
        let Some(code) = code else {
            if let Some(button) = held.take() {
                button.unparent();
            }
            self.imp().copy_code_value.borrow_mut().clear();
            self.imp().copy_code_bounds.set([0.0; 4]);
            return;
        };
        *self.imp().copy_code_value.borrow_mut() = code;
        if held.is_some() {
            return;
        }
        let button = gtk::Button::with_label(postio_ui::focus_row::COPY_CODE);
        button.add_css_class("flat");
        button.add_css_class("postio-chip-base");
        button.add_css_class("focus-row-copy-code");
        button.set_valign(gtk::Align::Center);
        button.set_can_focus(true);
        button.update_property(&[gtk::accessible::Property::Label(
            postio_ui::focus_row::COPY_CODE,
        )]);
        button.set_parent(self);
        button.connect_clicked({
            let row = self.downgrade();
            move |_| {
                let Some(row) = row.upgrade() else {
                    return;
                };
                let code = row.imp().copy_code_value.borrow().clone();
                if code.is_empty() {
                    return;
                }
                if let Some(display) = gdk::Display::default() {
                    display.clipboard().set_text(&code);
                    let _ = row.activate_action(crate::chrome::CODE_COPIED_ACTION, None);
                }
            }
        });
        held.replace(button);
    }

    pub fn code_shown(&self) -> Option<String> {
        self.imp().drawn.borrow().code.clone()
    }

    pub fn copy_code_button(&self) -> Option<gtk::Button> {
        self.imp().copy_code.borrow().clone()
    }

    /// The caps drawn beside the marker's actions are pixels and say nothing, so their keys go as
    /// shortcuts.
    fn announce(&self) {
        self.update_property(&[gtk::accessible::Property::Label(&self.spoken())]);
        let keys = self.action_keys();
        if keys.is_empty() {
            self.reset_property(gtk::AccessibleProperty::KeyShortcuts);
        } else {
            self.update_property(&[gtk::accessible::Property::KeyShortcuts(&keys)]);
        }
    }

    fn action_keys(&self) -> String {
        let Some(line) = self.marker_line() else {
            return String::new();
        };
        let keymap = self.imp().keymap.borrow().clone();
        let Some(keymap) = keymap else {
            return String::new();
        };
        let keymap = keymap.borrow();
        line.actions
            .iter()
            .filter_map(|(command, _)| postio_ui::hints::key(&keymap, *command))
            .map(|key| postio_ui::hints::shortcut(&key))
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn marker_line(&self) -> Option<postio_ui::focus_row::MarkerLine> {
        let item = self.imp().item.borrow().clone()?;
        let row = item.as_conversation()?;
        let marker = row.summary.marker.as_ref()?;
        let capture = self
            .imp()
            .capture
            .borrow()
            .as_ref()
            .is_some_and(|capture| capture.get());
        Some(
            marker_line(
                marker,
                (postio_ui::clock::now()).clone().timestamp(),
                &jiff::tz::TimeZone::system(),
            )
            .capturing(capture),
        )
    }

    pub fn drawn(&self) -> Drawn {
        self.imp().drawn.borrow().clone()
    }

    /// Public so a test presses the button a person presses without synthesizing a pointer event.
    pub fn press_at(&self, x: f32, y: f32) -> bool {
        let in_gutter = (GUTTER_CENTRE - GUTTER_HIT..=GUTTER_CENTRE + GUTTER_HIT).contains(&x);
        let Some(command) = self.imp().drawn.borrow().action_at(x, y).or(in_gutter
            .then_some(postio_core::CommandId::ToggleSelection)
            .filter(|_| {
                self.item()
                    .is_some_and(|item| item.as_conversation().is_some())
            }))
        else {
            return false;
        };
        let (Some(item), Some(handler)) = (
            self.imp().item.borrow().clone(),
            self.imp().on_action.borrow().clone(),
        ) else {
            return false;
        };
        handler(&item, command);
        true
    }

    pub fn set_on_pick(&self, handler: PickHandler) {
        self.imp().on_pick.replace(Some(handler));
    }

    /// How a test gives the row's real `GestureClick` a Ctrl or Shift it cannot read from a
    /// synthesized press.
    pub fn hold_modifiers(&self, modifiers: gdk::ModifierType) {
        self.imp().held.set(Some(modifiers));
    }

    pub fn set_on_action(&self, handler: ActionHandler) {
        self.imp().on_action.replace(Some(handler));
    }

    pub fn item(&self) -> Option<FocusRow> {
        self.imp().item.borrow().clone()
    }

    fn show(&self, row: &RowObject) {
        let height_before = self.height();
        self.imp()
            .child
            .replace(row.child_view().map(|view| (view, row.is_last_child())));
        self.imp().expanded.set(row.is_expanded());
        self.imp().item.replace(row.item());
        self.sync_copy_code();
        self.announce();
        if self.height() != height_before {
            self.queue_resize();
        }
        self.queue_draw();
    }

    pub fn height(&self) -> i32 {
        if self.imp().child.borrow().is_some() {
            return self.scaled(super::child::CHILD_HEIGHT).round() as i32;
        }
        match self.imp().item.borrow().as_ref() {
            Some(item) if item.two_lines() => self.scaled(TWO_LINES as f32).round() as i32,
            _ => self.one_line().round() as i32,
        }
    }

    /// Never below 1, so a small-text setting does not shrink a row under its target.
    fn text_scale(&self) -> f32 {
        // `gtk-xft-dpi` is 1024ths of a dot per inch; unset (-1) is 96.
        let dpi = self.settings().gtk_xft_dpi();
        if dpi <= 0 {
            return 1.0;
        }
        (dpi as f32 / 1024.0 / 96.0).max(1.0)
    }

    pub(super) fn scaled(&self, pixels: f32) -> f32 {
        pixels * self.text_scale()
    }

    fn one_line(&self) -> f32 {
        self.scaled(ONE_LINE as f32)
    }

    fn first_line(&self) -> f32 {
        self.scaled(FIRST_LINE)
    }

    fn second_line(&self) -> f32 {
        self.scaled(SECOND_LINE)
    }

    fn layout(&self, text: &str, bold: bool, scale: f64) -> pango::Layout {
        let layout = self.create_pango_layout(Some(text));
        // Text from mail is data, never markup: plain text, with weight and size as attributes.
        let attributes = pango::AttrList::new();
        if bold {
            attributes.insert(pango::AttrInt::new_weight(pango::Weight::Bold));
        }
        if (scale - 1.0).abs() > f64::EPSILON {
            attributes.insert(pango::AttrFloat::new_scale(scale));
        }
        layout.set_attributes(Some(&attributes));
        layout.set_single_paragraph_mode(true);
        layout.set_ellipsize(pango::EllipsizeMode::End);
        layout
    }

    pub(super) fn put(
        &self,
        snapshot: &gtk::Snapshot,
        layout: &pango::Layout,
        x: f32,
        middle: f32,
        room: f32,
        colour: &gdk::RGBA,
    ) -> f32 {
        layout.set_width((room.max(0.0) * pango::SCALE as f32) as i32);
        let (width, height) = layout.pixel_size();
        snapshot.save();
        snapshot.translate(&graphene::Point::new(x, middle - height as f32 / 2.0));
        snapshot.append_layout(layout, colour);
        snapshot.restore();
        width as f32
    }

    fn draw(&self, snapshot: &gtk::Snapshot) {
        let child = self.imp().child.borrow().clone();
        if let Some((view, last)) = child {
            self.draw_child(snapshot, &view, last);
            return;
        }
        let Some(item) = self.imp().item.borrow().clone() else {
            self.imp().drawn.replace(Drawn::default());
            self.draw_skeleton(snapshot);
            return;
        };
        let Some(row) = item.as_conversation() else {
            if let FocusRow::Digest(digest) = &item {
                self.draw_digest(snapshot, digest);
            }
            return;
        };
        let summary = &row.summary;
        let palette = Palette::of(self);
        let width = self.width() as f32;
        let two_lines = summary.marker.is_some();
        let middle = if two_lines {
            self.first_line()
        } else {
            self.one_line() / 2.0
        };
        let bold = summary.has_unread();
        let thread = (summary.message_count > 1).then(|| {
            postio_ui::focus_row::ThreadRowView::new(
                summary,
                &row.labels,
                &self
                    .imp()
                    .me
                    .borrow()
                    .as_ref()
                    .map(|me| me.borrow().clone())
                    .unwrap_or_default(),
                self.imp().expanded.get(),
                (postio_ui::clock::now()).clone(),
            )
        });
        let mut drawn = Drawn {
            bold,
            picked: self.is_picked(),
            ink: palette.ink,
            ..Drawn::default()
        };
        if drawn.picked {
            self.draw_picked(snapshot, &palette, middle);
        } else if bold {
            // The checked box stands where the dot would, as it stands where a digest's stack
            // would: both at once drew the check over it.
            let dot = graphene::Rect::new(GUTTER_CENTRE - DOT / 2.0, middle - DOT / 2.0, DOT, DOT);
            snapshot.push_rounded_clip(&gtk::gsk::RoundedRect::from_rect(dot, DOT / 2.0));
            snapshot.append_color(&palette.accent, &dot);
            snapshot.pop();
            drawn.dot = true;
        }

        if let Some(chevron) = thread.as_ref().and_then(|thread| thread.chevron) {
            let name = match chevron {
                postio_ui::focus_row::Chevron::Collapsed => "pan-end-symbolic",
                postio_ui::focus_row::Chevron::Expanded => "pan-down-symbolic",
            };
            self.draw_icon(snapshot, name, CHEVRON_X, middle - ICON / 2.0, &palette.dim);
        }

        // The trailing column first, from the right edge in, so the middle knows how much room it
        // has.
        let time = postio_ui::row::timestamp(summary.last_at, (postio_ui::clock::now()).clone());
        let time_layout = self.layout(&time, bold, 1.0);
        let (time_width, _) = time_layout.pixel_size();
        let mut trailing = width - TRAILING - time_width as f32;
        self.put(
            snapshot,
            &time_layout,
            trailing,
            middle,
            time_width as f32,
            &palette.ink,
        );
        let mut trailing_texts = vec![time];
        if let Some(code) = &summary.representative.validation_code {
            let (button_width, button_height) =
                self.copy_button_size(postio_ui::focus_row::COPY_CODE);
            trailing -= GAP + button_width;
            let bounds = [
                trailing,
                middle - button_height / 2.0,
                button_width,
                button_height,
            ];
            if self.imp().copy_code_bounds.replace(bounds) != bounds {
                self.queue_allocate();
            }
            drawn.copy_code_bounds = Some(bounds);
            let line = postio_ui::focus_row::validation_code_line(Some(code))
                .unwrap_or_else(|| code.clone());
            let layout = self.mono(&line, 0.9);
            let (line_width, _) = layout.pixel_size();
            trailing -= GAP + line_width as f32;
            self.put(
                snapshot,
                &layout,
                trailing,
                middle,
                line_width as f32,
                &palette.ink,
            );
            drawn.code = Some(line.clone());
            drawn.texts.push(line);
        }
        if let Some(state) = summary
            .representative
            .send_state
            .filter(|state| !matches!(state, DraftState::Editing | DraftState::Sent))
        {
            let word = postio_ui::row::send_state_word(state);
            let layout = self.layout(word, false, 1.0);
            let (word_width, _) = layout.pixel_size();
            trailing -= GAP + word_width as f32;
            let colour = if matches!(state, DraftState::Queued | DraftState::Sending) {
                &palette.dim
            } else {
                &palette.ink
            };
            self.put(
                snapshot,
                &layout,
                trailing,
                middle,
                word_width as f32,
                colour,
            );
            trailing_texts.push(word.to_owned());
        }
        if summary.has_attachments {
            trailing -= GAP + ICON;
            self.draw_icon(
                snapshot,
                "mail-attachment-symbolic",
                trailing,
                middle - ICON / 2.0,
                &palette.dim,
            );
        }
        if let Some(new) = thread.as_ref().and_then(|thread| thread.new.clone()) {
            let layout = self.layout(&new, true, 0.8);
            let (word_width, word_height) = layout.pixel_size();
            let boxed = word_width as f32 + 14.0;
            trailing -= GAP + boxed;
            let frame = graphene::Rect::new(
                trailing,
                middle - (word_height as f32 + 6.0) / 2.0,
                boxed,
                word_height as f32 + 6.0,
            );
            // Filled in the row's ink, not the accent (the accent is reserved).
            snapshot.push_rounded_clip(&gtk::gsk::RoundedRect::from_rect(
                frame,
                (word_height as f32 + 6.0) / 2.0,
            ));
            snapshot.append_color(&palette.ink, &frame);
            snapshot.pop();
            self.put(
                snapshot,
                &layout,
                trailing + 7.0,
                middle,
                word_width as f32,
                &palette.ground,
            );
            trailing_texts.push(new);
        }
        for badge in thread
            .iter()
            .filter_map(|thread| thread.muted_badge.clone())
            .chain(postio_ui::focus_row::blocked_badge(summary))
        {
            let layout = self.layout(&badge, false, 0.9);
            let (width, _) = layout.pixel_size();
            trailing -= GAP + width as f32;
            self.put(
                snapshot,
                &layout,
                trailing,
                middle,
                width as f32,
                &palette.dim,
            );
            trailing_texts.push(badge);
        }
        let end = trailing - GAP;

        let sender = match thread.as_ref() {
            Some(thread) if summary.representative.send_state.is_none() => {
                thread.participants.clone()
            }
            _ => postio_ui::focus_row::row_names(&summary.representative),
        };
        let columns = postio_ui::focus_row::row_columns(width);
        let sender_layout = self.layout(&sender, bold, 1.0);
        let sender_room = columns.sender_width.min(end - columns.sender_x);
        let count = count_badge(summary.message_count);
        let badge = count.as_ref().map(|count| self.layout(count, false, 0.8));
        let badge_box = badge.as_ref().map(|badge| {
            let (width, height) = badge.pixel_size();
            (width as f32, height as f32, width as f32 + 10.0)
        });
        let names_room = match badge_box {
            Some((_, _, boxed)) => (sender_room - GAP - boxed).max(0.0),
            None => sender_room,
        };
        let names_width = self.put(
            snapshot,
            &sender_layout,
            columns.sender_x,
            middle,
            names_room,
            &palette.ink,
        );
        drawn.texts.push(sender);
        if let (Some(count), Some(badge), Some((badge_width, badge_height, boxed))) =
            (count, badge.as_ref(), badge_box)
        {
            let x = columns.sender_x + names_width + GAP;
            let frame = graphene::Rect::new(
                x,
                middle - (badge_height + 4.0) / 2.0,
                boxed,
                badge_height + 4.0,
            );
            snapshot.append_border(
                &gtk::gsk::RoundedRect::from_rect(frame, 4.0),
                &[1.0; 4],
                &[palette.rule; 4],
            );
            self.put(snapshot, badge, x + 5.0, middle, badge_width, &palette.dim);
            drawn.texts.push(count);
        }

        let subject = summary.representative.subject.clone().unwrap_or_default();
        let subject_layout = self.layout(&subject, bold, 1.0);
        let mut x = columns.subject_x;
        x += self.put(snapshot, &subject_layout, x, middle, end - x, &palette.ink);
        drawn.texts.push(subject);

        for label in row.labels.iter().take(MAX_PILLS) {
            let name = self.layout(&label.name, false, 0.85);
            let (name_width, _) = name.pixel_size();
            let pill = PILL_PAD + PILL_DOT + 5.0 + name_width as f32 + PILL_PAD;
            if x + GAP + pill > end {
                break;
            }
            x += GAP;
            let colour = rgba(label_colour(
                &label.name,
                label.color.as_deref().and_then(Rgb::from_hex),
                palette.accent_hue,
            ));
            let frame = graphene::Rect::new(x, middle - PILL_HEIGHT / 2.0, pill, PILL_HEIGHT);
            let outline = gtk::gsk::RoundedRect::from_rect(frame, PILL_HEIGHT / 2.0);
            snapshot.append_border(&outline, &[1.0; 4], &[palette.rule; 4]);
            let dot =
                graphene::Rect::new(x + PILL_PAD, middle - PILL_DOT / 2.0, PILL_DOT, PILL_DOT);
            snapshot.push_rounded_clip(&gtk::gsk::RoundedRect::from_rect(dot, PILL_DOT / 2.0));
            snapshot.append_color(&colour, &dot);
            snapshot.pop();
            self.put(
                snapshot,
                &name,
                x + PILL_PAD + PILL_DOT + 5.0,
                middle,
                name_width as f32,
                &palette.ink,
            );
            drawn.pills.push((label.name.clone(), colour));
            x += pill;
        }

        let latest = thread.as_ref().map(|thread| thread.latest_line.as_str());
        if let Some(preview) = latest
            .filter(|line| !line.is_empty())
            .or(summary.representative.preview.as_deref())
            && end - (x + GAP) >= LEAST_FIRST_LINE
        {
            let preview_layout = self.layout(preview, false, 1.0);
            self.put(
                snapshot,
                &preview_layout,
                x + GAP,
                middle,
                end - (x + GAP),
                &palette.dim,
            );
            drawn.texts.push(preview.to_owned());
        }
        drawn.texts.extend(trailing_texts.into_iter().rev());
        if let Some(marker) = &summary.marker {
            self.draw_marker(snapshot, marker, &palette, &mut drawn);
        }
        self.imp().drawn.replace(drawn);
    }

    fn draw_marker(
        &self,
        snapshot: &gtk::Snapshot,
        marker: &postio_model::listing::MarkerSummary,
        palette: &Palette,
        drawn: &mut Drawn,
    ) {
        let capture = self
            .imp()
            .capture
            .borrow()
            .as_ref()
            .is_some_and(|capture| capture.get());
        let line = marker_line(
            marker,
            (postio_ui::clock::now()).clone().timestamp(),
            &jiff::tz::TimeZone::system(),
        )
        .capturing(capture);
        let width = self.width() as f32;
        let mark = if line.automated {
            palette.dim
        } else {
            drawn.accent = Some(palette.accent);
            palette.accent
        };

        // The actions first, from the right edge in, so the quote knows its room.
        let keymap = self.imp().keymap.borrow().clone();
        let mut right = width - TRAILING;
        let mut actions = Vec::new();
        for (command, words) in line.actions.iter().rev() {
            let key = keymap
                .as_ref()
                .and_then(|keymap| postio_ui::hints::key(&keymap.borrow(), *command));
            let label = self.layout(words, true, 0.92);
            let (label_width, _) = label.pixel_size();
            let cap = key.as_deref().map(|key| {
                let cap = self.mono(key, 0.72);
                let (cap_width, _) = cap.pixel_size();
                (cap, cap_width as f32 + 2.0 * KEYCAP_PAD)
            });
            let button = ACTION_PAD
                + label_width as f32
                + cap.as_ref().map_or(0.0, |(_, boxed)| 6.0 + boxed)
                + ACTION_PAD;
            right -= button;
            let frame = graphene::Rect::new(
                right,
                self.second_line() - ACTION_HEIGHT / 2.0,
                button,
                ACTION_HEIGHT,
            );
            drawn.actions.push((
                *command,
                (*words).to_owned(),
                [
                    right,
                    self.second_line() - ACTION_HEIGHT / 2.0,
                    button,
                    ACTION_HEIGHT,
                ],
            ));
            let outline = gtk::gsk::RoundedRect::from_rect(frame, 5.0);
            snapshot.push_rounded_clip(&outline);
            snapshot.append_color(&palette.raised, &frame);
            snapshot.pop();
            snapshot.append_border(&outline, &[1.0; 4], &[palette.rule; 4]);
            self.put(
                snapshot,
                &label,
                right + ACTION_PAD,
                self.second_line(),
                label_width as f32,
                &palette.ink,
            );
            let mut said = vec![(*words).to_owned()];
            if let (Some((cap, boxed)), Some(key)) = (cap, key) {
                let x = right + ACTION_PAD + label_width as f32 + 6.0;
                let (_, cap_height) = cap.pixel_size();
                let frame = graphene::Rect::new(
                    x,
                    self.second_line() - (cap_height as f32 + 2.0) / 2.0,
                    boxed,
                    cap_height as f32 + 2.0,
                );
                snapshot.append_border(
                    &gtk::gsk::RoundedRect::from_rect(frame, 3.0),
                    &[1.0; 4],
                    &[palette.rule; 4],
                );
                self.put(
                    snapshot,
                    &cap,
                    x + KEYCAP_PAD,
                    self.second_line(),
                    boxed,
                    &palette.dim,
                );
                said.push(key);
            }
            actions.push(said);
            right -= GAP;
        }
        if let Some(status) = line.status {
            let layout = self.layout(status, false, 0.92);
            let (status_width, _) = layout.pixel_size();
            right -= status_width as f32;
            self.put(
                snapshot,
                &layout,
                right,
                self.second_line(),
                status_width as f32,
                &palette.dim,
            );
            right -= GAP;
            drawn.texts.push(status.to_owned());
        }

        let mut x = postio_ui::focus_row::row_columns(width).marker_x;
        let chip = self.layout(line.chip, true, 0.85);
        let (chip_width, chip_height) = chip.pixel_size();
        let boxed = chip_width as f32 + 12.0;
        let frame = graphene::Rect::new(
            x,
            self.second_line() - (chip_height as f32 + 4.0) / 2.0,
            boxed,
            chip_height as f32 + 4.0,
        );
        snapshot.append_border(
            &gtk::gsk::RoundedRect::from_rect(frame, 4.0),
            &[1.0; 4],
            &[mark; 4],
        );
        self.put(
            snapshot,
            &chip,
            x + 6.0,
            self.second_line(),
            chip_width as f32,
            &mark,
        );
        drawn.texts.push(line.chip.to_owned());
        x += boxed + 10.0;
        if let Some(date) = &line.date {
            let layout = self.layout(date, true, 0.95);
            x += self.put(
                snapshot,
                &layout,
                x,
                self.second_line(),
                (right - x).max(0.0),
                &mark,
            ) + 10.0;
            drawn.texts.push(date.clone());
        }
        if let Some(note) = &line.note
            && right - x >= LEAST_FIRST_LINE
        {
            let layout = self.layout(note, false, 0.95);
            x += self.put(
                snapshot,
                &layout,
                x,
                self.second_line(),
                (right - x).max(0.0),
                &palette.ink,
            ) + 10.0;
            drawn.texts.push(note.clone());
        }
        if let Some(quote) = &line.quote
            && right - x >= LEAST_FIRST_LINE
        {
            let quoted = format!("\u{201c}{quote}\u{201d}");
            let layout = self.layout(&quoted, false, 0.95);
            let attributes = layout.attributes().unwrap_or_default();
            attributes.insert(pango::AttrInt::new_style(pango::Style::Italic));
            layout.set_attributes(Some(&attributes));
            self.put(snapshot, &layout, x, self.second_line(), right - x, &mark);
            drawn.texts.push(quoted);
        }
        for said in actions.into_iter().rev() {
            drawn.texts.extend(said);
        }
    }

    fn copy_button_size(&self, words: &str) -> (f32, f32) {
        if let Some(button) = self.imp().copy_code.borrow().as_ref() {
            let (_, width, _, _) = button.measure(gtk::Orientation::Horizontal, -1);
            let (_, height, _, _) = button.measure(gtk::Orientation::Vertical, -1);
            if width > 0 && height > 0 {
                return (width as f32, height as f32);
            }
        }
        let layout = self.layout(words, false, 0.9);
        let (width, height) = layout.pixel_size();
        (width as f32 + 18.0, (height as f32 + 10.0).max(24.0))
    }

    fn mono(&self, text: &str, scale: f64) -> pango::Layout {
        let layout = self.layout(text, false, scale);
        let attributes = layout.attributes().unwrap_or_default();
        attributes.insert(pango::AttrString::new_family("Adwaita Mono"));
        layout.set_attributes(Some(&attributes));
        layout
    }

    fn draw_digest(&self, snapshot: &gtk::Snapshot, digest: &postio_ui::focus_list::Digest) {
        let palette = Palette::of(self);
        let width = self.width() as f32;
        let middle = self.one_line() / 2.0;
        let mut drawn = Drawn {
            bold: true,
            picked: self.is_picked(),
            ink: palette.ink,
            ..Drawn::default()
        };
        if drawn.picked {
            self.draw_picked(snapshot, &palette, middle);
        } else {
            self.draw_icon(
                snapshot,
                "view-continuous-symbolic",
                GUTTER_CENTRE - ICON / 2.0,
                middle - ICON / 2.0,
                &palette.dim,
            );
        }

        let time = postio_ui::row::timestamp(digest.at, (postio_ui::clock::now()).clone());
        let time_layout = self.layout(&time, true, 1.0);
        let (time_width, _) = time_layout.pixel_size();
        let mut trailing = width - TRAILING - time_width as f32;
        self.put(
            snapshot,
            &time_layout,
            trailing,
            middle,
            time_width as f32,
            &palette.ink,
        );
        let mut trailing_texts = vec![time];
        let count = digest.count.to_string();
        let badge = self.layout(&count, false, 0.8);
        let (badge_width, badge_height) = badge.pixel_size();
        let boxed = badge_width as f32 + 10.0;
        trailing -= GAP + boxed;
        let frame = graphene::Rect::new(
            trailing,
            middle - (badge_height as f32 + 4.0) / 2.0,
            boxed,
            badge_height as f32 + 4.0,
        );
        snapshot.append_border(
            &gtk::gsk::RoundedRect::from_rect(frame, 4.0),
            &[1.0; 4],
            &[palette.rule; 4],
        );
        self.put(
            snapshot,
            &badge,
            trailing + 5.0,
            middle,
            badge_width as f32,
            &palette.dim,
        );
        trailing_texts.push(count);
        let end = trailing - GAP;

        let title = postio_ui::focus_row::digest_title(digest.cadence);
        let columns = postio_ui::focus_row::row_columns(width);
        let title_layout = self.layout(&title, true, 1.0);
        self.put(
            snapshot,
            &title_layout,
            columns.sender_x,
            middle,
            columns.sender_width.min(end - columns.sender_x),
            &palette.ink,
        );
        drawn.texts.push(title);
        let subject = postio_ui::focus_row::digest_subject(&digest.rule, digest.count);
        let subject_layout = self.layout(&subject, true, 1.0);
        let mut x = columns.subject_x;
        x += self.put(snapshot, &subject_layout, x, middle, end - x, &palette.ink);
        drawn.texts.push(subject);
        let senders: Vec<String> = digest
            .senders
            .iter()
            .map(|sender| sender.display().to_owned())
            .collect();
        let line = postio_ui::focus_row::digest_line(digest.summary_line.as_deref(), &senders);
        if !line.is_empty() && end - (x + GAP) >= LEAST_FIRST_LINE {
            let line_layout = self.layout(&line, false, 1.0);
            self.put(
                snapshot,
                &line_layout,
                x + GAP,
                middle,
                end - (x + GAP),
                &palette.dim,
            );
            drawn.texts.push(line);
        }
        drawn.texts.extend(trailing_texts.into_iter().rev());
        self.imp().drawn.replace(drawn);
    }

    /// Never the accent, which is the cursor's. The cursor's ring is drawn over it, so a selected
    /// row under the cursor still looks selected.
    fn draw_picked(&self, snapshot: &gtk::Snapshot, palette: &Palette, middle: f32) {
        snapshot.append_color(
            &palette.raised,
            &graphene::Rect::new(0.0, 0.0, self.width() as f32, self.height() as f32),
        );
        self.draw_icon(
            snapshot,
            "checkbox-checked-symbolic",
            GUTTER_CENTRE - ICON / 2.0,
            middle - ICON / 2.0,
            &palette.ink,
        );
    }

    pub(super) fn draw_icon(
        &self,
        snapshot: &gtk::Snapshot,
        name: &str,
        x: f32,
        y: f32,
        colour: &gdk::RGBA,
    ) {
        let theme = gtk::IconTheme::for_display(&self.display());
        let icon = theme.lookup_icon(
            name,
            &[],
            ICON as i32,
            self.scale_factor(),
            gtk::TextDirection::None,
            gtk::IconLookupFlags::empty(),
        );
        snapshot.save();
        snapshot.translate(&graphene::Point::new(x, y));
        icon.snapshot_symbolic(snapshot, f64::from(ICON), f64::from(ICON), &[*colour]);
        snapshot.restore();
    }

    /// Drawn from nothing but the row's own size, so a jump's 205 binds cost no read.
    fn draw_skeleton(&self, snapshot: &gtk::Snapshot) {
        let shade = |by: f32| {
            let mut shade = self.color();
            shade.set_alpha(shade.alpha() * by);
            shade
        };
        let middle = self.one_line() / 2.0;
        let columns = postio_ui::focus_row::row_columns(self.width() as f32);
        let room = (self.width() as f32 - columns.subject_x - TRAILING).max(0.0);
        for (shade, x, width) in [
            (shade(0.12), columns.sender_x, columns.sender_width * 0.6),
            (shade(0.07), columns.subject_x, room * 0.45),
        ] {
            snapshot.append_color(&shade, &graphene::Rect::new(x, middle - 5.0, width, 10.0));
        }
    }
}

pub fn spoken(item: &FocusRow) -> String {
    let Some(row) = item.as_conversation() else {
        let FocusRow::Digest(digest) = item else {
            return String::new();
        };
        return [
            postio_ui::focus_row::digest_title(digest.cadence),
            postio_ui::focus_row::digest_subject(&digest.rule, digest.count),
        ]
        .join(", ");
    };
    let summary = &row.summary;
    let mut parts = Vec::new();
    if let Some(from) = &summary.representative.from {
        parts.push(from.display().to_owned());
    }
    if let Some(subject) = &summary.representative.subject {
        parts.push(subject.clone());
    }
    if let Some(preview) = &summary.representative.preview {
        parts.push(preview.clone());
    }
    if let Some(code) = summary.representative.validation_code.as_deref() {
        parts.push(format!("{}: {code}", postio_ui::focus_row::CODE_LABEL));
    }
    if summary.has_unread() {
        parts.push("unread".to_owned());
    }
    if let Some(state) = summary
        .representative
        .send_state
        .filter(|state| !matches!(state, DraftState::Editing | DraftState::Sent))
    {
        parts.push(postio_ui::row::send_state_word(state).to_owned());
    }
    if let Some(marker) = &summary.marker {
        let line = marker_line(
            marker,
            (postio_ui::clock::now()).clone().timestamp(),
            &jiff::tz::TimeZone::system(),
        );
        let mut said = line.spoken.to_owned();
        if let Some(date) = &line.date {
            said.push(' ');
            said.push_str(date);
        }
        if let Some(quote) = &line.quote {
            said.push_str(&format!(": \u{201c}{quote}\u{201d}"));
        }
        if let Some(status) = line.status {
            said.push_str(&format!(", {status}"));
        }
        parts.push(said);
    }
    parts.join(", ")
}
