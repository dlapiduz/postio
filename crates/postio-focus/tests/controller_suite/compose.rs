use std::time::Duration;

use crate::search_support::{shown, shown_but_the_footer};
use postio_config::paths::Platform;
use postio_core::{Command, CommandId};
use postio_focus::{
    ComposerKind, Effect, FocusController, Input, Intent, Policy, Reply, Request, RowFacts, Rows,
    SurfaceKind, Ticket, ToastKind, Window,
};
use postio_model::listing::{MessageSummary, ThreadSummary};
use postio_model::{AccountId, DraftId, DraftState, EmailAddress, MessageId, ThreadId};
use postio_ui::compose::{self as words, Replacing, RewriteStyle, Suggested};
use postio_ui::focus_list::FocusRow;
use postio_ui::keymap::KeyContext;

struct List {
    states: Vec<Option<DraftState>>,
}

impl List {
    fn of(states: &[Option<DraftState>]) -> Self {
        List {
            states: states.to_vec(),
        }
    }

    fn received(len: usize) -> Self {
        List {
            states: vec![None; len],
        }
    }
}

impl Rows for List {
    fn len(&self) -> u32 {
        self.states.len() as u32
    }
    fn facts(&self, position: u32) -> Option<RowFacts> {
        self.row(position).map(|row| RowFacts::of(&row))
    }
    fn position_of(&self, id: MessageId) -> Option<u32> {
        let at = id.get().checked_sub(100)?;
        (at >= 0 && (at as usize) < self.states.len()).then_some(at as u32)
    }
    fn row(&self, position: u32) -> Option<FocusRow> {
        let state = *self.states.get(position as usize)?;
        let at = jiff::civil::datetime(2026, 9, 28, 9, 0, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .unwrap()
            .timestamp();
        let id = MessageId::new(100 + i64::from(position));
        let thread = ThreadId::new(500 + i64::from(position));
        Some(FocusRow::conversation(ThreadSummary {
            id: Some(thread),
            representative: MessageSummary {
                validation_code: None,
                id,
                thread: Some(thread),
                from: Some(EmailAddress::new(Some("Ada"), "ada@example.com")),
                subject: Some("Quarterly review".to_owned()),
                preview: None,
                received_at: at,
                seen: false,
                flagged: false,
                answered: false,
                send_state: state,
                send_at: None,
                has_attachments: false,
                thread_count: 1,
                to: Vec::new(),
            },
            subject: Some("Quarterly review".to_owned()),
            participants: Vec::new(),
            message_count: 1,
            unread_count: 1,
            flagged: false,
            has_attachments: false,
            last_at: at,
            marker: None,
            copies: Vec::new(),
            muted: None,
            blocked: false,
        }))
    }
}

fn controller(platform: Platform) -> FocusController {
    let mut focus = FocusController::new(Policy::for_platform(platform));
    let at = jiff::civil::Date::new(2026, 9, 28)
        .ok()
        .unwrap()
        .at(16, 12, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .unwrap();
    let _ = focus.handle(Input::Clock(Some(at)));
    focus
}

fn mac() -> FocusController {
    controller(Platform::Apple)
}

fn linux() -> FocusController {
    controller(Platform::Freedesktop)
}

fn asked(effects: &[Effect]) -> Vec<(Ticket, Request)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Ask(ticket, request) => Some((*ticket, request.clone())),
            _ => None,
        })
        .collect()
}

fn timers(effects: &[Effect]) -> Vec<(u64, Duration)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Timer { token, after } => Some((*token, *after)),
            _ => None,
        })
        .collect()
}

fn saved(effects: &[Effect]) -> Option<u64> {
    shown(effects).into_iter().find_map(|intent| match intent {
        Intent::SaveDraft { composition } => Some(composition),
        _ => None,
    })
}

fn toasts(effects: &[Effect]) -> Vec<(String, ToastKind)> {
    shown(effects)
        .into_iter()
        .filter_map(|intent| match intent {
            Intent::Toast { text, kind } => Some((text, kind)),
            _ => None,
        })
        .collect()
}

fn run(focus: &mut FocusController, command: CommandId, rows: &List) -> Vec<Effect> {
    focus.handle_on(Input::Command(command), rows)
}

fn landed(focus: &mut FocusController, rows: &List) {
    let _ = focus.landed(rows, true);
}

fn composing(focus: &mut FocusController, rows: &List) -> Vec<Effect> {
    landed(focus, rows);
    run(focus, CommandId::Compose, rows)
}

const FIRST: u64 = 1;

#[test]
fn c_opens_a_new_message_in_the_composer() {
    for mut focus in [mac(), linux()] {
        let rows = List::received(2);
        let effects = composing(&mut focus, &rows);
        assert_eq!(
            shown_but_the_footer(&effects),
            vec![Intent::Composer {
                kind: ComposerKind::New,
                message: None,
            }]
        );
        assert_eq!(focus.key_context(), KeyContext::Composer);
        assert!(focus.answers(CommandId::Back), "Esc is the controller's");
    }
}

#[test]
fn e_cap_e_and_f_answer_the_cursors_row() {
    for (command, kind) in [
        (CommandId::Reply, ComposerKind::Reply),
        (CommandId::ReplyAll, ComposerKind::ReplyAll),
        (
            CommandId::Forward,
            ComposerKind::Forward {
                form: postio_model::ForwardForm::This,
            },
        ),
    ] {
        let rows = List::received(3);
        let mut focus = mac();
        landed(&mut focus, &rows);
        let _ = run(&mut focus, CommandId::NextMessage, &rows);
        assert!(focus.answers(command), "{command} is the controller's");
        let effects = run(&mut focus, command, &rows);
        assert_eq!(
            shown_but_the_footer(&effects),
            vec![Intent::Composer {
                kind,
                message: Some(MessageId::new(101)),
            }],
            "{command} answers the row the cursor is on"
        );
    }
}

#[test]
fn from_the_open_message_they_answer_it_and_on_the_mac_replace_its_window() {
    let rows = List::received(3);
    let mut focus = mac();
    landed(&mut focus, &rows);
    let _ = run(&mut focus, CommandId::NextMessage, &rows);
    let _ = run(&mut focus, CommandId::OpenMessage, &rows);
    let effects = run(&mut focus, CommandId::ReplyAll, &rows);
    assert_eq!(
        shown_but_the_footer(&effects),
        vec![
            Intent::CloseSurface(SurfaceKind::Message),
            Intent::Composer {
                kind: ComposerKind::ReplyAll,
                message: Some(MessageId::new(101)),
            },
        ],
        "one secondary window at a time (M4)"
    );
    assert_eq!(focus.key_context(), KeyContext::Composer);
    assert_eq!(focus.reading(), None, "the message is no longer open");
}

#[test]
fn on_linux_the_composer_stacks_over_the_open_message() {
    let rows = List::received(2);
    let mut focus = linux();
    landed(&mut focus, &rows);
    let _ = run(&mut focus, CommandId::OpenMessage, &rows);
    let effects = run(&mut focus, CommandId::Reply, &rows);
    assert_eq!(
        shown_but_the_footer(&effects),
        vec![Intent::Composer {
            kind: ComposerKind::Reply,
            message: Some(MessageId::new(100)),
        }]
    );
    let _ = run(&mut focus, CommandId::Back, &rows);
    assert_eq!(focus.key_context(), KeyContext::Reader);
}

#[test]
fn a_reply_to_mail_still_on_its_way_out_is_refused_in_the_shared_words() {
    for state in [
        DraftState::Editing,
        DraftState::Queued,
        DraftState::Sending,
        DraftState::Failed,
        DraftState::Unconfirmed,
    ] {
        for command in [CommandId::Reply, CommandId::ReplyAll] {
            let rows = List::of(&[Some(state)]);
            let mut focus = mac();
            landed(&mut focus, &rows);
            let effects = run(&mut focus, command, &rows);
            assert_eq!(
                toasts(&effects),
                vec![(
                    postio_ui::focus_target::NO_REPLY_TO_OUTGOING.to_owned(),
                    ToastKind::Notice
                )],
                "{command} on mail that is {state:?}"
            );
            assert!(
                !shown(&effects)
                    .iter()
                    .any(|intent| matches!(intent, Intent::Composer { .. })),
                "no composer opens"
            );
            assert_eq!(focus.key_context(), KeyContext::List);
        }
    }
}

#[test]
fn a_sent_message_and_a_forward_are_not_refused() {
    let rows = List::of(&[Some(DraftState::Sent)]);
    let mut focus = mac();
    landed(&mut focus, &rows);
    let effects = run(&mut focus, CommandId::Reply, &rows);
    assert!(
        matches!(
            shown_but_the_footer(&effects).as_slice(),
            [Intent::Composer {
                kind: ComposerKind::Reply,
                ..
            }]
        ),
        "replying to your own sent mail answers its recipients"
    );

    let rows = List::of(&[Some(DraftState::Queued)]);
    let mut focus = mac();
    landed(&mut focus, &rows);
    let effects = run(&mut focus, CommandId::Forward, &rows);
    assert!(
        matches!(
            shown_but_the_footer(&effects).as_slice(),
            [Intent::Composer {
                kind: ComposerKind::Forward {
                    form: postio_model::ForwardForm::This,
                },
                ..
            }]
        ),
        "a forward has a recipient of its own to find"
    );
}

#[test]
fn with_no_account_to_write_from_c_offers_add_account() {
    let rows = List::received(0);
    let mut focus = mac();
    let _ = focus.handle(Input::Accounts(Vec::new()));
    let effects = run(&mut focus, CommandId::Compose, &rows);
    assert_eq!(
        toasts(&effects),
        vec![(
            postio_ui::focus_target::NO_ACCOUNT_TO_WRITE_FROM.to_owned(),
            ToastKind::Offer {
                label: postio_ui::focus_target::ADD_ACCOUNT.to_owned(),
                command: CommandId::AddAccount,
            }
        )]
    );
    assert_eq!(focus.key_context(), KeyContext::List, "no composer opened");

    let _ = focus.handle(Input::Accounts(vec![AccountId::new(1)]));
    let effects = run(&mut focus, CommandId::Compose, &rows);
    assert!(matches!(
        shown_but_the_footer(&effects).as_slice(),
        [Intent::Composer {
            kind: ComposerKind::New,
            ..
        }]
    ));
}

#[test]
fn edits_within_the_quiet_period_coalesce_into_one_save() {
    let rows = List::received(1);
    let mut focus = mac();
    let _ = composing(&mut focus, &rows);

    let mut tokens = Vec::new();
    for _ in 0..3 {
        let effects = focus.handle(Input::ComposerEdited);
        let set = timers(&effects);
        assert_eq!(set.len(), 1, "every edit re-arms the one timer");
        assert_eq!(set[0].1, Duration::from_millis(1500));
        assert_eq!(saved(&effects), None, "an edit saves nothing yet");
        tokens.push(set[0].0);
    }
    assert!(
        tokens.windows(2).all(|pair| pair[0] != pair[1]),
        "each arming is a timer of its own"
    );
    for stale in &tokens[..2] {
        assert!(
            focus.handle(Input::Timer(*stale)).is_empty(),
            "a timer an edit re-armed saves nothing"
        );
    }
    let effects = focus.handle(Input::Timer(tokens[2]));
    assert_eq!(saved(&effects), Some(FIRST), "the last edit's timer saves");
    assert_eq!(
        shown(&effects).len(),
        1,
        "and says nothing else: autosave is quiet"
    );
    assert!(
        focus.handle(Input::Timer(tokens[2])).is_empty(),
        "a timer fires once"
    );
    assert!(
        focus
            .handle(Input::DraftSaved {
                composition: FIRST,
                saved: Ok(true),
            })
            .is_empty()
    );
}

#[test]
fn esc_saves_at_once_closes_the_composer_and_says_the_draft_was_kept() {
    let rows = List::received(2);
    let mut focus = mac();
    let _ = composing(&mut focus, &rows);
    let pending = timers(&focus.handle(Input::ComposerEdited))[0].0;

    let effects = run(&mut focus, CommandId::Back, &rows);
    let said = shown(&effects);
    assert!(said.contains(&Intent::CloseSurface(SurfaceKind::Composer)));
    assert!(
        said.contains(&Intent::KeyboardHome),
        "the keyboard goes home"
    );
    assert_eq!(
        saved(&effects),
        Some(FIRST),
        "saved now, not after the wait"
    );
    assert!(toasts(&effects).is_empty(), "said once the save has landed");
    assert_eq!(focus.key_context(), KeyContext::List);
    assert!(
        focus.handle(Input::Timer(pending)).is_empty(),
        "the wait it cut short saves nothing more"
    );

    let effects = focus.handle(Input::DraftSaved {
        composition: FIRST,
        saved: Ok(true),
    });
    assert_eq!(
        toasts(&effects),
        vec![(
            "Draft saved locally 16:12".to_owned(),
            ToastKind::Completed {
                undoable: false,
                seconds: None,
            }
        )]
    );
}

#[test]
fn esc_on_a_composer_nothing_was_written_in_saves_nothing_and_says_nothing() {
    let rows = List::received(1);
    let mut focus = mac();
    let _ = composing(&mut focus, &rows);
    let effects = run(&mut focus, CommandId::Back, &rows);
    assert_eq!(
        shown_but_the_footer(&effects),
        vec![
            Intent::CloseSurface(SurfaceKind::Composer),
            Intent::KeyboardHome
        ]
    );
}

#[test]
fn a_save_with_nothing_to_keep_is_not_announced() {
    let rows = List::received(1);
    let mut focus = mac();
    let _ = composing(&mut focus, &rows);
    let _ = focus.handle(Input::ComposerEdited);
    let _ = run(&mut focus, CommandId::Back, &rows);
    let effects = focus.handle(Input::DraftSaved {
        composition: FIRST,
        saved: Ok(false),
    });
    assert!(toasts(&effects).is_empty());
}

#[test]
fn a_save_that_failed_is_said_in_its_own_words() {
    let rows = List::received(1);
    let mut focus = mac();
    let _ = composing(&mut focus, &rows);
    let _ = focus.handle(Input::ComposerEdited);
    let _ = run(&mut focus, CommandId::Back, &rows);
    let effects = focus.handle(Input::DraftSaved {
        composition: FIRST,
        saved: Err("This draft could not be saved.".to_owned()),
    });
    assert_eq!(
        toasts(&effects),
        vec![(
            "This draft could not be saved.".to_owned(),
            ToastKind::Notice
        )]
    );
}

#[test]
fn a_composer_its_window_closed_is_saved_as_esc_saves_it() {
    let rows = List::received(1);
    let mut focus = mac();
    let _ = composing(&mut focus, &rows);
    let _ = focus.handle(Input::ComposerEdited);
    let effects = focus.handle_on(Input::SurfaceClosed(SurfaceKind::Composer), &rows);
    assert_eq!(saved(&effects), Some(FIRST));
    assert!(shown(&effects).contains(&Intent::KeyboardHome));
    assert!(
        !shown(&effects).contains(&Intent::CloseSurface(SurfaceKind::Composer)),
        "it is closed already"
    );
}

#[test]
fn a_new_composition_saves_the_one_it_replaces_first() {
    let rows = List::received(2);
    let mut focus = mac();
    let _ = composing(&mut focus, &rows);
    let _ = focus.handle(Input::ComposerEdited);
    let effects = run(&mut focus, CommandId::Reply, &rows);
    assert_eq!(
        shown(&effects),
        vec![
            Intent::SaveDraft { composition: FIRST },
            Intent::Composer {
                kind: ComposerKind::Reply,
                message: Some(MessageId::new(100)),
            },
        ],
        "the words in the composer are saved before it is refilled"
    );
    let effects = focus.handle(Input::DraftSaved {
        composition: FIRST,
        saved: Ok(true),
    });
    assert_eq!(toasts(&effects).len(), 1);
    let token = timers(&focus.handle(Input::ComposerEdited))[0].0;
    assert_eq!(saved(&focus.handle(Input::Timer(token))), Some(FIRST + 1));
}

#[test]
fn a_draft_row_opens_in_the_composer() {
    let rows = List::of(&[Some(DraftState::Editing), None]);
    let mut focus = mac();
    landed(&mut focus, &rows);
    let effects = run(&mut focus, CommandId::OpenMessage, &rows);
    assert_eq!(
        shown_but_the_footer(&effects),
        vec![Intent::Composer {
            kind: ComposerKind::Draft,
            message: Some(MessageId::new(100)),
        }]
    );
    assert_eq!(focus.key_context(), KeyContext::Composer);
}

#[test]
fn edit_on_an_open_draft_on_its_way_opens_it_in_the_composer() {
    for state in [
        DraftState::Queued,
        DraftState::Failed,
        DraftState::Unconfirmed,
    ] {
        let rows = List::of(&[Some(state)]);
        let mut focus = mac();
        landed(&mut focus, &rows);
        let _ = run(&mut focus, CommandId::OpenMessage, &rows);
        assert_eq!(
            focus.reading(),
            Some(MessageId::new(100)),
            "it opens to be read"
        );
        let effects = run(&mut focus, CommandId::OpenMessage, &rows);
        assert_eq!(
            shown_but_the_footer(&effects),
            vec![
                Intent::CloseSurface(SurfaceKind::Message),
                Intent::Composer {
                    kind: ComposerKind::Draft,
                    message: Some(MessageId::new(100)),
                },
            ],
            "Edit, on mail that is {state:?}"
        );
    }
}

fn settles(command: CommandId, expected: Command) {
    let rows = List::of(&[Some(DraftState::Unconfirmed)]);
    let mut focus = mac();
    landed(&mut focus, &rows);
    let effects = run(&mut focus, command, &rows);
    let [(ticket, request)] = asked(&effects).try_into().expect("one request");
    assert_eq!(
        request,
        Request::DraftBehind {
            message: MessageId::new(100),
            command,
        }
    );
    let effects = focus.handle(Input::Reply(
        ticket,
        Reply::DraftBehind {
            message: MessageId::new(100),
            command,
            draft: Some(DraftId::new(9)),
        },
    ));
    assert_eq!(
        asked(&effects)
            .into_iter()
            .map(|(_, request)| request)
            .collect::<Vec<_>>(),
        vec![Request::Post(expected)]
    );
}

#[test]
fn cancel_retry_and_mark_sent_settle_the_draft_behind_the_row() {
    let draft = Some(DraftId::new(9));
    settles(CommandId::CancelSend, Command::CancelSend { draft });
    settles(CommandId::RetrySend, Command::RetrySend { draft });
    settles(CommandId::MarkSent, Command::MarkSent { draft });
}

#[test]
fn settling_a_message_that_is_no_draft_says_so() {
    let rows = List::received(1);
    let mut focus = mac();
    landed(&mut focus, &rows);
    let effects = run(&mut focus, CommandId::CancelSend, &rows);
    let [(ticket, _)] = asked(&effects).try_into().expect("one request");
    let effects = focus.handle(Input::Reply(
        ticket,
        Reply::DraftBehind {
            message: MessageId::new(100),
            command: CommandId::CancelSend,
            draft: None,
        },
    ));
    assert_eq!(
        toasts(&effects),
        vec![(
            postio_ui::focus_target::NOT_BEING_SENT.to_owned(),
            ToastKind::Notice
        )]
    );
    assert!(asked(&effects).is_empty());
}

#[test]
fn settling_the_open_draft_closes_it_and_the_keyboard_goes_home() {
    let rows = List::of(&[Some(DraftState::Failed), None]);
    let mut focus = mac();
    landed(&mut focus, &rows);
    let _ = run(&mut focus, CommandId::OpenMessage, &rows);
    let effects = run(&mut focus, CommandId::RetrySend, &rows);
    let said = shown(&effects);
    assert!(said.contains(&Intent::CloseSurface(SurfaceKind::Message)));
    assert!(said.contains(&Intent::KeyboardHome));
    assert_eq!(
        asked(&effects)
            .into_iter()
            .map(|(_, request)| request)
            .collect::<Vec<_>>(),
        vec![Request::DraftBehind {
            message: MessageId::new(100),
            command: CommandId::RetrySend,
        }]
    );
    assert_eq!(focus.key_context(), KeyContext::List);
}

#[test]
fn a_composer_the_frontend_opened_itself_is_saved_on_closing_too() {
    let rows = List::received(1);
    let mut focus = mac();
    landed(&mut focus, &rows);
    let _ = focus.handle_on(Input::SurfaceOpened(SurfaceKind::Composer), &rows);
    assert_eq!(focus.key_context(), KeyContext::Composer);
    let _ = focus.handle(Input::ComposerEdited);
    let effects = run(&mut focus, CommandId::Back, &rows);
    assert_eq!(saved(&effects), Some(FIRST));
}

#[test]
fn edits_with_no_composer_open_set_no_timer() {
    let mut focus = mac();
    assert!(focus.handle(Input::ComposerEdited).is_empty());
}

fn focused(focus: &mut FocusController, window: Window, rows: &List) {
    let _ = focus.handle_on(Input::WindowFocused(window), rows);
}

#[test]
fn pop_out_gives_the_composition_its_own_window_and_pop_in_brings_it_back() {
    let rows = List::received(1);
    let mut focus = linux();
    let _ = composing(&mut focus, &rows);

    let out = run(&mut focus, CommandId::PopOut, &rows);
    assert_eq!(
        shown_but_the_footer(&out),
        vec![
            Intent::ComposerWindow(true),
            Intent::PresentWindow(Window::Composer)
        ],
        "moved whole: nothing closed, nothing saved"
    );
    assert_eq!(focus.key_context(), KeyContext::ComposerWindow);
    assert_eq!(
        timers(&focus.handle(Input::ComposerEdited)).len(),
        1,
        "the composition in its own window is the same one, still saved as it is written"
    );

    focused(&mut focus, Window::Main, &rows);
    assert_eq!(
        focus.key_context(),
        KeyContext::List,
        "the main window behind is the list's"
    );
    focused(&mut focus, Window::Composer, &rows);

    let back = run(&mut focus, CommandId::PopIn, &rows);
    assert_eq!(
        shown_but_the_footer(&back),
        vec![
            Intent::ComposerWindow(false),
            Intent::PresentWindow(Window::Main)
        ]
    );
    assert_eq!(focus.key_context(), KeyContext::Composer);
}

#[test]
fn close_window_in_a_popped_out_composer_closes_it_and_saves_what_was_written() {
    let rows = List::received(1);
    let mut focus = linux();
    let _ = composing(&mut focus, &rows);
    let _ = run(&mut focus, CommandId::PopOut, &rows);
    let _ = focus.handle(Input::ComposerEdited);

    let effects = run(&mut focus, CommandId::CloseWindow, &rows);

    let said = shown(&effects);
    assert!(
        said.contains(&Intent::CloseSurface(SurfaceKind::Composer)),
        "{said:?}"
    );
    assert!(!said.contains(&Intent::Quit), "the main window stays");
    assert_eq!(saved(&effects), Some(FIRST));
    assert_eq!(focus.focused_window(), Window::Main);
    assert_eq!(focus.key_context(), KeyContext::List);
}

#[test]
fn a_popped_out_composer_its_window_closed_is_saved_as_esc_saves_it() {
    let rows = List::received(1);
    let mut focus = linux();
    let _ = composing(&mut focus, &rows);
    let _ = run(&mut focus, CommandId::PopOut, &rows);
    let _ = focus.handle(Input::ComposerEdited);

    let effects = focus.handle_on(Input::SurfaceClosed(SurfaceKind::Composer), &rows);

    assert_eq!(saved(&effects), Some(FIRST));
    assert_eq!(focus.focused_window(), Window::Main);
    assert_eq!(focus.key_context(), KeyContext::List);
}

#[test]
fn writing_again_while_a_composer_is_popped_out_brings_its_window_forward() {
    let rows = List::received(1);
    let mut focus = linux();
    let _ = composing(&mut focus, &rows);
    let _ = run(&mut focus, CommandId::PopOut, &rows);
    focused(&mut focus, Window::Main, &rows);

    let effects = run(&mut focus, CommandId::Compose, &rows);

    assert_eq!(
        shown_but_the_footer(&effects),
        vec![Intent::PresentWindow(Window::Composer)],
        "one composition at a time, and this one is not replaced"
    );
    assert_eq!(focus.key_context(), KeyContext::ComposerWindow);
}

#[test]
fn on_the_mac_pop_out_leaves_the_composer_where_it_is() {
    let rows = List::received(1);
    let mut focus = mac();
    let _ = composing(&mut focus, &rows);

    let effects = run(&mut focus, CommandId::PopOut, &rows);

    assert!(
        shown_but_the_footer(&effects).is_empty(),
        "the Mac's compose is a window of its own already: {effects:?}"
    );
    assert_eq!(focus.key_context(), KeyContext::Composer);
}

const WORDED: &str =
    "[focus.model]\nendpoint = \"http://127.0.0.1:11434/v1\"\nmodel = \"a-small-model\"\n";

fn replying(model: &str) -> (FocusController, List) {
    let rows = List::received(2);
    let mut focus = mac();
    let config = postio_config::Config::from_toml_str(model)
        .expect("a config")
        .focus;
    let _ = focus.handle(Input::Config(config));
    landed(&mut focus, &rows);
    let _ = run(&mut focus, CommandId::Reply, &rows);
    (focus, rows)
}

fn suggested(effects: &[Effect]) -> Vec<Option<Suggested>> {
    shown(effects)
        .into_iter()
        .filter_map(|intent| match intent {
            Intent::Suggestion(paragraphs) => Some(paragraphs),
            _ => None,
        })
        .collect()
}

fn the_ask(effects: &[Effect]) -> Request {
    let mut asks = asked(effects);
    assert_eq!(asks.len(), 1, "one ask: {asks:?}");
    asks.remove(0).1
}

fn offered(focus: &mut FocusController, rows: &List) -> Vec<Effect> {
    let _ = run(focus, CommandId::SuggestReply, rows);
    let effects = focus.handle_on(
        Input::SuggestReply {
            draft: "Sounds good.".to_owned(),
        },
        rows,
    );
    let Request::SuggestReply { stamp, .. } = the_ask(&effects) else {
        panic!("asked for something else");
    };
    focus.handle_on(
        Input::Reply(
            asked(&effects)[0].0,
            Reply::ReplySuggested {
                stamp,
                answer: Ok(Some(vec![vec!["Yes.".to_owned(), "Friday.".to_owned()]])),
            },
        ),
        rows,
    )
}

#[test]
fn mod_j_in_a_reply_wants_the_draft_and_then_asks_about_that_message() {
    let (mut focus, rows) = replying(WORDED);

    let wanted = run(&mut focus, CommandId::SuggestReply, &rows);
    assert!(asked(&wanted).is_empty(), "the draft comes first");
    assert!(shown(&wanted).contains(&Intent::SuggestReplyWanted));

    let effects = focus.handle_on(
        Input::SuggestReply {
            draft: "Sounds good.".to_owned(),
        },
        &rows,
    );
    assert!(matches!(
        the_ask(&effects),
        Request::SuggestReply { message, draft, .. }
            if message == MessageId::new(100) && draft == "Sounds good."
    ));
}

#[test]
fn without_a_model_or_with_the_switch_off_it_says_so_and_asks_nothing() {
    for config in ["", &format!("{WORDED}reply_suggestion = false\n")] {
        let (mut focus, rows) = replying(config);
        let effects = run(&mut focus, CommandId::SuggestReply, &rows);
        assert!(asked(&effects).is_empty());
        assert!(!shown(&effects).contains(&Intent::SuggestReplyWanted));
        assert_eq!(
            toasts(&effects),
            vec![(
                postio_ui::compose::SUGGEST_NEEDS_A_MODEL.to_owned(),
                ToastKind::Notice
            )]
        );
    }
}

#[test]
fn a_new_message_has_nothing_to_reply_to_so_mod_j_does_nothing() {
    let rows = List::received(2);
    let mut focus = mac();
    let _ = focus.handle(Input::Config(
        postio_config::Config::from_toml_str(WORDED).unwrap().focus,
    ));
    let _ = composing(&mut focus, &rows);
    let effects = run(&mut focus, CommandId::SuggestReply, &rows);
    assert!(asked(&effects).is_empty() && !shown(&effects).contains(&Intent::SuggestReplyWanted));
}

#[test]
fn the_answer_is_shown_beside_the_draft_and_tab_takes_it_in_one_step() {
    let (mut focus, rows) = replying(WORDED);
    let effects = offered(&mut focus, &rows);
    assert_eq!(
        suggested(&effects),
        vec![Some(Suggested {
            title: words::SUGGESTION_TITLE.to_owned(),
            choices: vec![vec!["Yes.".to_owned(), "Friday.".to_owned()]],
            replacing: Replacing::Nothing,
        })]
    );

    let used = run(&mut focus, CommandId::UseSuggestion, &rows);
    assert_eq!(
        shown(&used),
        vec![
            Intent::InsertSuggestion(
                vec!["Yes.".to_owned(), "Friday.".to_owned()],
                Replacing::Nothing
            ),
            Intent::Suggestion(None),
        ]
    );
    assert!(
        shown(&run(&mut focus, CommandId::UseSuggestion, &rows)).is_empty(),
        "nothing left to use"
    );
}

#[test]
fn escape_while_one_is_shown_dismisses_it_and_keeps_the_composer_open() {
    let (mut focus, rows) = replying(WORDED);
    let _ = offered(&mut focus, &rows);

    let effects = run(&mut focus, CommandId::Back, &rows);
    assert_eq!(shown(&effects), vec![Intent::Suggestion(None)]);
    assert_eq!(focus.key_context(), KeyContext::Composer, "still writing");

    let again = run(&mut focus, CommandId::Back, &rows);
    assert!(
        shown(&again).contains(&Intent::CloseSurface(SurfaceKind::Composer)),
        "the next Esc is the composer's own"
    );
}

#[test]
fn no_suggestion_and_a_failure_each_say_so_and_leave_the_draft_alone() {
    for (answer, said) in [
        (Ok(None), postio_ui::compose::NO_SUGGESTION.to_owned()),
        (
            Err("the model is down".to_owned()),
            "the model is down".to_owned(),
        ),
    ] {
        let (mut focus, rows) = replying(WORDED);
        let _ = run(&mut focus, CommandId::SuggestReply, &rows);
        let effects = focus.handle_on(
            Input::SuggestReply {
                draft: String::new(),
            },
            &rows,
        );
        let Request::SuggestReply { stamp, .. } = the_ask(&effects) else {
            panic!()
        };
        let effects = focus.handle_on(
            Input::Reply(
                asked(&effects)[0].0,
                Reply::ReplySuggested { stamp, answer },
            ),
            &rows,
        );
        assert_eq!(toasts(&effects), vec![(said, ToastKind::Notice)]);
        assert!(suggested(&effects).is_empty());
    }
}

#[test]
fn an_answer_for_a_composition_that_has_ended_is_dropped() {
    let (mut focus, rows) = replying(WORDED);
    let _ = run(&mut focus, CommandId::SuggestReply, &rows);
    let effects = focus.handle_on(
        Input::SuggestReply {
            draft: String::new(),
        },
        &rows,
    );
    let (ticket, Request::SuggestReply { stamp, .. }) = asked(&effects).remove(0) else {
        panic!()
    };
    let _ = run(&mut focus, CommandId::Back, &rows);

    let late = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::ReplySuggested {
                stamp,
                answer: Ok(Some(vec![vec!["Too late.".to_owned()]])),
            },
        ),
        &rows,
    );
    assert!(suggested(&late).is_empty() && toasts(&late).is_empty());
}

fn writing(model: &str) -> (FocusController, List) {
    let rows = List::received(2);
    let mut focus = mac();
    let config = postio_config::Config::from_toml_str(model)
        .expect("a config")
        .focus;
    let _ = focus.handle(Input::Config(config));
    let _ = composing(&mut focus, &rows);
    (focus, rows)
}

fn rewritten(
    focus: &mut FocusController,
    rows: &List,
    selection: bool,
    answer: Result<Option<String>, String>,
) -> Vec<Effect> {
    let _ = run(focus, CommandId::RewriteShorter, rows);
    let effects = focus.handle_on(
        Input::Rewrite {
            style: RewriteStyle::Shorter,
            text: "Hi Tove, I hope this finds you well.".to_owned(),
            selection,
        },
        rows,
    );
    let (ticket, Request::Rewrite { stamp, .. }) = asked(&effects).remove(0) else {
        panic!("asked for something else");
    };
    focus.handle_on(
        Input::Reply(ticket, Reply::Rewritten { stamp, answer }),
        rows,
    )
}

#[test]
fn a_rewrite_wants_the_text_then_asks_for_that_style() {
    let (mut focus, rows) = writing(WORDED);

    let wanted = run(&mut focus, CommandId::RewriteFriendlier, &rows);
    assert!(asked(&wanted).is_empty());
    assert!(shown(&wanted).contains(&Intent::RewriteWanted(RewriteStyle::Friendlier)));

    let effects = focus.handle_on(
        Input::Rewrite {
            style: RewriteStyle::Friendlier,
            text: "Hi".to_owned(),
            selection: true,
        },
        &rows,
    );
    assert!(matches!(
        the_ask(&effects),
        Request::Rewrite { style: RewriteStyle::Friendlier, text, selection: true, .. }
            if text == "Hi"
    ));
}

#[test]
fn every_style_has_its_own_command() {
    for (command, style) in [
        (CommandId::RewriteShorter, RewriteStyle::Shorter),
        (CommandId::RewriteFriendlier, RewriteStyle::Friendlier),
        (CommandId::RewriteFormal, RewriteStyle::MoreFormal),
        (CommandId::FixGrammar, RewriteStyle::Grammar),
    ] {
        let (mut focus, rows) = writing(WORDED);
        assert!(
            shown(&run(&mut focus, command, &rows)).contains(&Intent::RewriteWanted(style)),
            "{command:?}"
        );
    }
}

#[test]
fn without_a_model_or_the_switch_a_rewrite_says_so_and_asks_nothing() {
    for config in ["", &format!("{WORDED}rewrite = false\n")] {
        let (mut focus, rows) = writing(config);
        let effects = run(&mut focus, CommandId::RewriteShorter, &rows);
        assert!(asked(&effects).is_empty());
        assert!(
            !shown(&effects)
                .iter()
                .any(|i| matches!(i, Intent::RewriteWanted(_)))
        );
        assert_eq!(
            toasts(&effects),
            vec![(words::REWRITE_NEEDS_A_MODEL.to_owned(), ToastKind::Notice)]
        );
    }
}

#[test]
fn nothing_written_has_nothing_to_rewrite_and_asks_nothing() {
    let (mut focus, rows) = writing(WORDED);
    let _ = run(&mut focus, CommandId::RewriteShorter, &rows);
    let effects = focus.handle_on(
        Input::Rewrite {
            style: RewriteStyle::Shorter,
            text: "  ".to_owned(),
            selection: false,
        },
        &rows,
    );
    assert!(asked(&effects).is_empty());
    assert_eq!(
        toasts(&effects),
        vec![(words::NOTHING_TO_REWRITE.to_owned(), ToastKind::Notice)]
    );
}

#[test]
fn the_rewrite_sits_beside_the_draft_and_tab_replaces_the_whole_draft_or_the_selection() {
    for (selection, replacing) in [(false, Replacing::Draft), (true, Replacing::Selection)] {
        let (mut focus, rows) = writing(WORDED);
        let effects = rewritten(
            &mut focus,
            &rows,
            selection,
            Ok(Some("Hi Tove.\n\nBye".to_owned())),
        );
        assert_eq!(
            suggested(&effects),
            vec![Some(Suggested {
                title: "Shorter".to_owned(),
                choices: vec![vec!["Hi Tove.".to_owned(), "Bye".to_owned()]],
                replacing,
            })]
        );
        assert_eq!(
            shown(&run(&mut focus, CommandId::UseSuggestion, &rows)),
            vec![
                Intent::InsertSuggestion(vec!["Hi Tove.".to_owned(), "Bye".to_owned()], replacing),
                Intent::Suggestion(None),
            ]
        );
    }
}

#[test]
fn nothing_to_change_and_a_failure_each_say_so() {
    for (answer, said) in [
        (Ok(None), words::NOTHING_TO_CHANGE.to_owned()),
        (
            Err("the model is down".to_owned()),
            "the model is down".to_owned(),
        ),
    ] {
        let (mut focus, rows) = writing(WORDED);
        let effects = rewritten(&mut focus, &rows, false, answer);
        assert_eq!(toasts(&effects), vec![(said, ToastKind::Notice)]);
        assert!(suggested(&effects).is_empty());
    }
}

#[test]
fn up_to_three_short_answers_are_choices_and_tab_takes_the_first() {
    let (mut focus, rows) = replying(WORDED);
    let _ = run(&mut focus, CommandId::SuggestReply, &rows);
    let effects = focus.handle_on(
        Input::SuggestReply {
            draft: String::new(),
        },
        &rows,
    );
    let (ticket, Request::SuggestReply { stamp, .. }) = asked(&effects).remove(0) else {
        panic!()
    };
    let choices = vec![
        vec!["Yes.".to_owned()],
        vec!["No.".to_owned()],
        vec!["Maybe.".to_owned()],
    ];
    let shown_now = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::ReplySuggested {
                stamp,
                answer: Ok(Some(choices.clone())),
            },
        ),
        &rows,
    );
    assert_eq!(
        suggested(&shown_now)[0].as_ref().map(|s| s.choices.clone()),
        Some(choices)
    );

    let picked = focus.handle_on(Input::UseChoice(1), &rows);
    assert_eq!(
        shown(&picked),
        vec![
            Intent::InsertSuggestion(vec!["No.".to_owned()], Replacing::Nothing),
            Intent::Suggestion(None),
        ]
    );
}

#[test]
fn a_choice_that_is_not_there_is_ignored_and_tab_takes_the_first() {
    let (mut focus, rows) = replying(WORDED);
    let _ = offered(&mut focus, &rows);
    assert!(shown(&focus.handle_on(Input::UseChoice(5), &rows)).is_empty());
    assert!(!shown(&run(&mut focus, CommandId::UseSuggestion, &rows)).is_empty());
}

fn with_model(subject: bool) -> postio_config::FocusConfig {
    postio_config::Config::from_toml_str(&format!(
        "[focus.model]\nendpoint = \"http://127.0.0.1:11434/v1\"\nmodel = \"a-small-model\"\n\
         compose_subject = {subject}\n"
    ))
    .expect("a config")
    .focus
}

fn the_draft_wanted(effects: &[Effect]) -> Option<postio_focus::DraftEdit> {
    shown(effects).into_iter().find_map(|intent| match intent {
        Intent::ComposerDraftWanted(edit) => Some(edit),
        _ => None,
    })
}

fn written(text: &str) -> Box<postio_model::Draft> {
    let mut draft = postio_model::Draft::new(AccountId::new(1));
    draft.body.text = Some(text.to_owned());
    Box::new(draft)
}

fn subject_asked(effects: &[Effect]) -> Option<(Ticket, u64, AccountId, String)> {
    asked(effects)
        .into_iter()
        .find_map(|(ticket, request)| match request {
            Request::ComposeSubject {
                composition,
                account,
                text,
            } => Some((ticket, composition, account, text)),
            _ => None,
        })
}

fn subject_suggested(effects: &[Effect]) -> Option<(String, String)> {
    shown(effects).into_iter().find_map(|intent| match intent {
        Intent::SubjectSuggested { text, source } => Some((text, source)),
        _ => None,
    })
}

fn composing_with_model(subject: bool) -> (FocusController, List) {
    let mut focus = linux();
    let _ = focus.handle(Input::Config(with_model(subject)));
    let rows = List::received(1);
    landed(&mut focus, &rows);
    composing(&mut focus, &rows);
    (focus, rows)
}

#[test]
fn without_a_model_or_with_its_switch_off_the_composer_offers_no_subject() {
    let (mut focus, rows) = composing_with_model(false);
    let effects = run(&mut focus, CommandId::SuggestSubject, &rows);
    assert!(the_draft_wanted(&effects).is_none(), "its switch is off");
    let mut focus = linux();
    let rows = List::received(1);
    landed(&mut focus, &rows);
    composing(&mut focus, &rows);
    let effects = run(&mut focus, CommandId::SuggestSubject, &rows);
    assert!(the_draft_wanted(&effects).is_none(), "no model section");
}

#[test]
fn a_subject_is_asked_from_the_body_and_comes_back_as_a_suggestion_not_a_draft_edit() {
    let (mut focus, rows) = composing_with_model(true);

    let wanted = run(&mut focus, CommandId::SuggestSubject, &rows);
    let edit = the_draft_wanted(&wanted).expect("the draft is asked for");
    assert_eq!(edit, postio_focus::DraftEdit::SuggestSubject);

    let given = focus.handle_on(
        Input::ComposerDraft(edit, written("Here are the slides for Thursday.")),
        &rows,
    );
    let (ticket, composition, account, text) = subject_asked(&given).expect("the model is asked");
    assert_eq!(text, "Here are the slides for Thursday.");
    assert_eq!(account, AccountId::new(1));
    assert!(
        saved(&given).is_none(),
        "asking is not an edit of the draft"
    );

    let answered = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::ComposeSubject {
                composition,
                subject: Ok(Some("Slides for Thursday".to_owned())),
            },
        ),
        &rows,
    );
    assert_eq!(
        subject_suggested(&answered),
        Some(("Slides for Thursday".to_owned(), "a-small-model".to_owned()))
    );
    assert!(
        timers(&answered).is_empty(),
        "no autosave is armed by a suggestion"
    );
}

#[test]
fn nothing_is_asked_of_an_empty_body_and_an_answer_for_another_composition_is_dropped() {
    let (mut focus, rows) = composing_with_model(true);
    let wanted = run(&mut focus, CommandId::SuggestSubject, &rows);
    let edit = the_draft_wanted(&wanted).expect("asked");
    let empty = focus.handle_on(Input::ComposerDraft(edit, written("  ")), &rows);
    assert!(subject_asked(&empty).is_none());
    assert!(
        toasts(&empty)
            .iter()
            .any(|(text, _)| text.contains("Write")),
        "{:?}",
        toasts(&empty)
    );

    let given = focus.handle_on(
        Input::ComposerDraft(edit, written("Some words here.")),
        &rows,
    );
    let (ticket, composition, ..) = subject_asked(&given).expect("asked");
    let stale = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::ComposeSubject {
                composition: composition + 1,
                subject: Ok(Some("Late answer".to_owned())),
            },
        ),
        &rows,
    );
    assert!(subject_suggested(&stale).is_none());
}

#[test]
fn a_model_with_no_subject_to_offer_says_so() {
    let (mut focus, rows) = composing_with_model(true);
    let wanted = run(&mut focus, CommandId::SuggestSubject, &rows);
    let edit = the_draft_wanted(&wanted).expect("asked");
    let given = focus.handle_on(
        Input::ComposerDraft(edit, written("Some words here.")),
        &rows,
    );
    let (ticket, composition, ..) = subject_asked(&given).expect("asked");
    let answered = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::ComposeSubject {
                composition,
                subject: Ok(None),
            },
        ),
        &rows,
    );
    assert!(subject_suggested(&answered).is_none());
    assert!(
        toasts(&answered)
            .iter()
            .any(|(text, _)| text.contains("subject"))
    );
}

fn check_asked(
    effects: &[Effect],
) -> Option<(Ticket, u64, u64, bool, Option<postio_model::MessageId>)> {
    asked(effects)
        .into_iter()
        .find_map(|(ticket, request)| match request {
            Request::ComposeCheck {
                composition,
                token,
                attached,
                answering,
                ..
            } => Some((ticket, composition, token, attached, answering)),
            _ => None,
        })
}

fn noted(effects: &[Effect]) -> Option<Option<String>> {
    shown(effects).into_iter().find_map(|intent| match intent {
        Intent::DraftNote(line) => Some(line),
        _ => None,
    })
}

fn check_timer(effects: &[Effect]) -> Option<u64> {
    timers(effects)
        .into_iter()
        .find(|(_, after)| *after == postio_focus::CHECK_AFTER)
        .map(|(token, _)| token)
}

fn drafted_check(focus: &mut FocusController, rows: &List, text: &str) -> Vec<Effect> {
    let edited = focus.handle_on(Input::ComposerEdited, rows);
    let token = check_timer(&edited).expect("a check is scheduled after the edit");
    let wanted = focus.handle_on(Input::Timer(token), rows);
    let edit = the_draft_wanted(&wanted).expect("the draft is asked for");
    assert_eq!(edit, postio_focus::DraftEdit::CheckDraft);
    focus.handle_on(Input::ComposerDraft(edit, written(text)), rows)
}

#[test]
fn a_draft_is_checked_after_a_pause_and_the_answer_is_a_quiet_line() {
    let (mut focus, rows) = composing_with_model(true);
    let given = drafted_check(&mut focus, &rows, "The slides are attached.");
    let (ticket, composition, token, attached, _) =
        check_asked(&given).expect("the model is asked");
    assert!(!attached);
    assert!(saved(&given).is_none(), "checking is not saving");

    let answered = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::ComposeCheck {
                composition,
                token,
                note: Ok(Some(postio_client::protocol::ComposeNote::Attachment(
                    "The slides are attached.".to_owned(),
                ))),
            },
        ),
        &rows,
    );
    let line = noted(&answered)
        .expect("a line is shown")
        .expect("with words");
    assert!(line.contains("none is attached"), "{line}");
    assert!(line.contains("The slides are attached."), "{line}");
}

#[test]
fn with_its_switch_off_or_no_model_nothing_is_scheduled() {
    let mut focus = linux();
    let rows = List::received(1);
    landed(&mut focus, &rows);
    composing(&mut focus, &rows);
    assert!(check_timer(&focus.handle_on(Input::ComposerEdited, &rows)).is_none());

    let mut focus = linux();
    let _ = focus.handle(Input::Config(
        postio_config::Config::from_toml_str(
            "[focus.model]\nendpoint = \"http://127.0.0.1:11434/v1\"\nmodel = \"a-small-model\"\n\
             compose_checks = false\n",
        )
        .expect("a config")
        .focus,
    ));
    landed(&mut focus, &rows);
    composing(&mut focus, &rows);
    assert!(check_timer(&focus.handle_on(Input::ComposerEdited, &rows)).is_none());
}

#[test]
fn an_empty_draft_asks_nothing_and_clears_an_old_line() {
    let (mut focus, rows) = composing_with_model(true);
    let given = drafted_check(&mut focus, &rows, "   ");
    assert!(check_asked(&given).is_none());
    assert_eq!(noted(&given), Some(None));
}

#[test]
fn pressing_send_drops_a_check_still_running_and_never_waits_for_it() {
    let (mut focus, rows) = composing_with_model(true);
    let given = drafted_check(&mut focus, &rows, "The slides are attached.");
    let (ticket, composition, token, ..) = check_asked(&given).expect("asked");

    let _ = focus.handle_on(
        Input::SendQueued {
            draft: postio_model::DraftId::new(1),
            at: None,
        },
        &rows,
    );
    let late = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::ComposeCheck {
                composition,
                token,
                note: Ok(Some(postio_client::protocol::ComposeNote::Unanswered(
                    "Can you come?".to_owned(),
                ))),
            },
        ),
        &rows,
    );
    assert!(noted(&late).is_none(), "an answer after Send is dropped");
}

#[test]
fn a_newer_edit_makes_an_older_check_stale() {
    let (mut focus, rows) = composing_with_model(true);
    let given = drafted_check(&mut focus, &rows, "First words.");
    let (ticket, composition, token, ..) = check_asked(&given).expect("asked");
    let _ = focus.handle_on(Input::ComposerEdited, &rows);
    let late = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::ComposeCheck {
                composition,
                token,
                note: Ok(Some(postio_client::protocol::ComposeNote::Unanswered(
                    "Can you come?".to_owned(),
                ))),
            },
        ),
        &rows,
    );
    assert!(noted(&late).is_none());
}

fn replying_with_a_translator() -> (FocusController, List) {
    let rows = List::received(2);
    let mut policy = Policy::for_platform(Platform::Freedesktop);
    policy.caps.translate = true;
    let mut focus = FocusController::new(policy);
    landed(&mut focus, &rows);
    let _ = run(&mut focus, CommandId::Reply, &rows);
    (focus, rows)
}

fn translated(
    focus: &mut FocusController,
    rows: &List,
    draft: &str,
    answer: postio_focus::TranslatedReply,
) -> Vec<Effect> {
    let _ = run(focus, CommandId::TranslateReply, rows);
    let effects = focus.handle_on(
        Input::TranslateReply {
            draft: draft.to_owned(),
        },
        rows,
    );
    let (ticket, Request::TranslateReply { stamp, .. }) = asked(&effects).remove(0) else {
        panic!("asked for something else: {effects:?}");
    };
    focus.handle_on(
        Input::Reply(ticket, Reply::ReplyTranslated { stamp, answer }),
        rows,
    )
}

fn into_german(text: &str) -> postio_client::protocol::Translation {
    postio_client::protocol::Translation {
        text: text.to_owned(),
        from: "en".to_owned(),
        to: "de".to_owned(),
    }
}

#[test]
fn translate_my_reply_wants_the_draft_then_asks_about_the_letter_answered() {
    let (mut focus, rows) = replying_with_a_translator();

    let wanted = run(&mut focus, CommandId::TranslateReply, &rows);
    assert!(asked(&wanted).is_empty(), "the draft comes first");
    assert!(shown(&wanted).contains(&Intent::TranslateReplyWanted));

    let effects = focus.handle_on(
        Input::TranslateReply {
            draft: "Thanks, I will sign tomorrow.".to_owned(),
        },
        &rows,
    );
    assert!(matches!(
        the_ask(&effects),
        Request::TranslateReply { answering, draft, .. }
            if answering == MessageId::new(100) && draft == "Thanks, I will sign tomorrow."
    ));
}

#[test]
fn the_translation_sits_beside_the_draft_and_tab_replaces_the_draft() {
    let (mut focus, rows) = replying_with_a_translator();
    let effects = translated(
        &mut focus,
        &rows,
        "Thanks.\n\nSee you soon",
        Ok(Some(Ok(into_german("Danke.\n\nBis bald")))),
    );
    assert_eq!(
        suggested(&effects),
        vec![Some(Suggested {
            title: "Your reply in German \u{b7} translated on this computer".to_owned(),
            choices: vec![vec!["Danke.".to_owned(), "Bis bald".to_owned()]],
            replacing: Replacing::Draft,
        })]
    );
    assert_eq!(
        shown(&run(&mut focus, CommandId::UseSuggestion, &rows)),
        vec![
            Intent::InsertSuggestion(
                vec!["Danke.".to_owned(), "Bis bald".to_owned()],
                Replacing::Draft
            ),
            Intent::Suggestion(None),
        ]
    );
}

#[test]
fn each_reason_a_reply_is_not_translated_is_said_and_the_draft_is_left_alone() {
    use postio_client::protocol::Untranslated;
    for (answer, said) in [
        (
            Ok(Some(Err(Untranslated::SameLanguage))),
            "Your reply is already in the thread's language",
        ),
        (
            Ok(Some(Err(Untranslated::UnknownLanguage))),
            "Postio cannot tell which language this thread is in",
        ),
        (
            Ok(Some(Err(Untranslated::NotInstalled {
                from: "en".to_owned(),
                to: "de".to_owned(),
            }))),
            "English to German is not installed on this computer",
        ),
        (
            Ok(Some(Err(Untranslated::Failed))),
            "Your reply could not be translated",
        ),
        (Ok(None), "Your reply could not be translated"),
        (Err("the store is closed".to_owned()), "the store is closed"),
    ] {
        let (mut focus, rows) = replying_with_a_translator();
        let effects = translated(&mut focus, &rows, "Thanks", answer);
        assert_eq!(toasts(&effects), vec![(said.to_owned(), ToastKind::Notice)]);
        assert!(suggested(&effects).is_empty());
    }
}

#[test]
fn nothing_written_has_nothing_to_translate_and_asks_nothing() {
    let (mut focus, rows) = replying_with_a_translator();
    let _ = run(&mut focus, CommandId::TranslateReply, &rows);
    let effects = focus.handle_on(
        Input::TranslateReply {
            draft: "  \n".to_owned(),
        },
        &rows,
    );
    assert!(asked(&effects).is_empty());
    assert_eq!(
        toasts(&effects),
        vec![(words::NOTHING_TO_TRANSLATE.to_owned(), ToastKind::Notice)]
    );
}

#[test]
fn translate_my_reply_is_answered_only_in_a_reply_with_a_translator() {
    let (focus, _) = replying_with_a_translator();
    assert!(focus.answers(CommandId::TranslateReply));

    let rows = List::received(2);
    let mut without = mac();
    landed(&mut without, &rows);
    let _ = run(&mut without, CommandId::Reply, &rows);
    assert!(!without.answers(CommandId::TranslateReply));
    assert!(
        run(&mut without, CommandId::TranslateReply, &rows)
            .iter()
            .all(|effect| !matches!(effect, Effect::Ask(..)))
    );

    let mut new_mail = FocusController::new({
        let mut policy = Policy::for_platform(Platform::Freedesktop);
        policy.caps.translate = true;
        policy
    });
    let _ = composing(&mut new_mail, &rows);
    assert!(
        !shown(&run(&mut new_mail, CommandId::TranslateReply, &rows))
            .contains(&Intent::TranslateReplyWanted),
        "a new message answers no letter, so it has no thread's language"
    );
}
