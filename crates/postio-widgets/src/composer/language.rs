use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;
use postio_body::{EditIntent, Language};
use postio_core::Keymap;
use postio_ui::format_picker::{
    LANGUAGE_ACTS_ON, LANGUAGE_FIELD, LANGUAGE_TITLE, RecentLanguages, language_typed,
};

use super::surface::ComposerSurface;
use crate::widgets::pickers::{Field, Picked, Picker, Row};

pub(crate) struct LanguagePicker {
    picker: Rc<Picker>,
    recent: RefCell<RecentLanguages>,
    shown: RefCell<Vec<Language>>,
    body: Rc<dyn ComposerSurface>,
}

impl LanguagePicker {
    pub(super) fn new(keymap: &Keymap, body: Rc<dyn ComposerSurface>) -> Rc<Self> {
        let this = Rc::new(LanguagePicker {
            picker: Picker::new(keymap, LANGUAGE_TITLE, Field::Filter(LANGUAGE_FIELD), ""),
            recent: RefCell::default(),
            shown: RefCell::default(),
            body,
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
        this.picker.connect_field_changed(move |typed| {
            if let Some(this) = weak.upgrade() {
                this.picker.set_field_hint("");
                this.show(typed);
            }
        });
        this
    }

    pub(super) fn picker(&self) -> &Rc<Picker> {
        &self.picker
    }

    pub(super) fn open(&self, not_the_text_view: &gtk::Widget) {
        self.picker.set_target(LANGUAGE_ACTS_ON);
        self.picker.set_field_hint("");
        self.show("");
        let caret = self.body.caret_rect();
        let at = self
            .body
            .widget()
            .compute_point(
                not_the_text_view,
                &gtk::graphene::Point::new(caret.x() as f32, caret.y() as f32),
            )
            .map_or(caret, |at| {
                gtk::gdk::Rectangle::new(
                    at.x() as i32,
                    at.y() as i32,
                    caret.width(),
                    caret.height(),
                )
            });
        self.picker.open(not_the_text_view, Some(&at));
    }

    fn show(&self, typed: &str) {
        let typed = typed.trim().to_lowercase();
        let shown: Vec<Language> = self
            .recent
            .borrow()
            .presets()
            .iter()
            .filter(|language| language.as_str().to_lowercase().starts_with(&typed))
            .cloned()
            .collect();
        self.picker.set_footnote(if shown.is_empty() {
            postio_ui::format_picker::LANGUAGE_NONE_YET
        } else {
            ""
        });
        self.picker.set_rows(
            shown
                .iter()
                .map(|language| Row {
                    name: language.as_str().to_owned(),
                    numbered: typed.is_empty(),
                    ..Row::default()
                })
                .collect(),
        );
        self.shown.replace(shown);
    }

    fn picked(&self, picked: Picked) {
        let chosen = match picked {
            Picked::Choose(index)
            | Picked::Confirm {
                selected: Some(index),
                ..
            } => self.shown.borrow().get(index).cloned().map(Some),
            Picked::Confirm {
                typed,
                selected: None,
            } => match language_typed(&typed) {
                Ok(language) => Some(language),
                Err(reason) => {
                    self.picker.set_field_hint(reason);
                    None
                }
            },
            Picked::Toggle(_) | Picked::Verb { .. } | Picked::Renamed { .. } => None,
        };
        let Some(language) = chosen else { return };
        if let Some(language) = &language {
            self.recent.borrow_mut().used(language.clone());
        }
        self.picker.close();
        self.body.apply(EditIntent::SetLanguage(language));
    }
}
