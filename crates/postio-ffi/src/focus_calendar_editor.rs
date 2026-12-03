use postio_model::calendar::EditScope;
use postio_ui::calendar::editor::{self as editor, EditorField, EditorView};
use postio_ui::calendar::quick_add::QuickAddView;

use crate::Session;
use crate::focus_surfaces::FocusHintFfi;

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum EditorFieldFfi {
    Title,
    Starts,
    Ends,
    Location,
    People,
    Notes,
}

impl From<EditorField> for EditorFieldFfi {
    fn from(field: EditorField) -> Self {
        match field {
            EditorField::Title => Self::Title,
            EditorField::Starts => Self::Starts,
            EditorField::Ends => Self::Ends,
            EditorField::Location => Self::Location,
            EditorField::People => Self::People,
            EditorField::Notes => Self::Notes,
        }
    }
}

impl From<EditorFieldFfi> for EditorField {
    fn from(field: EditorFieldFfi) -> Self {
        match field {
            EditorFieldFfi::Title => Self::Title,
            EditorFieldFfi::Starts => Self::Starts,
            EditorFieldFfi::Ends => Self::Ends,
            EditorFieldFfi::Location => Self::Location,
            EditorFieldFfi::People => Self::People,
            EditorFieldFfi::Notes => Self::Notes,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum EditScopeFfi {
    This,
    ThisAndFollowing,
    All,
}

impl From<EditScope> for EditScopeFfi {
    fn from(scope: EditScope) -> Self {
        match scope {
            EditScope::This => Self::This,
            EditScope::ThisAndFollowing => Self::ThisAndFollowing,
            EditScope::All => Self::All,
        }
    }
}

impl From<EditScopeFfi> for EditScope {
    fn from(scope: EditScopeFfi) -> Self {
        match scope {
            EditScopeFfi::This => Self::This,
            EditScopeFfi::ThisAndFollowing => Self::ThisAndFollowing,
            EditScopeFfi::All => Self::All,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EditorFieldValueFfi {
    pub field: EditorFieldFfi,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ScopeChoiceFfi {
    pub scope: EditScopeFfi,
    pub sentence: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GuestSwitchFfi {
    pub said: String,
    pub on: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EventEditorFfi {
    pub heading: String,
    pub fields: Vec<EditorFieldValueFfi>,
    pub when: String,
    pub when_is_error: bool,
    pub scope: Option<EditScopeFfi>,
    pub scopes: Vec<ScopeChoiceFfi>,
    pub guests: Option<GuestSwitchFfi>,
    pub error: Option<String>,
    pub keys: Vec<FocusHintFfi>,
    pub suggestions: Vec<String>,
}

impl From<EditorView> for EventEditorFfi {
    fn from(view: EditorView) -> Self {
        let (when, when_is_error) = match view.when {
            Ok(when) => (when, false),
            Err(error) => (error, true),
        };
        EventEditorFfi {
            heading: view.heading,
            fields: view
                .fields
                .into_iter()
                .map(|(field, text)| EditorFieldValueFfi {
                    field: field.into(),
                    text,
                })
                .collect(),
            when,
            when_is_error,
            scope: view.scope.map(Into::into),
            scopes: view
                .scope_sentences
                .into_iter()
                .map(|(scope, sentence)| ScopeChoiceFfi {
                    scope: scope.into(),
                    sentence,
                })
                .collect(),
            guests: view.guests.map(|guests| GuestSwitchFfi {
                said: guests.said,
                on: guests.on,
            }),
            error: view.error,
            keys: hints(view.keys),
            suggestions: view.suggestions,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct QuickRowFfi {
    pub label: String,
    pub value: String,
    pub from: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct QuickAddFfi {
    pub text: String,
    pub rows: Vec<QuickRowFfi>,
    pub strip: Option<String>,
    pub keys: Vec<FocusHintFfi>,
}

impl From<QuickAddView> for QuickAddFfi {
    fn from(view: QuickAddView) -> Self {
        QuickAddFfi {
            text: view.text,
            rows: view
                .rows
                .into_iter()
                .map(|row| QuickRowFfi {
                    label: row.label,
                    value: row.value,
                    from: row.from,
                })
                .collect(),
            strip: view.strip,
            keys: hints(view.keys),
        }
    }
}

fn hints(keys: Vec<postio_ui::hints::Hint>) -> Vec<FocusHintFfi> {
    keys.into_iter()
        .map(|hint| FocusHintFfi {
            key: hint.key,
            label: hint.label,
        })
        .collect()
}

#[uniffi::export]
pub fn editor_field_label(field: EditorFieldFfi) -> String {
    EditorField::from(field).label().to_owned()
}

#[uniffi::export]
pub fn editor_field_placeholder(field: EditorFieldFfi) -> String {
    EditorField::from(field).placeholder().to_owned()
}

#[uniffi::export]
pub fn editor_scope_label(scope: EditScopeFfi) -> String {
    editor::scope_label(scope.into()).to_owned()
}

#[uniffi::export]
pub fn editor_free_said(suggestions: Vec<String>) -> String {
    editor::free_said(&suggestions)
}

#[uniffi::export]
impl Session {
    pub fn focus_event_editor_typed(&self, field: EditorFieldFfi, text: String) {
        self.focus_driver()
            .input(postio_focus::Input::EventEditorTyped {
                field: field.into(),
                text,
            });
    }

    pub fn focus_event_editor_scope(&self, scope: EditScopeFfi) {
        self.focus_driver()
            .input(postio_focus::Input::EventEditorScope(scope.into()));
    }

    pub fn focus_event_editor_tell_guests(&self, on: bool) {
        self.focus_driver()
            .input(postio_focus::Input::EventEditorTellGuests(on));
    }

    pub fn focus_event_editor_next_offer(&self) {
        self.focus_driver()
            .input(postio_focus::Input::EventEditorNextOffer);
    }

    pub fn focus_quick_add_typed(&self, text: String) {
        self.focus_driver()
            .input(postio_focus::Input::QuickAddTyped(text));
    }

    pub fn focus_quick_add_next_calendar(&self) {
        self.focus_driver()
            .input(postio_focus::Input::QuickAddNextCalendar);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_editor_crosses_with_its_fields_scope_sentences_and_a_when_that_failed() {
        let view = EditorView {
            heading: "Edit event".to_owned(),
            fields: vec![(EditorField::Title, "Standup".to_owned())],
            when: Err("An event cannot end before it starts".to_owned()),
            scope: Some(EditScope::This),
            scope_sentences: vec![(EditScope::All, "Every Tuesday moves.".to_owned())],
            guests: None,
            error: None,
            keys: Vec::new(),
            suggestions: vec!["Tue 9 Jun, 10:00".to_owned()],
        };
        let crossed = EventEditorFfi::from(view);
        assert_eq!(crossed.fields[0].field, EditorFieldFfi::Title);
        assert!(crossed.when_is_error);
        assert_eq!(crossed.when, "An event cannot end before it starts");
        assert_eq!(crossed.scope, Some(EditScopeFfi::This));
        assert_eq!(crossed.scopes[0].scope, EditScopeFfi::All);
        assert_eq!(crossed.suggestions, ["Tue 9 Jun, 10:00"]);
    }

    #[test]
    fn the_words_cross_as_the_rule_crate_spells_them() {
        assert_eq!(editor_field_label(EditorFieldFfi::Starts), "Starts");
        assert_eq!(
            editor_field_placeholder(EditorFieldFfi::Title),
            "What is it?"
        );
        assert_eq!(editor_scope_label(EditScopeFfi::All), "All events");
        assert_eq!(
            editor_free_said(vec!["Tue 9 Jun, 10:00".to_owned()]),
            "Free: Tue 9 Jun, 10:00"
        );
    }
}
