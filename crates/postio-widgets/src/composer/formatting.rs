use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;
use postio_core::{CommandId, Context, Keymap};
use postio_ui::format_picker::{FormatPicker, TITLE};

use crate::widgets::pickers::{Field, Picked, Picker, Row};

const FILTER: &str = "Filter formatting";
const ESC_TO_CLOSE: &str = "Esc to close";
const LIST_HEIGHT: i32 = 300;
const LEVELS: [CommandId; 7] = [
    CommandId::NormalText,
    CommandId::Heading1,
    CommandId::Heading2,
    CommandId::Heading3,
    CommandId::Heading4,
    CommandId::Heading5,
    CommandId::Heading6,
];

type Run = Rc<dyn Fn(CommandId)>;

#[derive(Clone, Copy)]
struct Shown {
    command: CommandId,
    unavailable: Option<&'static str>,
    in_force: bool,
}

pub(crate) struct FormattingPicker {
    picker: Rc<Picker>,
    keymap: RefCell<Keymap>,
    model: RefCell<Option<FormatPicker>>,
    shown: RefCell<Vec<Shown>>,
    run: Run,
}

impl FormattingPicker {
    pub(super) fn new(keymap: &Keymap, run: impl Fn(CommandId) + 'static) -> Rc<Self> {
        let picker = Picker::new(keymap, TITLE, Field::Filter(FILTER), "");
        picker.popover().add_css_class("postio-format-picker");
        picker.set_list_height(LIST_HEIGHT);
        let this = Rc::new(FormattingPicker {
            picker,
            keymap: RefCell::new(keymap.clone()),
            model: RefCell::default(),
            shown: RefCell::default(),
            run: Rc::new(run),
        });
        let weak = Rc::downgrade(&this);
        this.picker.connect_picked({
            let weak = weak.clone();
            move |picked| {
                if let Some(this) = weak.upgrade() {
                    this.picked(picked);
                }
            }
        });
        this.picker.connect_field_changed({
            let weak = weak.clone();
            move |typed| {
                if let Some(this) = weak.upgrade() {
                    this.show(typed);
                }
            }
        });
        this.picker.connect_unanswered(move |key, state| {
            weak.upgrade().is_some_and(|this| this.chord(key, state))
        });
        this
    }

    pub(super) fn picker(&self) -> &Rc<Picker> {
        &self.picker
    }

    pub(super) fn set_keymap(&self, keymap: &Keymap) {
        self.keymap.replace(keymap.clone());
        self.picker.set_keymap(keymap);
    }

    pub(super) fn open(
        &self,
        model: FormatPicker,
        parent: &gtk::Widget,
        at: Option<&gtk::gdk::Rectangle>,
    ) {
        self.picker.set_target(&model.acts_on());
        self.model.replace(Some(model));
        self.show("");
        self.picker.open(parent, at);
        let block = self.shown.borrow().iter().rposition(|row| row.in_force);
        if let Some(block) = block {
            self.picker.select_and_reveal(block);
        }
    }

    fn show(&self, typed: &str) {
        let model = self.model.borrow();
        let Some(model) = model.as_ref() else { return };
        let mut shown = Vec::new();
        let mut rows = Vec::new();
        for group in model.groups(typed) {
            for (index, row) in group.rows.iter().enumerate() {
                shown.push(Shown {
                    command: row.command,
                    unavailable: row.unavailable,
                    in_force: row.in_force,
                });
                rows.push(Row {
                    section: (index == 0).then(|| group.title.to_owned()),
                    name: row.title.to_owned(),
                    detail: row
                        .unavailable
                        .map(str::to_owned)
                        .or_else(|| row.sequence.clone())
                        .unwrap_or_default(),
                    checked: row.in_force,
                    command: Some(row.command),
                    ..Row::default()
                });
            }
        }
        let empty = model.empty(typed);
        self.picker.set_field_hint(empty.as_deref().unwrap_or(""));
        self.picker
            .set_footnote(if empty.is_some() { ESC_TO_CLOSE } else { "" });
        let digits = if typed.trim().is_empty() {
            LEVELS
                .iter()
                .enumerate()
                .filter_map(|(digit, level)| {
                    shown
                        .iter()
                        .position(|row| row.command == *level)
                        .map(|row| (digit, row))
                })
                .collect()
        } else {
            Vec::new()
        };
        self.picker.set_digits(digits);
        self.picker.set_rows(rows);
        self.shown.replace(shown);
    }

    fn picked(&self, picked: Picked) {
        let index = match picked {
            Picked::Choose(index)
            | Picked::Confirm {
                selected: Some(index),
                ..
            } => index,
            _ => return,
        };
        let Some(Shown {
            command,
            unavailable,
            ..
        }) = self.shown.borrow().get(index).copied()
        else {
            return;
        };
        if let Some(reason) = unavailable {
            self.picker.set_field_hint(reason);
            return;
        }
        self.picker.close();
        (self.run)(command);
    }

    fn chord(&self, key: gtk::gdk::Key, state: gtk::gdk::ModifierType) -> bool {
        let Some(chord) = crate::keys::chord(key, state) else {
            return false;
        };
        let Some(action) = self
            .keymap
            .borrow()
            .command_for(Context::Composer, &chord.to_string())
        else {
            return false;
        };
        let Ok(command) = action.as_str().parse::<CommandId>() else {
            return false;
        };
        if !self
            .shown
            .borrow()
            .iter()
            .any(|shown| shown.command == command)
            && !LEVELS.contains(&command)
        {
            return false;
        }
        self.picker.close();
        (self.run)(command);
        true
    }
}
