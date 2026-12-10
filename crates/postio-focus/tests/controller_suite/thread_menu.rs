use crate::search_support::{asks, shown};
use postio_config::paths::Platform;
use postio_core::{Command, CommandId, MessageTarget};
use postio_focus::{
    Effect, FocusController, Input, Intent, OutlineInput, Policy, Reply, Request, RowFacts, Rows,
    SurfaceKind, Ticket, ToastKind,
};
use postio_model::listing::MessageSummary;
use postio_model::thread_view::{Line, ThreadMember, ThreadView};
use postio_model::{EmailAddress, MessageId, ThreadId};
use postio_ui::focus_list::{FocusRow, lone};
use postio_ui::thread_outline::{OutlineView, ThreadMenuView};

pub(crate) struct List {
    muted: Vec<Option<u32>>,
    split: Option<(MessageId, ThreadId)>,
}

impl List {
    fn below_split(&self, position: u32) -> Option<u32> {
        match self.split {
            Some(_) => position.checked_sub(1),
            None => Some(position),
        }
    }
}

impl Rows for List {
    fn len(&self) -> u32 {
        self.muted.len() as u32 + u32::from(self.split.is_some())
    }
    fn facts(&self, position: u32) -> Option<RowFacts> {
        if position >= self.len() {
            return None;
        }
        let Some(at) = self.below_split(position) else {
            let (id, thread) = self.split?;
            return Some(RowFacts {
                id,
                digest: false,
                threads: vec![thread],
                writes: false,
            });
        };
        Some(RowFacts {
            id: MessageId::new(100 + i64::from(at)),
            digest: false,
            threads: vec![ThreadId::new(500 + i64::from(at))],
            writes: false,
        })
    }
    fn position_of(&self, message: MessageId) -> Option<u32> {
        if self.split.is_some_and(|(id, _)| id == message) {
            return Some(0);
        }
        let at = message.get() - 100;
        (0..self.muted.len() as i64)
            .contains(&at)
            .then_some(at as u32 + u32::from(self.split.is_some()))
    }
    fn row(&self, position: u32) -> Option<FocusRow> {
        let position = self.below_split(position)?;
        let muted = *self.muted.get(position as usize)?;
        let mut summary = lone(MessageSummary {
            validation_code: None,
            id: MessageId::new(100 + i64::from(position)),
            thread: Some(ThreadId::new(500 + i64::from(position))),
            from: Some(EmailAddress::new(Some("Ben Ortiz"), "ben@example.com")),
            subject: Some("Harbor API draft v3".into()),
            preview: None,
            received_at: jiff::civil::datetime(2026, 9, 21, 9, 14, 0, 0)
                .to_zoned_datetime(jiff::tz::TimeZone::UTC)
                .unwrap()
                .timestamp(),
            seen: true,
            flagged: false,
            answered: false,
            send_state: None,
            send_at: None,
            has_attachments: false,
            thread_count: 6,
            to: Vec::new(),
        });
        summary.message_count = 6;
        summary.muted = muted;
        Some(FocusRow::conversation(summary))
    }
}

fn member_id(thread: ThreadId, index: usize) -> MessageId {
    MessageId::new(thread.get() * 100 + index as i64)
}

fn view(thread: ThreadId) -> ThreadView {
    let at = jiff::civil::datetime(2026, 9, 21, 9, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .unwrap()
        .timestamp();
    ThreadView {
        thread,
        subject: Some("Harbor API draft v3".into()),
        members: (0..6)
            .map(|index| ThreadMember {
                id: member_id(thread, index),
                from: Some(if index % 2 == 0 {
                    EmailAddress::new(Some("Ana Ruiz"), "ana@example.com")
                } else {
                    EmailAddress::new(Some("Ben Adeyemi"), "ben@example.com")
                }),
                own: false,
                at: at + jiff::SignedDuration::from_mins(index as i64),
                seen: index < 4,
                has_attachments: false,
                line: Line::Own(format!("Message {index} says its own thing.")),
                answers: None,
                marker: false,
            })
            .collect(),
        draft: None,
        muted: None,
        labels: Vec::new(),
    }
}

fn focus() -> FocusController {
    FocusController::new(Policy::for_platform(Platform::Apple))
}

fn list() -> List {
    List {
        muted: vec![None, None],
        split: None,
    }
}

fn run(focus: &mut FocusController, command: CommandId, rows: &List) -> Vec<Effect> {
    focus.handle_on(Input::Command(command), rows)
}

fn read_asked(effects: &[Effect]) -> Option<(Ticket, ThreadId)> {
    asks(effects)
        .into_iter()
        .find_map(|(ticket, request)| match request {
            Request::ReadThread(thread) => Some((ticket, thread)),
            _ => None,
        })
}

pub(crate) fn window() -> (FocusController, List) {
    let rows = list();
    let mut focus = focus();
    let _ = focus.open(postio_model::ListScope::Focus(
        postio_model::FocusScope::Inbox,
    ));
    let _ = focus.landed(&rows, true);
    let effects = run(&mut focus, CommandId::OpenMessage, &rows);
    let (ticket, thread) = read_asked(&effects).expect("opening a thread reads it");
    let _ = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::ThreadRead {
                thread,
                view: Ok(Some(view(thread))),
            },
        ),
        &rows,
    );
    (focus, rows)
}

fn menu_of(effects: &[Effect]) -> Option<ThreadMenuView> {
    shown(effects).into_iter().find_map(|intent| match intent {
        Intent::ThreadMenu(menu) => Some(*menu),
        _ => None,
    })
}

fn outline_of(effects: &[Effect]) -> Option<OutlineView> {
    shown(effects)
        .into_iter()
        .rev()
        .find_map(|intent| match intent {
            Intent::Outline(outline) => Some(*outline),
            _ => None,
        })
}

fn requests(effects: &[Effect]) -> Vec<Request> {
    asks(effects)
        .into_iter()
        .map(|(_, request)| request)
        .collect()
}

fn closed(effects: &[Effect], kind: SurfaceKind) -> bool {
    shown(effects)
        .iter()
        .any(|intent| matches!(intent, Intent::CloseSurface(closed) if *closed == kind))
}

fn opened_message(effects: &[Effect]) -> Option<MessageId> {
    shown(effects).into_iter().find_map(|intent| match intent {
        Intent::OpenMessage { message, .. } => Some(message),
        _ => None,
    })
}

#[test]
fn the_thread_menu_opens_over_the_window_in_two_groups() {
    let (mut focus, rows) = window();
    let effects = run(&mut focus, CommandId::ThreadMenu, &rows);
    let menu = menu_of(&effects).expect("the menu opens");
    let titles: Vec<_> = menu
        .groups
        .iter()
        .map(|group| group.title.as_str())
        .collect();
    assert_eq!(titles, ["Whole thread", "This message only"]);
    assert_eq!(menu.groups[0].entries[3].title, "Mute thread");
    assert!(menu.groups[1].entries[0].enabled, "message 5 can be split");
    assert_eq!(
        focus.key_context(),
        postio_ui::keymap::KeyContext::Reader,
        "the menu is the window's keys"
    );
    let effects = run(&mut focus, CommandId::Back, &rows);
    assert!(
        closed(&effects, SurfaceKind::ThreadMenu),
        "Escape closes it"
    );
}

#[test]
fn the_menu_on_the_first_message_says_split_is_not_offered() {
    let (mut focus, rows) = window();
    let _ = run(&mut focus, CommandId::FirstInConversation, &rows);
    let effects = run(&mut focus, CommandId::ThreadMenu, &rows);
    let menu = menu_of(&effects).expect("the menu opens");
    assert!(!menu.groups[1].entries[0].enabled);
}

#[test]
fn choosing_split_in_the_menu_splits_the_message_shown() {
    let (mut focus, rows) = window();
    let _ = run(&mut focus, CommandId::ThreadMenu, &rows);
    let effects = focus.handle_on(Input::ThreadMenuPick(CommandId::SplitThread), &rows);
    assert!(closed(&effects, SurfaceKind::ThreadMenu));
    let thread = ThreadId::new(500);
    assert!(
        requests(&effects).contains(&Request::Post(Command::SplitThread {
            message: Some(member_id(thread, 4)),
            rejoin: None,
        })),
        "split posts the shown message: {effects:?}"
    );
}

#[test]
fn split_on_the_first_message_is_refused_with_a_notice_and_asks_nothing() {
    let (mut focus, rows) = window();
    let _ = run(&mut focus, CommandId::FirstInConversation, &rows);
    let effects = run(&mut focus, CommandId::SplitThread, &rows);
    assert!(
        requests(&effects).is_empty(),
        "nothing is sent: {effects:?}"
    );
    let said = shown(&effects).into_iter().find_map(|intent| match intent {
        Intent::Toast {
            text,
            kind: ToastKind::Notice,
        } => Some(text),
        _ => None,
    });
    let said = said.expect("it says why");
    assert!(said.contains("first message"), "{said}");
}

#[test]
fn the_outline_opens_on_the_message_shown_with_every_message_and_chip() {
    let (mut focus, rows) = window();
    let effects = run(&mut focus, CommandId::ThreadOutline, &rows);
    let outline = outline_of(&effects).expect("the outline opens");
    assert_eq!(outline.rows.len(), 6);
    assert_eq!(outline.cursor, 4);
    assert!(outline.rows[4].current);
    assert_eq!(
        outline.people,
        [("Ana Ruiz".to_owned(), 3), ("Ben Adeyemi".to_owned(), 3)]
    );
    assert_eq!(focus.key_context(), postio_ui::keymap::KeyContext::Outline);
}

#[test]
fn typing_and_person_chips_narrow_the_outline() {
    let (mut focus, rows) = window();
    let _ = run(&mut focus, CommandId::ThreadOutline, &rows);
    let effects = focus.handle_on(Input::Outline(OutlineInput::Typed("ben".into())), &rows);
    let outline = outline_of(&effects).expect("redrawn");
    assert_eq!(
        outline
            .rows
            .iter()
            .map(|row| row.number)
            .collect::<Vec<_>>(),
        [2, 4, 6]
    );
    let effects = focus.handle_on(Input::Outline(OutlineInput::Typed(String::new())), &rows);
    assert_eq!(outline_of(&effects).unwrap().rows.len(), 6);
    let effects = focus.handle_on(
        Input::Outline(OutlineInput::Person(Some("Ana Ruiz".into()))),
        &rows,
    );
    let outline = outline_of(&effects).unwrap();
    assert_eq!(outline.person.as_deref(), Some("Ana Ruiz"));
    assert_eq!(
        outline
            .rows
            .iter()
            .map(|row| row.number)
            .collect::<Vec<_>>(),
        [1, 3, 5]
    );
}

#[test]
fn slash_puts_the_keyboard_in_the_filter() {
    let (mut focus, rows) = window();
    let _ = run(&mut focus, CommandId::ThreadOutline, &rows);
    let effects = focus.handle_on(Input::Outline(OutlineInput::FocusFilter), &rows);
    assert!(
        shown(&effects)
            .iter()
            .any(|intent| matches!(intent, Intent::OutlineFocusFilter))
    );
    let effects = run(&mut focus, CommandId::Search, &rows);
    assert!(
        shown(&effects)
            .iter()
            .any(|intent| matches!(intent, Intent::OutlineFocusFilter)),
        "the Search key does the same"
    );
}

#[test]
fn the_outline_offers_u_only_while_the_filter_does_not_have_the_keyboard() {
    let (mut focus, rows) = window();
    let effects = run(&mut focus, CommandId::ThreadOutline, &rows);
    assert_eq!(
        outline_of(&effects).unwrap().first_unread_key.as_deref(),
        Some("u")
    );
    let effects = focus.handle_on(Input::Outline(OutlineInput::FocusFilter), &rows);
    assert_eq!(
        outline_of(&effects).expect("redrawn").first_unread_key,
        None,
        "u types a letter in the filter"
    );
    let effects = focus.handle_on(Input::Outline(OutlineInput::Filtering(false)), &rows);
    assert_eq!(
        outline_of(&effects)
            .expect("redrawn")
            .first_unread_key
            .as_deref(),
        Some("u"),
        "the keyboard left the filter"
    );
    let effects = focus.handle_on(Input::Outline(OutlineInput::Filtering(true)), &rows);
    assert_eq!(
        outline_of(&effects).expect("redrawn").first_unread_key,
        None
    );
}

#[test]
fn up_and_down_move_the_outline_s_cursor_and_stop_at_the_ends() {
    let (mut focus, rows) = window();
    let _ = run(&mut focus, CommandId::ThreadOutline, &rows);
    let effects = focus.handle_on(Input::Outline(OutlineInput::Move(1)), &rows);
    assert_eq!(outline_of(&effects).unwrap().cursor, 5);
    let effects = focus.handle_on(Input::Outline(OutlineInput::Move(1)), &rows);
    assert_eq!(outline_of(&effects).unwrap().cursor, 5, "the end stays");
    let effects = focus.handle_on(Input::Outline(OutlineInput::Move(-9)), &rows);
    assert_eq!(outline_of(&effects).unwrap().cursor, 0);
}

#[test]
fn u_goes_to_the_first_unread_inside_the_outline() {
    let (mut focus, rows) = window();
    let _ = run(&mut focus, CommandId::ThreadOutline, &rows);
    let _ = focus.handle_on(Input::Outline(OutlineInput::Move(-9)), &rows);
    let effects = run(&mut focus, CommandId::OutlineFirstUnread, &rows);
    assert_eq!(outline_of(&effects).unwrap().cursor, 4);
}

#[test]
fn return_on_a_filtered_row_shows_that_message_and_closes_the_outline() {
    let (mut focus, rows) = window();
    let _ = run(&mut focus, CommandId::ThreadOutline, &rows);
    let _ = focus.handle_on(Input::Outline(OutlineInput::Typed("ben".into())), &rows);
    let _ = focus.handle_on(Input::Outline(OutlineInput::Move(-9)), &rows);
    let effects = run(&mut focus, CommandId::OpenMessage, &rows);
    assert!(closed(&effects, SurfaceKind::Outline));
    assert_eq!(
        opened_message(&effects),
        Some(member_id(ThreadId::new(500), 1)),
        "message 2, the first of Ben's"
    );
    let kicker = shown(&effects).into_iter().find_map(|intent| match intent {
        Intent::Kicker(text) => Some(text),
        _ => None,
    });
    assert!(
        kicker.is_some_and(|text| text.starts_with("Message 2 of 6")),
        "the walk is on message 2"
    );
}

#[test]
fn escape_closes_the_outline_and_the_window_keeps_its_message() {
    let (mut focus, rows) = window();
    let _ = run(&mut focus, CommandId::ThreadOutline, &rows);
    let effects = run(&mut focus, CommandId::Back, &rows);
    assert!(closed(&effects, SurfaceKind::Outline));
    assert!(opened_message(&effects).is_none());
}

#[test]
fn m_in_the_window_mutes_the_thread_and_again_unmutes_it() {
    let (mut focus, rows) = window();
    let thread = ThreadId::new(500);
    let effects = run(&mut focus, CommandId::MuteThread, &rows);
    assert_eq!(
        requests(&effects),
        [Request::Post(Command::MuteThread {
            thread: Some(thread),
            muted: true
        })]
    );
    let effects = run(&mut focus, CommandId::MuteThread, &rows);
    assert_eq!(
        requests(&effects),
        [Request::Post(Command::MuteThread {
            thread: Some(thread),
            muted: false
        })]
    );
    let effects = run(&mut focus, CommandId::ThreadMenu, &rows);
    assert_eq!(
        menu_of(&effects).unwrap().groups[0].entries[3].title,
        "Mute thread"
    );
}

#[test]
fn the_menu_offers_unmute_once_the_thread_is_muted() {
    let (mut focus, rows) = window();
    let _ = run(&mut focus, CommandId::MuteThread, &rows);
    let effects = run(&mut focus, CommandId::ThreadMenu, &rows);
    assert_eq!(
        menu_of(&effects).unwrap().groups[0].entries[3].title,
        "Unmute thread"
    );
}

#[test]
fn m_on_a_list_row_mutes_that_thread_and_a_muted_row_unmutes() {
    let mut rows = list();
    let mut focus = focus();
    let _ = focus.open(postio_model::ListScope::Focus(
        postio_model::FocusScope::Inbox,
    ));
    let _ = focus.landed(&rows, true);
    let effects = run(&mut focus, CommandId::MuteThread, &rows);
    assert_eq!(
        requests(&effects),
        [Request::Post(Command::MuteThread {
            thread: Some(ThreadId::new(500)),
            muted: true
        })]
    );
    rows.muted[0] = Some(1);
    let effects = run(&mut focus, CommandId::MuteThread, &rows);
    assert_eq!(
        requests(&effects),
        [Request::Post(Command::MuteThread {
            thread: Some(ThreadId::new(500)),
            muted: false
        })]
    );
}

#[test]
fn delete_just_this_message_aims_the_message_shown_not_its_thread() {
    let (mut focus, rows) = window();
    let effects = run(&mut focus, CommandId::DeleteThisMessage, &rows);
    let aims: Vec<_> = requests(&effects)
        .into_iter()
        .filter_map(|request| match request {
            Request::Send { aims, .. } => Some(aims),
            _ => None,
        })
        .flatten()
        .collect();
    assert_eq!(
        aims,
        [MessageTarget::Messages(vec![member_id(
            ThreadId::new(500),
            4
        )])]
    );
}

#[test]
fn move_just_this_message_opens_the_folder_picker() {
    let (mut focus, rows) = window();
    let effects = run(&mut focus, CommandId::MoveThisMessage, &rows);
    assert!(
        shown(&effects)
            .iter()
            .any(|intent| matches!(intent, Intent::OpenPicker(_))),
        "{effects:?}"
    );
    assert!(
        requests(&effects)
            .iter()
            .any(|request| matches!(request, Request::Folders { .. }))
    );
}

fn change(focus: &mut FocusController, rows: &List, thread: ThreadId) -> Ticket {
    let effects = focus.handle_on(
        Input::Event(postio_core::Event::ThreadChanged {
            account: postio_model::AccountId::new(1),
            thread,
            members_added: Vec::new(),
        }),
        rows,
    );
    read_asked(&effects)
        .expect("the window reads its thread again")
        .0
}

fn without(thread: ThreadId, gone: &[i64]) -> ThreadView {
    let mut left = view(thread);
    left.members
        .retain(|member| !gone.contains(&member.id.get()));
    left
}

fn read_back(
    focus: &mut FocusController,
    ticket: Ticket,
    thread: ThreadId,
    view: Option<ThreadView>,
    rows: &List,
) -> Vec<Effect> {
    focus.handle_on(
        Input::Reply(
            ticket,
            Reply::ThreadRead {
                thread,
                view: Ok(view),
            },
        ),
        rows,
    )
}

fn read_back_deleted(
    focus: &mut FocusController,
    ticket: Ticket,
    thread: ThreadId,
    view: Option<ThreadView>,
    rows: &List,
) -> Vec<Effect> {
    let effects = read_back(focus, ticket, thread, view, rows);
    let (ticket, message) = asks(&effects)
        .into_iter()
        .find_map(|(ticket, request)| match request {
            Request::ThreadOf(message) => Some((ticket, message)),
            _ => None,
        })
        .expect("asks where the message went");
    focus.handle_on(
        Input::Reply(
            ticket,
            Reply::ThreadOf {
                message,
                thread: None,
            },
        ),
        rows,
    )
}

fn notice(effects: &[Effect]) -> Option<String> {
    shown(effects).into_iter().find_map(|intent| match intent {
        Intent::Toast {
            text,
            kind: ToastKind::Notice,
        } => Some(text),
        _ => None,
    })
}

fn thread_bar_of(effects: &[Effect]) -> bool {
    shown(effects)
        .iter()
        .any(|intent| matches!(intent, Intent::ThreadBar(_)))
}

#[test]
fn deleting_just_this_message_shows_the_next_newer_one_and_says_so() {
    let (mut focus, rows) = window();
    let thread = ThreadId::new(500);
    let effects = run(&mut focus, CommandId::DeleteThisMessage, &rows);
    assert_eq!(
        opened_message(&effects),
        Some(member_id(thread, 5)),
        "the window moves to the next newer message: {effects:?}"
    );
    assert!(notice(&effects).is_some(), "and says so: {effects:?}");
    assert!(thread_bar_of(&effects), "the bar is drawn for the new one");
    assert!(
        read_asked(&effects).is_some(),
        "the thread is read again: {effects:?}"
    );
    let (ticket, _) = read_asked(&effects).unwrap();
    let effects = read_back(
        &mut focus,
        ticket,
        thread,
        Some(without(thread, &[member_id(thread, 4).get()])),
        &rows,
    );
    assert_eq!(opened_message(&effects), None, "{effects:?}");
    assert!(!closed(&effects, SurfaceKind::Message));
}

#[test]
fn deleting_the_newest_message_falls_back_to_the_next_older_one() {
    let (mut focus, rows) = window();
    let thread = ThreadId::new(500);
    let _ = run(&mut focus, CommandId::LatestInConversation, &rows);
    let effects = run(&mut focus, CommandId::DeleteThisMessage, &rows);
    assert_eq!(opened_message(&effects), Some(member_id(thread, 4)));
    assert!(notice(&effects).is_some());
}

#[test]
fn a_message_deleted_elsewhere_moves_the_window_to_the_nearest_and_says_so() {
    let (mut focus, rows) = window();
    let thread = ThreadId::new(500);
    let ticket = change(&mut focus, &rows, thread);
    let gone = member_id(thread, 4).get();
    let effects = read_back_deleted(
        &mut focus,
        ticket,
        thread,
        Some(without(thread, &[gone])),
        &rows,
    );
    assert_eq!(opened_message(&effects), Some(member_id(thread, 5)));
    assert!(notice(&effects).is_some(), "{effects:?}");
}

#[test]
fn the_nearest_remaining_is_older_when_nothing_newer_is_left() {
    let (mut focus, rows) = window();
    let thread = ThreadId::new(500);
    let ticket = change(&mut focus, &rows, thread);
    let gone = [member_id(thread, 4).get(), member_id(thread, 5).get()];
    let effects = read_back_deleted(
        &mut focus,
        ticket,
        thread,
        Some(without(thread, &gone)),
        &rows,
    );
    assert_eq!(opened_message(&effects), Some(member_id(thread, 3)));
}

#[test]
fn the_window_closes_when_no_message_of_the_thread_is_left() {
    let (mut focus, rows) = window();
    let thread = ThreadId::new(500);
    let ticket = change(&mut focus, &rows, thread);
    let effects = read_back_deleted(&mut focus, ticket, thread, None, &rows);
    assert!(closed(&effects, SurfaceKind::Message), "{effects:?}");
    let (mut focus, rows) = window();
    let ticket = change(&mut focus, &rows, thread);
    let gone: Vec<i64> = (0..6).map(|i| member_id(thread, i).get()).collect();
    let effects = read_back_deleted(
        &mut focus,
        ticket,
        thread,
        Some(without(thread, &gone)),
        &rows,
    );
    assert!(closed(&effects, SurfaceKind::Message), "{effects:?}");
}

#[test]
fn a_change_that_leaves_the_message_shown_keeps_it_as_a_move_does() {
    // A move files the message elsewhere but it stays in its thread, so the
    // window keeps showing it: only a message gone from the thread moves it.
    let (mut focus, rows) = window();
    let thread = ThreadId::new(500);
    let ticket = change(&mut focus, &rows, thread);
    let effects = read_back(&mut focus, ticket, thread, Some(view(thread)), &rows);
    assert_eq!(opened_message(&effects), None, "{effects:?}");
    assert!(notice(&effects).is_none());
    assert!(!closed(&effects, SurfaceKind::Message));
}

fn split_thread() -> ThreadId {
    ThreadId::new(600)
}

fn only(thread: ThreadId, from: ThreadId, keep: &[usize]) -> ThreadView {
    let mut cut = view(from);
    cut.thread = thread;
    cut.members
        .retain(|member| keep.iter().any(|i| member.id == member_id(from, *i)));
    cut
}

fn thread_asked(effects: &[Effect]) -> Option<(Ticket, MessageId)> {
    asks(effects)
        .into_iter()
        .find_map(|(ticket, request)| match request {
            Request::ThreadOf(message) => Some((ticket, message)),
            _ => None,
        })
}

fn answer_thread_of(
    focus: &mut FocusController,
    rows: &List,
    ticket: Ticket,
    message: MessageId,
    thread: Option<ThreadId>,
) -> Vec<Effect> {
    focus.handle_on(
        Input::Reply(ticket, Reply::ThreadOf { message, thread }),
        rows,
    )
}

fn kicker_of(effects: &[Effect]) -> Option<String> {
    shown(effects).into_iter().find_map(|intent| match intent {
        Intent::Kicker(text) => Some(text),
        _ => None,
    })
}

#[test]
fn splitting_the_shown_message_follows_it_into_its_new_thread_and_undo_follows_it_back() {
    let (mut focus, rows) = window();
    let old = ThreadId::new(500);
    let new = split_thread();
    let shown_message = member_id(old, 4);
    let _ = focus.handle_on(Input::ThreadMenuPick(CommandId::SplitThread), &rows);

    let ticket = change(&mut focus, &rows, old);
    let effects = read_back(
        &mut focus,
        ticket,
        old,
        Some(only(old, old, &[0, 1, 2, 3])),
        &rows,
    );
    assert_eq!(opened_message(&effects), None, "{effects:?}");
    assert!(notice(&effects).is_none(), "no 'gone' notice: {effects:?}");
    let (ticket, asked) = thread_asked(&effects).expect("asks where the message went");
    assert_eq!(asked, shown_message);
    let effects = answer_thread_of(&mut focus, &rows, ticket, asked, Some(new));
    let (ticket, thread) = read_asked(&effects).expect("reads the new thread");
    assert_eq!(thread, new);
    let two = ThreadView {
        thread: new,
        ..only(new, old, &[4, 5])
    };
    let effects = read_back(&mut focus, ticket, new, Some(two), &rows);
    assert_eq!(opened_message(&effects), None, "{effects:?}");
    assert!(
        notice(&effects).is_none(),
        "the Undo toast stays: {effects:?}"
    );
    assert!(thread_bar_of(&effects), "the bar is the new thread's");
    assert!(
        kicker_of(&effects).is_some_and(|text| text.starts_with("Message 1 of 2")),
        "{effects:?}"
    );

    let ticket = change(&mut focus, &rows, new);
    let effects = read_back(&mut focus, ticket, new, None, &rows);
    assert!(!closed(&effects, SurfaceKind::Message), "{effects:?}");
    let (ticket, asked) = thread_asked(&effects).expect("asks where the message went");
    let effects = answer_thread_of(&mut focus, &rows, ticket, asked, Some(old));
    let (ticket, thread) = read_asked(&effects).expect("reads the old thread");
    assert_eq!(thread, old);
    let effects = read_back(&mut focus, ticket, old, Some(view(old)), &rows);
    assert_eq!(opened_message(&effects), None, "{effects:?}");
    assert!(notice(&effects).is_none(), "{effects:?}");
    assert!(
        kicker_of(&effects).is_some_and(|text| text.starts_with("Message 5 of 6")),
        "back in the original thread: {effects:?}"
    );
}

#[test]
fn a_message_that_no_longer_exists_is_gone_as_before() {
    let (mut focus, rows) = window();
    let old = ThreadId::new(500);
    let ticket = change(&mut focus, &rows, old);
    let gone = member_id(old, 4).get();
    let effects = read_back(&mut focus, ticket, old, Some(without(old, &[gone])), &rows);
    let (ticket, asked) = thread_asked(&effects).expect("asks where the message went");
    let effects = answer_thread_of(&mut focus, &rows, ticket, asked, None);
    assert_eq!(opened_message(&effects), Some(member_id(old, 5)));
    assert!(notice(&effects).is_some(), "{effects:?}");
}

fn cursor_at(effects: &[Effect]) -> Option<u32> {
    shown(effects)
        .into_iter()
        .rev()
        .find_map(|intent| match intent {
            Intent::Cursor { position, .. } => Some(position),
            _ => None,
        })
}

fn split_from_the_window(landed_first: bool) -> (FocusController, List, Vec<Effect>) {
    let (mut focus, rows) = window();
    let (old, new) = (ThreadId::new(500), split_thread());
    let after = List {
        split: Some((member_id(old, 5), new)),
        ..list()
    };
    let _ = focus.handle_on(Input::ThreadMenuPick(CommandId::SplitThread), &rows);
    let mut effects = Vec::new();
    if landed_first {
        effects.extend(focus.landed(&after, false));
    }
    let ticket = change(&mut focus, &after, old);
    let read = read_back(
        &mut focus,
        ticket,
        old,
        Some(only(old, old, &[0, 1, 2, 3])),
        &after,
    );
    let (ticket, asked) = thread_asked(&read).expect("asks where the message went");
    let read = answer_thread_of(&mut focus, &after, ticket, asked, Some(new));
    let (ticket, _) = read_asked(&read).expect("reads the new thread");
    let two = only(new, old, &[4, 5]);
    effects.extend(read_back(&mut focus, ticket, new, Some(two), &after));
    if !landed_first {
        effects.extend(focus.landed(&after, false));
    }
    (focus, after, effects)
}

#[test]
fn a_split_from_the_window_takes_the_list_cursor_to_the_new_thread() {
    for landed_first in [true, false] {
        let (mut focus, after, effects) = split_from_the_window(landed_first);
        assert_eq!(
            cursor_at(&effects),
            Some(0),
            "the cursor is on the new thread's row (list landed first: {landed_first}): {effects:?}"
        );
        assert_eq!(focus.reading(), Some(member_id(ThreadId::new(500), 4)));
        let _ = run(&mut focus, CommandId::Back, &after);
        let row = focus
            .cursor()
            .and_then(|at| after.facts(at))
            .map(|row| row.threads);
        assert_eq!(
            row,
            Some(vec![split_thread()]),
            "Esc returns to the thread the message now belongs to"
        );
    }
}
