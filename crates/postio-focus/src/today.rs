use postio_core::CommandId;

use crate::cursor::Rows;
use crate::feed::Step;
use crate::{FocusController, Intent, Section, SurfaceKind};

#[derive(Debug, Default)]
pub(crate) struct Today;

impl FocusController {
    pub(crate) fn open_today(&mut self) -> Vec<Step> {
        if !self.policy.caps.today || self.today.is_some() {
            return Vec::new();
        }
        let mut steps = self.leave_calendar();
        self.today = Some(Today);
        steps.extend(
            self.surfaces
                .opened(SurfaceKind::Today, self.policy.caps.stacking),
        );
        steps.push(Step::Show(Intent::Section(Section::Today)));
        steps
    }

    pub(crate) fn today_answers(id: CommandId) -> bool {
        matches!(
            id,
            CommandId::Back | CommandId::GoToMail | CommandId::GoToCalendar
        ) || crate::calendar::is_destination(id)
    }

    pub(crate) fn today_command(&mut self, id: CommandId, rows: &dyn Rows) -> Option<Vec<Step>> {
        match id {
            CommandId::Back | CommandId::GoToMail => Some(self.close_today()),
            CommandId::GoToCalendar => {
                let mut steps = self.leave_today();
                steps.extend(self.open_calendar());
                Some(steps)
            }
            id if crate::bar::goes(id) || crate::calendar::is_destination(id) => {
                let mut steps = self.close_today();
                steps.extend(self.list_steps(id, rows));
                Some(steps)
            }
            CommandId::GoToToday => Some(Vec::new()),
            CommandId::CheatSheet => None,
            _ => Some(Vec::new()),
        }
    }

    pub(crate) fn leave_today(&mut self) -> Vec<Step> {
        if self.today.take().is_none() {
            return Vec::new();
        }
        self.surfaces.dismiss(SurfaceKind::Today);
        vec![Step::Show(Intent::CloseSurface(SurfaceKind::Today))]
    }

    fn close_today(&mut self) -> Vec<Step> {
        let mut steps = self.leave_today();
        steps.push(Step::Show(Intent::Section(Section::Mail)));
        if !self.has_surface() {
            steps.push(Step::Show(Intent::KeyboardHome));
        }
        steps
    }
}
