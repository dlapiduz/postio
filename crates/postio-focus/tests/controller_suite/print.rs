use crate::search_support::shown;
use postio_config::paths::Platform;
use postio_core::CommandId;
use postio_focus::{Effect, FocusController, Input, Intent, Policy, RowFacts, Rows, SurfaceKind};
use postio_model::{MessageId, ThreadId};

struct List(Vec<RowFacts>);

impl List {
    fn of(len: i64) -> Self {
        List(
            (0..len)
                .map(|at| RowFacts {
                    id: MessageId::new(100 + at),
                    digest: false,
                    threads: vec![ThreadId::new(500 + at)],
                    writes: false,
                })
                .collect(),
        )
    }
}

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

fn linux() -> FocusController {
    FocusController::new(Policy::for_platform(Platform::Freedesktop))
}

fn run(focus: &mut FocusController, command: CommandId, rows: &List) -> Vec<Effect> {
    focus.handle_on(Input::Command(command), rows)
}

fn told(effects: &[Effect]) -> Vec<Intent> {
    shown(effects)
        .into_iter()
        .filter(|intent| !matches!(intent, Intent::Footer(_)))
        .collect()
}

fn on_row_two() -> (FocusController, List) {
    let rows = List::of(4);
    let mut focus = linux();
    let _ = focus.landed(&rows, true);
    let _ = run(&mut focus, CommandId::NextMessage, &rows);
    let _ = run(&mut focus, CommandId::NextMessage, &rows);
    (focus, rows)
}

#[test]
fn print_on_a_row_prints_that_row_s_conversation() {
    let (mut focus, rows) = on_row_two();
    let effects = run(&mut focus, CommandId::Print, &rows);
    assert_eq!(
        told(&effects),
        vec![Intent::Print {
            message: MessageId::new(102)
        }]
    );
}

#[test]
fn print_in_the_open_message_prints_it_and_the_message_stays_open() {
    let (mut focus, rows) = on_row_two();
    let _ = run(&mut focus, CommandId::OpenMessage, &rows);
    let _ = focus.handle_on(Input::SurfaceOpened(SurfaceKind::Message), &rows);
    let effects = run(&mut focus, CommandId::Print, &rows);
    assert_eq!(
        told(&effects),
        vec![Intent::Print {
            message: MessageId::new(102)
        }]
    );
    assert_eq!(focus.top_surface(), Some(SurfaceKind::Message));
}

#[test]
fn print_with_nothing_under_the_cursor_does_nothing() {
    let rows = List::of(0);
    let mut focus = linux();
    let _ = focus.landed(&rows, true);
    assert!(told(&run(&mut focus, CommandId::Print, &rows)).is_empty());
}
