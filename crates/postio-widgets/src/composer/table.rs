use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;

use postio_body::Alignment;
use postio_core::{CommandId, Context, Keymap, registry};
use postio_ui::table_picker::{COMMANDS, TITLE, acts_on};

use crate::widgets::pickers::{Field, Picked, Picker, Row};

/// Tall enough for all ten rows: nothing the table can do is behind a scroll.
const LIST_HEIGHT: i32 = 344;

type Run = Rc<dyn Fn(CommandId)>;

fn aligns(command: CommandId) -> Option<Alignment> {
    match command {
        CommandId::TableAlignLeft => Some(Alignment::Left),
        CommandId::TableAlignCenter => Some(Alignment::Center),
        CommandId::TableAlignRight => Some(Alignment::Right),
        _ => None,
    }
}

pub(crate) struct TablePicker {
    picker: Rc<Picker>,
    keymap: RefCell<Keymap>,
    run: Run,
}

impl TablePicker {
    pub(super) fn new(keymap: &Keymap, run: impl Fn(CommandId) + 'static) -> Rc<Self> {
        let picker = Picker::new(keymap, TITLE, Field::None, "");
        picker.popover().add_css_class("postio-table-picker");
        picker.set_list_height(LIST_HEIGHT);
        let this = Rc::new(TablePicker {
            picker,
            keymap: RefCell::new(keymap.clone()),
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
        // The frame's own context gives every digit to `picker_choose_n`, so the table's keys are
        // asked first; that is what keeps them rebindable.
        this.picker.connect_own_keys(move |key, state| {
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
        (row, column): (u32, u32),
        alignment: Alignment,
        parent: &gtk::Widget,
        at: Option<&gtk::gdk::Rectangle>,
    ) {
        self.picker.set_target(&acts_on(row, column));
        let rows = COMMANDS
            .iter()
            .map(|command| Row {
                name: registry::get(*command).title.to_owned(),
                command: Some(*command),
                checked: aligns(*command) == Some(alignment),
                ..Row::default()
            })
            .collect();
        self.picker.set_rows(rows);
        self.picker.open(parent, at);
        if let Some(in_force) = COMMANDS
            .iter()
            .position(|command| aligns(*command) == Some(alignment))
        {
            self.picker.select_and_reveal(in_force);
        }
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
        if let Some(command) = COMMANDS.get(index) {
            self.picker.close();
            (self.run)(*command);
        }
    }

    fn chord(&self, key: gtk::gdk::Key, state: gtk::gdk::ModifierType) -> bool {
        let Some(chord) = crate::keys::chord(key, state) else {
            return false;
        };
        let Some(command) = self
            .keymap
            .borrow()
            .command_for(Context::TablePicker, &chord.to_string())
            .and_then(|action| action.as_str().parse::<CommandId>().ok())
            .filter(|command| COMMANDS.contains(command))
        else {
            return false;
        };
        self.picker.close();
        (self.run)(command);
        true
    }
}
