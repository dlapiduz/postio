use crate::Session;
use crate::focus_surfaces::FocusHintFfi;

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RuleRowFfi {
    pub name: String,
    pub matches: String,
    pub when: Option<String>,
    pub next: Option<String>,
    pub holds: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RuleButtonFfi {
    pub command: String,
    pub label: String,
    pub key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RulesListFfi {
    pub title: String,
    pub subtitle: String,
    pub count: String,
    pub empty: Option<String>,
    pub empty_hint: Option<String>,
    pub rows: Vec<RuleRowFfi>,
    pub cursor: Option<u32>,
    pub buttons: Vec<RuleButtonFfi>,
    pub footer: Vec<FocusHintFfi>,
}

impl From<postio_focus::RulesListView> for RulesListFfi {
    fn from(view: postio_focus::RulesListView) -> Self {
        RulesListFfi {
            title: view.title.to_owned(),
            subtitle: view.subtitle.to_owned(),
            count: view.count,
            empty: view.empty.as_ref().map(|(said, _)| (*said).to_owned()),
            empty_hint: view.empty.map(|(_, hint)| hint),
            rows: view
                .rows
                .into_iter()
                .map(|row| RuleRowFfi {
                    name: row.name,
                    matches: row.matches,
                    when: row.when,
                    next: row.next,
                    holds: row.holds,
                })
                .collect(),
            cursor: view.cursor.and_then(|at| u32::try_from(at).ok()),
            buttons: view
                .buttons
                .into_iter()
                .map(|button| RuleButtonFfi {
                    command: button.command.to_string(),
                    label: button.label.to_owned(),
                    key: button.key,
                })
                .collect(),
            footer: view
                .footer
                .into_iter()
                .map(|hint| FocusHintFfi {
                    key: hint.key,
                    label: hint.label,
                })
                .collect(),
        }
    }
}

#[uniffi::export]
impl Session {
    pub fn focus_rules_point(&self, index: u32) {
        self.focus_driver()
            .input(postio_focus::Input::RulesPoint(index as usize));
    }
}
