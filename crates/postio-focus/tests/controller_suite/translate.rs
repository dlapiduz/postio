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

fn translating() -> FocusController {
    let mut policy = Policy::for_platform(Platform::Freedesktop);
    policy.caps.translate = true;
    FocusController::new(policy)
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

fn reading_row_two(mut focus: FocusController) -> (FocusController, List) {
    let rows = List::of(4);
    let _ = focus.landed(&rows, true);
    let _ = run(&mut focus, CommandId::NextMessage, &rows);
    let _ = run(&mut focus, CommandId::NextMessage, &rows);
    let _ = run(&mut focus, CommandId::OpenMessage, &rows);
    let _ = focus.handle_on(Input::SurfaceOpened(SurfaceKind::Message), &rows);
    (focus, rows)
}

const ROW_TWO: MessageId = MessageId::new(102);

#[test]
fn translate_in_the_open_message_asks_for_that_message_and_leaves_it_open() {
    let (mut focus, rows) = reading_row_two(translating());
    let effects = run(&mut focus, CommandId::TranslateMessage, &rows);
    assert_eq!(told(&effects), vec![Intent::Translate { message: ROW_TWO }]);
    assert!(focus.is_translating(ROW_TWO));
    assert_eq!(focus.top_surface(), Some(SurfaceKind::Message));
}

#[test]
fn escape_goes_back_to_the_original_and_only_then_closes_the_message() {
    let (mut focus, rows) = reading_row_two(translating());
    let _ = run(&mut focus, CommandId::TranslateMessage, &rows);

    let first = run(&mut focus, CommandId::Back, &rows);
    assert_eq!(
        told(&first),
        vec![Intent::TranslationCleared { message: ROW_TWO }]
    );
    assert!(!focus.is_translating(ROW_TWO));
    assert_eq!(focus.top_surface(), Some(SurfaceKind::Message));

    let second = run(&mut focus, CommandId::Back, &rows);
    assert!(told(&second).contains(&Intent::CloseSurface(SurfaceKind::Message)));
}

#[test]
fn translating_again_while_it_shows_asks_nothing_more() {
    let (mut focus, rows) = reading_row_two(translating());
    let first = run(&mut focus, CommandId::TranslateMessage, &rows);
    assert_eq!(told(&first), vec![Intent::Translate { message: ROW_TWO }]);
    assert!(told(&run(&mut focus, CommandId::TranslateMessage, &rows)).is_empty());
}

#[test]
fn another_message_is_not_translated_because_the_last_one_was() {
    let (mut focus, rows) = reading_row_two(translating());
    let _ = run(&mut focus, CommandId::TranslateMessage, &rows);
    assert!(focus.is_translating(ROW_TWO));
    let _ = run(&mut focus, CommandId::NextMessage, &rows);
    assert!(!focus.is_translating(ROW_TWO));
    assert!(!focus.is_translating(MessageId::new(103)));
}

#[test]
fn without_a_translator_the_command_is_not_the_controller_s_and_escape_closes() {
    let (mut focus, rows) = reading_row_two(FocusController::new(Policy::for_platform(
        Platform::Freedesktop,
    )));
    assert!(!focus.answers(CommandId::TranslateMessage));
    assert!(told(&run(&mut focus, CommandId::TranslateMessage, &rows)).is_empty());
    assert!(!focus.is_translating(ROW_TWO));
    let escaped = run(&mut focus, CommandId::Back, &rows);
    assert!(told(&escaped).contains(&Intent::CloseSurface(SurfaceKind::Message)));
}

#[test]
fn the_controller_answers_translate_only_over_an_open_message() {
    let (focus, _) = reading_row_two(translating());
    assert!(focus.answers(CommandId::TranslateMessage));
    let mut list = translating();
    let rows = List::of(4);
    let _ = list.landed(&rows, true);
    assert!(!list.answers(CommandId::TranslateMessage));
}

#[test]
fn a_translation_that_did_not_come_leaves_the_person_free_to_ask_again() {
    let (mut focus, rows) = reading_row_two(translating());
    let _ = run(&mut focus, CommandId::TranslateMessage, &rows);
    focus.stop_translating(ROW_TWO);
    assert!(!focus.is_translating(ROW_TWO));
    let again = run(&mut focus, CommandId::TranslateMessage, &rows);
    assert_eq!(told(&again), vec![Intent::Translate { message: ROW_TWO }]);
}
