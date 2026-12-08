use crate::search_support::shown;
use postio_config::paths::Platform;
use postio_core::CommandId;
use postio_focus::{Effect, FocusController, Input, Intent, Policy, RowFacts, Rows, SurfaceKind};
use postio_model::{MessageId, ThreadId};

struct List(Vec<RowFacts>);

impl Rows for List {
    fn len(&self) -> u32 {
        self.0.len() as u32
    }
    fn facts(&self, position: u32) -> Option<RowFacts> {
        self.0.get(position as usize).cloned()
    }
    fn position_of(&self, message: MessageId) -> Option<u32> {
        self.0
            .iter()
            .position(|row| row.id == message)
            .map(|at| at as u32)
    }
}

fn two_rows() -> List {
    List(
        (0..2)
            .map(|at| RowFacts {
                id: MessageId::new(100 + at),
                digest: false,
                threads: vec![ThreadId::new(500 + at)],
                writes: false,
            })
            .collect(),
    )
}

fn dismissed(effects: &[Effect]) -> Vec<Intent> {
    shown(effects)
        .into_iter()
        .filter(|intent| matches!(intent, Intent::WarningDismissed { .. }))
        .collect()
}

#[test]
fn the_key_dismisses_the_warning_on_the_message_being_read_and_on_nothing_else() {
    for platform in [Platform::Apple, Platform::Freedesktop] {
        let rows = two_rows();
        let mut focus = FocusController::new(Policy::for_platform(platform));
        let _ = focus.landed(&rows, true);
        let on_the_list = focus.handle_on(Input::Command(CommandId::DismissWarning), &rows);
        assert!(dismissed(&on_the_list).is_empty(), "no message is open");
        assert!(!focus.answers(CommandId::DismissWarning));

        let _ = focus.handle_on(Input::Command(CommandId::NextMessage), &rows);
        let _ = focus.handle_on(Input::Command(CommandId::OpenMessage), &rows);
        let _ = focus.handle_on(Input::SurfaceOpened(SurfaceKind::Message), &rows);
        assert!(focus.answers(CommandId::DismissWarning));
        let effects = focus.handle_on(Input::Command(CommandId::DismissWarning), &rows);
        assert_eq!(
            dismissed(&effects),
            vec![Intent::WarningDismissed {
                message: MessageId::new(101)
            }]
        );
        assert_eq!(
            focus.top_surface(),
            Some(SurfaceKind::Message),
            "the message stays open"
        );
    }
}
