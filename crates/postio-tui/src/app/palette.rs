//! Command and role-mapping palette state, scoring, and key handling.

use super::*;

#[derive(Debug)]
pub(super) struct PaletteState {
    pub(super) input: tui_input::Input,
    pub(super) selected: usize,
    pub(super) from: Focus,
    pub(super) finding: Finding,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteView {
    pub marker: &'static str,
    pub query: String,
    pub rows: Vec<PaletteRow>,
    pub selected: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteRow {
    pub title: String,
    pub chord: Option<String>,
    pub positions: Vec<usize>,
}

enum PaletteAction {
    PickRole(postio_model::AccountId, postio_model::mailbox::MailboxRole),
    MapRole(
        postio_model::AccountId,
        postio_model::mailbox::MailboxRole,
        Option<String>,
    ),
    Rename(String),
}

fn best_first(
    query: &str,
    offered: impl Iterator<Item = (String, PaletteAction)>,
) -> Vec<(PaletteRow, PaletteAction)> {
    let mut found: Vec<(i32, PaletteRow, PaletteAction)> = offered
        .filter_map(|(title, action)| {
            let matched = postio_ui::palette::score(query.trim(), &title)?;
            Some((
                matched.score,
                PaletteRow {
                    title,
                    chord: None,
                    positions: matched.positions,
                },
                action,
            ))
        })
        .collect();
    found.sort_by_key(|(score, ..)| std::cmp::Reverse(*score));
    found
        .into_iter()
        .map(|(_, row, action)| (row, action))
        .collect()
}

impl App {
    pub(super) fn open_palette(&mut self, finding: Finding) -> Vec<Effect> {
        let from = match self.focus {
            Focus::Palette => Focus::List,
            other => other,
        };
        self.palette = Some(PaletteState {
            input: tui_input::Input::default(),
            selected: 0,
            from,
            finding,
        });
        self.focus = Focus::Palette;
        vec![Effect::Redraw]
    }

    pub fn palette(&self) -> Option<PaletteView> {
        let state = self.palette.as_ref()?;
        let query = state.input.value().to_owned();
        let rows = self
            .palette_rows(state)
            .into_iter()
            .map(|(row, _)| row)
            .collect();
        Some(PaletteView {
            marker: match state.finding {
                Finding::Roles(_) => "Role",
                Finding::RoleFolder(..) => "Folder",
                Finding::Rename => "Name",
            },
            query,
            rows,
            selected: state.selected,
        })
    }

    fn palette_rows(&self, state: &PaletteState) -> Vec<(PaletteRow, PaletteAction)> {
        let query = state.input.value();
        match state.finding {
            Finding::Roles(account) => {
                let offered = postio_ui::settings::MAPPABLE_ROLES
                    .iter()
                    .map(|(role, title)| {
                        ((*title).to_owned(), PaletteAction::PickRole(account, *role))
                    });
                best_first(query, offered)
            }
            Finding::Rename => {
                let name = query.trim();
                let shown = postio_ui::terminal::SafeText::new(name);
                let title = match (&self.renaming, name.is_empty()) {
                    (Some(Renaming::Signature { .. }), true) => {
                        "A signature needs a name".to_owned()
                    }
                    (
                        Some(Renaming::Signature {
                            signature: None, ..
                        }),
                        false,
                    ) => {
                        format!("Call it “{shown}”, and write it")
                    }
                    (_, true) => "Go back to its first name".to_owned(),
                    (_, false) => format!("Rename to “{shown}”"),
                };
                vec![(
                    PaletteRow {
                        title,
                        chord: None,
                        positions: Vec::new(),
                    },
                    PaletteAction::Rename(name.to_owned()),
                )]
            }
            Finding::RoleFolder(account, role) => {
                let offered = std::iter::once((
                    "Automatic".to_owned(),
                    PaletteAction::MapRole(account, role, None),
                ))
                .chain(
                    self.folders
                        .iter()
                        .filter(|folder| folder.account_id == account && folder.selectable)
                        .map(|folder| {
                            (
                                postio_ui::terminal::SafeText::new(&folder.path).to_string(),
                                PaletteAction::MapRole(account, role, Some(folder.path.clone())),
                            )
                        }),
                );
                best_first(query, offered)
            }
        }
    }

    pub(super) fn palette_key(&mut self, key: &KeyEvent) -> Vec<Effect> {
        use crossterm::event::KeyCode;
        use tui_input::backend::crossterm::EventHandler;
        let Some(state) = self.palette.as_mut() else {
            return Vec::new();
        };
        let from = state.from;
        match key.code {
            KeyCode::Esc => {
                self.palette = None;
                self.focus = from;
            }
            KeyCode::Down => state.selected = state.selected.saturating_add(1),
            KeyCode::Up => state.selected = state.selected.saturating_sub(1),
            KeyCode::Enter => {
                let chosen = self.palette.take().and_then(|state| {
                    let mut rows = self.palette_rows(&state);
                    let index = state.selected.min(rows.len().saturating_sub(1));
                    (!rows.is_empty()).then(|| rows.swap_remove(index).1)
                });
                self.focus = from;
                return match chosen {
                    Some(PaletteAction::Rename(name)) => self.named(name),
                    Some(PaletteAction::PickRole(account, role)) => {
                        self.open_palette(Finding::RoleFolder(account, role))
                    }
                    Some(PaletteAction::MapRole(account, role, path)) => vec![
                        Effect::Send(postio_core::Command::MapMailboxRole {
                            account: Some(account),
                            role: Some(role),
                            path,
                        }),
                        Effect::Redraw,
                    ],
                    None => vec![Effect::Redraw],
                };
            }
            _ => {
                if state
                    .input
                    .handle_event(&crossterm::event::Event::Key(*key))
                    .is_some()
                {
                    state.selected = 0;
                }
            }
        }
        if let Some(state) = self.palette.as_ref() {
            let count = self.palette_rows(state).len();
            if let Some(state) = self.palette.as_mut() {
                state.selected = state.selected.min(count.saturating_sub(1));
            }
        }
        vec![Effect::Redraw]
    }
}
