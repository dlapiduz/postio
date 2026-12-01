//! The move and new-folder pickers the controller drives: it owns what they act on and list, so the
//! "Create folder" row and what it does are the controller's, as on the terminal and the Mac.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::gdk;
use gtk::prelude::*;
use postio_core::CommandId;
use postio_core::Keymap;
use postio_focus::{Input, PickerKind, PickerView};
use postio_ui::pickers;
use postio_widgets::widgets::pickers::{Field, Picked, Picker, Row};

type Handler = Rc<dyn Fn(Input)>;

pub fn drives(kind: PickerKind) -> bool {
    matches!(kind, PickerKind::Move | PickerKind::NewFolder)
}

/// The move picker's "Create folder" row is where a pointer makes a folder.
pub fn controls() -> Vec<CommandId> {
    vec![CommandId::CreateFolder]
}

pub struct ControllerPicker {
    kind: PickerKind,
    picker: Rc<Picker>,
    tokens: RefCell<Vec<u64>>,
    handler: RefCell<Option<Handler>>,
    /// Raised while the controller is closing it, so its going is not said back as a person's.
    closing: Cell<bool>,
}

impl ControllerPicker {
    pub fn new(keymap: &Keymap, kind: PickerKind) -> Rc<Self> {
        let (title, field) = match kind {
            PickerKind::NewFolder => (pickers::NEW_FOLDER_TITLE, pickers::NEW_FOLDER_FIELD),
            _ => (pickers::MOVE_TITLE, pickers::MOVE_FILTER),
        };
        let picker = Picker::new(keymap, title, Field::Filter(field), "");
        let this = Rc::new(ControllerPicker {
            kind,
            picker,
            tokens: RefCell::default(),
            handler: RefCell::default(),
            closing: Cell::new(false),
        });
        let weak = Rc::downgrade(&this);
        this.picker.connect_picked({
            let weak = weak.clone();
            move |picked| {
                if let Some(this) = weak.upgrade() {
                    let index = match picked {
                        Picked::Choose(index) => Some(index),
                        Picked::Confirm { selected, .. } => selected,
                        Picked::Verb { index, verb } => {
                            if let Some(token) = this.token_at(index) {
                                this.say(Input::PickerVerb { token, verb });
                            }
                            return;
                        }
                        Picked::Renamed { index, name } => {
                            if let Some(token) = this.token_at(index) {
                                let filter = name.trim().to_owned();
                                // Before the filter follows the new name, as in the places: a
                                // redraw retires the token.
                                this.say(Input::PickerRenameTo { token, name });
                                this.picker.entry().set_text(&filter);
                            }
                            return;
                        }
                        Picked::Toggle(_) => None,
                    };
                    let token = index.and_then(|index| this.tokens.borrow().get(index).copied());
                    match (token, picked) {
                        (Some(token), _) => this.say(Input::PickerChoose(token)),
                        // Return on a name typed before its row is drawn: the controller makes it.
                        (None, Picked::Confirm { .. }) => {
                            this.say(Input::Command(CommandId::PickerConfirm));
                        }
                        (None, _) => {}
                    }
                }
            }
        });
        this.picker.connect_field_changed({
            let weak = weak.clone();
            move |text| {
                if let Some(this) = weak.upgrade() {
                    this.say(Input::PickerTyped {
                        text: text.to_owned(),
                    });
                }
            }
        });
        this.picker.connect_closed(move || {
            if let Some(this) = weak.upgrade()
                && !this.closing.get()
            {
                this.say(Input::SurfaceClosed(postio_focus::SurfaceKind::Picker));
            }
        });
        this
    }

    pub fn kind(&self) -> PickerKind {
        self.kind
    }

    pub fn picker(&self) -> &Rc<Picker> {
        &self.picker
    }

    fn token_at(&self, index: usize) -> Option<u64> {
        self.tokens.borrow().get(index).copied()
    }

    pub fn rename(&self, token: u64, name: &str) {
        let index = self.tokens.borrow().iter().position(|each| *each == token);
        if let Some(index) = index {
            self.picker
                .rename(index, name, &postio_ui::places::renaming_footer());
        }
    }

    pub fn connect_input(&self, handler: impl Fn(Input) + 'static) {
        self.handler.replace(Some(Rc::new(handler)));
    }

    fn say(&self, input: Input) {
        let handler = self.handler.borrow().clone();
        if let Some(handler) = handler {
            handler(input);
        }
    }

    pub fn open(
        &self,
        view: &PickerView,
        parent: &impl IsA<gtk::Widget>,
        rect: Option<&gdk::Rectangle>,
    ) {
        self.picker.set_target(&view.target);
        self.picker.set_footnote(&view.footnote);
        self.show_rows(view);
        self.picker.open(parent, rect);
    }

    pub fn show_rows(&self, view: &PickerView) {
        self.tokens
            .replace(view.rows.iter().map(|row| row.token).collect());
        self.picker.set_rows(
            view.rows
                .iter()
                .map(|row| Row {
                    section: row.section.clone(),
                    name: row.name.clone(),
                    detail: row.detail.clone(),
                    numbered: row.key.is_some(),
                    ..Row::default()
                })
                .collect(),
        );
        let current = view
            .current
            .and_then(|current| view.rows.iter().position(|row| row.token == current));
        if let Some(index) = current {
            self.picker.select(index);
        }
    }

    pub fn close(&self) {
        self.closing.set(true);
        self.picker.close();
        self.closing.set(false);
    }
}
