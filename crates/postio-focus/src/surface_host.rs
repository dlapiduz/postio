use postio_config::paths::Platform;
use postio_core::CommandId;

use crate::cursor::Rows;
use crate::feed::Step;
use crate::{FocusController, Intent, SurfaceKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Window {
    #[default]
    Main,
    Calendar,
    Composer,
}

impl FocusController {
    pub(crate) fn calendar_popped(&self) -> bool {
        self.calendar
            .as_ref()
            .is_some_and(|calendar| calendar.popped)
    }

    pub(crate) fn composer_popped(&self) -> bool {
        self.compose.popped
    }

    pub(crate) fn pop_out(&mut self) -> Vec<Step> {
        match self.surfaces.top() {
            Some(SurfaceKind::Calendar) => self.pop_calendar_out(),
            Some(SurfaceKind::Composer) => self.pop_composer_out(),
            _ => Vec::new(),
        }
    }

    // The Mac's compose is a window of its own already.
    fn pop_composer_out(&mut self) -> Vec<Step> {
        if self.compose.popped || self.policy.platform == Platform::Apple {
            return Vec::new();
        }
        self.compose.popped = true;
        // Dismissed without `CloseSurface`: the composition is moving, not ending.
        self.surfaces.dismiss(SurfaceKind::Composer);
        self.focused = Window::Composer;
        vec![
            Step::Show(Intent::ComposerWindow(true)),
            Step::Show(Intent::PresentWindow(Window::Composer)),
        ]
    }

    fn pop_composer_in(&mut self) -> Vec<Step> {
        if !self.compose.popped {
            return Vec::new();
        }
        self.compose.popped = false;
        self.focused = Window::Main;
        let mut steps = self
            .surfaces
            .opened(SurfaceKind::Composer, self.policy.caps.stacking);
        steps.push(Step::Show(Intent::ComposerWindow(false)));
        steps.push(Step::Show(Intent::PresentWindow(Window::Main)));
        steps
    }

    pub(crate) fn composer_window_command(&mut self, id: CommandId, rows: &dyn Rows) -> Vec<Step> {
        match id {
            CommandId::PopIn => self.pop_composer_in(),
            CommandId::Back | CommandId::CloseWindow => {
                self.compose.popped = false;
                self.focused = Window::Main;
                self.composer_command(CommandId::Back, rows)
            }
            id => self.composer_command(id, rows),
        }
    }

    pub(crate) fn popped_composer_closed(&mut self) {
        if !self.compose.popped {
            return;
        }
        self.compose.popped = false;
        if self.focused == Window::Composer {
            self.focused = Window::Main;
        }
    }

    fn pop_calendar_out(&mut self) -> Vec<Step> {
        let Some(calendar) = self.calendar.as_mut() else {
            return Vec::new();
        };
        if calendar.popped {
            return Vec::new();
        }
        calendar.popped = true;
        self.surfaces.dismiss(SurfaceKind::Calendar);
        self.focused = Window::Calendar;
        let mut steps = vec![
            Step::Show(Intent::CloseSurface(SurfaceKind::Calendar)),
            Step::Show(Intent::CalendarWindow(true)),
        ];
        steps.extend(self.draw_calendar());
        if self.policy.caps.calendar_grids {
            steps.push(Step::Show(Intent::Section(self.section())));
        }
        steps.push(Step::Show(Intent::PresentWindow(Window::Calendar)));
        steps
    }

    fn pop_calendar_in(&mut self) -> Vec<Step> {
        let Some(calendar) = self.calendar.as_mut() else {
            return Vec::new();
        };
        if !calendar.popped {
            return Vec::new();
        }
        calendar.popped = false;
        self.focused = Window::Main;
        let mut steps = vec![Step::Show(Intent::CalendarWindow(false))];
        steps.extend(
            self.surfaces
                .opened(SurfaceKind::Calendar, self.policy.caps.stacking),
        );
        steps.extend(self.draw_calendar());
        if self.policy.caps.calendar_grids {
            steps.push(Step::Show(Intent::Section(self.section())));
        }
        steps.push(Step::Show(Intent::PresentWindow(Window::Main)));
        steps
    }

    pub(crate) fn calendar_window_command(&mut self, id: CommandId, rows: &dyn Rows) -> Vec<Step> {
        match id {
            CommandId::PopIn | CommandId::CloseWindow => self.pop_calendar_in(),
            CommandId::GoToCalendar => Vec::new(),
            CommandId::Back if self.calendar_at_root() => Vec::new(),
            id if crate::bar::goes(id) || crate::calendar::is_destination(id) => {
                self.focused = Window::Main;
                let mut steps = vec![Step::Show(Intent::PresentWindow(Window::Main))];
                steps.extend(self.list_steps(id, rows));
                steps
            }
            id => self.calendar_command(id, rows).unwrap_or_default(),
        }
    }

    pub(crate) fn presenting(&mut self, window: Window) {
        self.awaiting_activation
            .retain(|&earlier| earlier != window);
        self.awaiting_activation.push(window);
    }

    pub(crate) fn window_focused(&mut self, window: Window) -> Vec<Step> {
        match self
            .awaiting_activation
            .iter()
            .position(|&asked| asked == window)
        {
            Some(at) if at + 1 < self.awaiting_activation.len() => {
                self.awaiting_activation.drain(..=at);
                let latest = self.focused;
                vec![Step::Show(Intent::PresentWindow(latest))]
            }
            _ => {
                self.awaiting_activation.clear();
                self.focused = window;
                Vec::new()
            }
        }
    }

    pub(crate) fn close_window(&mut self, rows: &dyn Rows) -> Vec<Step> {
        match self.focused {
            Window::Calendar if self.calendar_popped() => self.pop_calendar_in(),
            Window::Composer if self.compose.popped => {
                self.composer_window_command(CommandId::CloseWindow, rows)
            }
            Window::Composer if self.surfaces.has(SurfaceKind::Composer) => {
                self.focused = Window::Main;
                self.composer_command(CommandId::Back, rows)
            }
            _ => vec![Step::Show(Intent::Quit)],
        }
    }
}
