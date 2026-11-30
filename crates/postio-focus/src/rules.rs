use postio_core::CommandId;
use postio_ui::digest::{self, RuleRow};
use postio_ui::hints::{self, Hint};

use crate::feed::Step;
use crate::{Confirm, FocusController, Intent, Reply, Request, SurfaceKind, ToastKind};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleButton {
    pub command: CommandId,
    pub label: &'static str,
    pub key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RulesListView {
    pub title: &'static str,
    pub subtitle: &'static str,
    pub count: String,
    pub empty: Option<(&'static str, String)>,
    pub rows: Vec<RuleRow>,
    pub cursor: Option<usize>,
    pub buttons: Vec<RuleButton>,
    pub footer: Vec<Hint>,
}

#[derive(Debug, Default)]
pub(crate) struct RulesList {
    held: Vec<u32>,
    cursor: usize,
    stamp: u64,
    removing: Option<(u64, String)>,
}

impl FocusController {
    pub(crate) fn open_rules(&mut self) -> Vec<Step> {
        let mut steps = self
            .surfaces
            .opened(SurfaceKind::Dialog, self.policy.caps.stacking);
        let stamp = self.stamp();
        self.rules_list = Some(RulesList {
            stamp,
            ..RulesList::default()
        });
        steps.extend(self.draw_rules());
        let names = self.rule_names();
        if !names.is_empty() {
            steps.push(Step::Ask(Request::DigestWaiting { names, stamp }));
        }
        steps
    }

    pub(crate) fn rules_answers(id: CommandId) -> bool {
        matches!(
            id,
            CommandId::NextMessage
                | CommandId::PrevMessage
                | CommandId::FirstMessage
                | CommandId::LastMessage
                | CommandId::OpenMessage
                | CommandId::Delete
                | CommandId::Back
        )
    }

    pub(crate) fn rules_command(&mut self, id: CommandId) -> Option<Vec<Step>> {
        let last = self.rule_names().len().saturating_sub(1);
        let list = self.rules_list.as_mut()?;
        let steps = match id {
            CommandId::NextMessage => {
                list.cursor = (list.cursor + 1).min(last);
                self.draw_rules()
            }
            CommandId::PrevMessage => {
                list.cursor = list.cursor.saturating_sub(1);
                self.draw_rules()
            }
            CommandId::FirstMessage => {
                list.cursor = 0;
                self.draw_rules()
            }
            CommandId::LastMessage => {
                list.cursor = last;
                self.draw_rules()
            }
            CommandId::OpenMessage => {
                let at = list.cursor;
                let Some(name) = self.rule_names().get(at).cloned() else {
                    return Some(Vec::new());
                };
                let mut steps = self.close_rules();
                steps.extend(self.edit_rule(&name));
                steps
            }
            CommandId::Delete => {
                let at = list.cursor;
                let held = list.held.get(at).copied().unwrap_or(0);
                let Some(name) = self.rule_names().get(at).cloned() else {
                    return Some(Vec::new());
                };
                let token = self.stamp();
                if let Some(list) = self.rules_list.as_mut() {
                    list.removing = Some((token, name.clone()));
                }
                vec![Step::Show(Intent::Confirm(Confirm {
                    token,
                    heading: postio_ui::focus_target::remove_rule_title(&name),
                    body: digest::remove_body(held),
                    confirm: postio_ui::focus_target::REMOVE_RULE.to_owned(),
                    destructive: true,
                }))]
            }
            CommandId::Back => self.close_rules(),
            _ => return None,
        };
        Some(steps)
    }

    pub(crate) fn rules_point(&mut self, index: usize) -> Vec<Step> {
        let last = self.rule_names().len().saturating_sub(1);
        let Some(list) = self.rules_list.as_mut() else {
            return Vec::new();
        };
        list.cursor = index.min(last);
        self.draw_rules()
    }

    pub(crate) fn rules_confirmed(&mut self, token: u64) -> Option<Vec<Step>> {
        let list = self.rules_list.as_mut()?;
        let (asked, name) = list.removing.take()?;
        if asked != token {
            list.removing = Some((asked, name));
            return None;
        }
        Some(vec![Step::Ask(Request::DeleteDigestRule {
            name,
            stamp: list.stamp,
        })])
    }

    pub(crate) fn rules_reply(&mut self, reply: Reply) -> Vec<Step> {
        let Some(list) = self.rules_list.as_mut() else {
            return Vec::new();
        };
        match reply {
            Reply::DigestWaiting { stamp, answer } if stamp == list.stamp => {
                list.held = answer.unwrap_or_default();
                self.draw_rules()
            }
            Reply::DigestRuleDeleted {
                stamp,
                name,
                answer,
            } if stamp == list.stamp => match answer {
                Ok(released) => {
                    let at = self.rule_names().iter().position(|rule| *rule == name);
                    self.states.config.digests.retain(|rule| rule.name != name);
                    let left = self.rule_names().len();
                    if let Some(list) = self.rules_list.as_mut() {
                        if let Some(at) = at.filter(|at| *at < list.held.len()) {
                            list.held.remove(at);
                        }
                        list.cursor = list.cursor.min(left.saturating_sub(1));
                    }
                    let mut steps = vec![Step::Show(Intent::Toast {
                        text: postio_ui::focus_target::rule_removed(&name, released),
                        kind: ToastKind::Notice,
                    })];
                    steps.extend(self.draw_rules());
                    steps
                }
                Err(error) => vec![Step::Show(Intent::Toast {
                    text: error,
                    kind: ToastKind::Notice,
                })],
            },
            _ => Vec::new(),
        }
    }

    fn close_rules(&mut self) -> Vec<Step> {
        self.rules_list = None;
        self.surfaces.dismiss(SurfaceKind::Dialog);
        let mut steps = vec![
            Step::Show(Intent::RulesList(None)),
            Step::Show(Intent::CloseSurface(SurfaceKind::Dialog)),
        ];
        if !self.has_surface() {
            steps.push(Step::Show(Intent::KeyboardHome));
        }
        steps
    }

    fn rule_names(&self) -> Vec<String> {
        self.states
            .config
            .digests
            .iter()
            .map(|rule| rule.name.clone())
            .collect()
    }

    fn draw_rules(&self) -> Vec<Step> {
        let Some(list) = self.rules_list.as_ref() else {
            return Vec::new();
        };
        let keymap = self.keymap();
        let rules = &self.states.config.digests;
        let rows = digest::rule_rows(rules, &list.held, &self.now());
        let view = RulesListView {
            title: digest::RULES_TITLE,
            subtitle: digest::RULES_SUBTITLE,
            count: digest::rule_count(rules.len()),
            empty: rows
                .is_empty()
                .then(|| (digest::RULES_EMPTY, digest::rules_empty_hint(keymap))),
            cursor: (!rows.is_empty()).then_some(list.cursor),
            rows,
            buttons: digest::RULE_ROW_BUTTONS
                .iter()
                .map(|(command, label)| RuleButton {
                    command: *command,
                    label,
                    key: hints::key(keymap, *command),
                })
                .collect(),
            footer: digest::rules_footer(keymap),
        };
        vec![Step::Show(Intent::RulesList(Some(Box::new(view))))]
    }
}
