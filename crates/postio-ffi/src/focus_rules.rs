use crate::Session;
use crate::focus_surfaces::FocusHintFfi;

ffi_record! {
    pub struct RuleRowFfi from postio_ui::digest::RuleRow {
        pub name: String,
        pub matches: String,
        pub when: Option<String>,
        pub next: Option<String>,
        pub holds: String,
    }
}

ffi_record! {
    pub struct RuleButtonFfi from (button: postio_focus::RuleButton) {
        pub command: String => string,
        pub label: String = button.label.to_owned(),
        pub key: Option<String>,
    }
}

ffi_record! {
    pub struct RulesListFfi from (view: postio_focus::RulesListView) {
        pub title: String = view.title.to_owned(),
        pub subtitle: String = view.subtitle.to_owned(),
        pub count: String,
        pub empty: Option<String> = view.empty.as_ref().map(|(said, _)| (*said).to_owned()),
        pub empty_hint: Option<String> = view.empty.map(|(_, hint)| hint),
        pub rows: Vec<RuleRowFfi> => vec,
        pub cursor: Option<u32> = view.cursor.and_then(|at| u32::try_from(at).ok()),
        pub buttons: Vec<RuleButtonFfi> => vec,
        pub footer: Vec<FocusHintFfi> => vec,
    }
}

#[uniffi::export]
impl Session {
    pub fn focus_rules_point(&self, index: u32) {
        self.focus_driver()
            .input(postio_focus::Input::RulesPoint(index as usize));
    }
}
