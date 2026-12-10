//! Mouse pointer hit-testing and list/reader scrolling.

use super::*;

impl App {
    pub(super) fn pointer(&mut self, pointer: Pointer) -> Vec<Effect> {
        use crate::view::hit::Target;
        if self.open.menu.is_some()
            && !matches!(pointer, Pointer::Click { hit, .. } if matches!(hit.target, Target::MenuRow(_)))
        {
            return Vec::new();
        }
        if self.sheet.is_some() {
            match pointer {
                Pointer::Click { hit, .. } if hit.target != Target::Command("cheat_sheet") => {
                    return Vec::new();
                }
                Pointer::Wheel { down, .. } => {
                    let (max, _) = self.sheet_limits();
                    if let Some(sheet) = self.sheet.as_mut() {
                        sheet.scroll_by(if down { WHEEL } else { -WHEEL }, max);
                    }
                    return vec![Effect::Redraw];
                }
                Pointer::Click { .. } => {}
            }
        }
        if self.picker.is_some() {
            match pointer {
                Pointer::Click { hit, .. }
                    if !matches!(
                        hit.target,
                        Target::PickRow(_) | Target::Command("picker_type_date")
                    ) =>
                {
                    return Vec::new();
                }
                Pointer::Wheel { down, .. } => return self.picker_wheel(down),
                Pointer::Click { .. } => {}
            }
        }
        if self.places_box.is_some() {
            match pointer {
                Pointer::Click { hit, .. } if !matches!(hit.target, Target::PlaceRow(_)) => {
                    return Vec::new();
                }
                Pointer::Wheel { down, .. } => return self.folders_wheel(down),
                Pointer::Click { .. } => {}
            }
        }
        if self.bar.is_some() {
            match pointer {
                Pointer::Click { hit, .. }
                    if !matches!(
                        hit.target,
                        Target::BarRow(_)
                            | Target::BarSaved(_)
                            | Target::BarRun
                            | Target::BarCommands
                            | Target::Command("save_search" | "back")
                    ) =>
                {
                    return Vec::new();
                }
                Pointer::Wheel { down, .. } => return self.bar_wheel(down),
                Pointer::Click { .. } => {}
            }
        }
        match pointer {
            Pointer::Click { hit, ctrl, shift } => match hit.target {
                Target::Row(position) => {
                    let beside = self.focus == Focus::Reader && self.pane().is_some();
                    if !beside {
                        self.focus = Focus::List;
                    }
                    let mut effects = if ctrl || shift {
                        self.tell(postio_focus::Input::Pick {
                            position,
                            range: shift && !ctrl,
                        })
                    } else {
                        self.move_to(position);
                        self.tell(postio_focus::Input::Point(position))
                    };
                    effects.push(Effect::Redraw);
                    effects
                }
                Target::BarRow(index) => self.bar_click(index),
                Target::BarSaved(index) => self.bar_saved(index),
                Target::BarRun => self.bar_run(),
                Target::BarCommands => self.tell(postio_focus::Input::Command(
                    postio_core::CommandId::CommandPalette,
                )),
                Target::ResultRow(position) => self.result_click(position),
                Target::ResultTab(index) => self.result_tab(index),
                Target::ResultChip(token) => self.result_chip(token),
                Target::PlaceRow(index) => self.folders_click(index),
                Target::PickRow(index) => self.picker_click(index),
                Target::Reader(line) => {
                    if self.reading.is_none() {
                        return Vec::new();
                    }
                    self.focus = Focus::Reader;
                    match line {
                        Some(line) => self.click_reader(line),
                        None => vec![Effect::Redraw],
                    }
                }
                Target::ComposerBody => {
                    if let Some(composer) = self.composer.as_mut() {
                        self.focus = Focus::Composer;
                        composer.click_body(hit.row, hit.column);
                    }
                    vec![Effect::Redraw]
                }
                Target::ComposerField(field) => {
                    if let Some(composer) = self.composer.as_mut() {
                        self.focus = Focus::Composer;
                        composer.focus_field(field);
                    }
                    vec![Effect::Redraw]
                }
                Target::Overlay => Vec::new(),
                Target::Surface(part, index) => self.surface_click(part, index),
                Target::MenuRow(at) => self.choose(at),
                Target::NoticeOffer => self.take_up_offer(),
                // An answer to an invitation is about the invitation wherever the cursor is; the
                // rest take the cursor there first.
                Target::RowAction(position, id) => {
                    if self.row_at(position).is_none() {
                        return Vec::new();
                    }
                    self.focus = Focus::List;
                    self.move_to(position);
                    let mut effects = self.tell(postio_focus::Input::Point(position));
                    effects.extend(self.command(id));
                    effects
                }
                Target::Command("picker_type_date") if self.picker.is_some() => {
                    self.picker_command(postio_core::CommandId::PickerTypeDate)
                }
                Target::Command(id @ ("save_search" | "back")) if self.bar.is_some() => {
                    let command = id.parse::<postio_core::CommandId>();
                    command.map_or_else(
                        |_| Vec::new(),
                        |command| self.tell(postio_focus::Input::Command(command)),
                    )
                }
                Target::Command(id) => self.command(id),
                Target::ComposerAction(id) => {
                    if self.composer.is_none() {
                        return Vec::new();
                    }
                    self.focus = Focus::Composer;
                    self.composer_command(id)
                }
            },
            Pointer::Wheel { hit, down } => {
                let lines: isize = if down { WHEEL } else { -WHEEL };
                match hit.target {
                    Target::Row(_) => self.scroll_list(lines),
                    Target::ResultRow(_) => return self.result_wheel(down),
                    Target::Reader(_) => self.scroll_open_lines(lines),
                    Target::ComposerBody => match self.composer.as_mut() {
                        Some(composer) => composer.scroll(lines),
                        None => return Vec::new(),
                    },
                    Target::Surface(..) | Target::Overlay if self.surface_wheel(lines) => {}
                    _ => return Vec::new(),
                }
                vec![Effect::Redraw]
            }
        }
    }

    pub(super) fn click_reader(&mut self, line: usize) -> Vec<Effect> {
        use crate::conversation::At;
        let at = self.line_at(line);
        let Some(reading) = self.reading.as_mut() else {
            return Vec::new();
        };
        if !matches!(at, At::Link(_)) {
            self.armed_link = None;
        }
        match at {
            At::Nothing => vec![Effect::Redraw],
            At::Earlier(message) => self.open_earlier_row(message),
            At::Fold(block) => {
                reading.shown.toggle_fold(block);
                vec![Effect::Redraw]
            }
            // Nothing leaves this machine on one click: the first shows the whole destination, and
            // only a second on the same link opens it.
            At::Link(target) => {
                if self.armed_link.as_deref() == Some(target.as_str()) {
                    self.armed_link = None;
                    let mut effects = self.say(&format!("Opening {target}"));
                    effects.push(Effect::OpenLink(target));
                    effects
                } else {
                    let effects = self.say(&format!("{target} — click again to open it"));
                    self.armed_link = Some(target);
                    effects
                }
            }
        }
    }

    pub(super) fn scroll_list(&mut self, lines: isize) {
        let last_top = self.top_for_bottom(self.list.total().saturating_sub(1));
        let top = i64::from(self.top) + lines as i64;
        self.top = u32::try_from(top.clamp(0, i64::from(last_top))).unwrap_or(0);
        let shown = self.fit_from(self.top).max(1);
        self.cursor = self.cursor.clamp(self.top, self.top + shown - 1);
    }
}
