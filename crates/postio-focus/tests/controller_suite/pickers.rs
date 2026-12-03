use crate::search_support::{asks, shown};
use postio_config::paths::Platform;
use postio_core::{Command, CommandId, Event, InvocationId, InvocationOutcome, MessageTarget};
use postio_focus::{
    Anchor, Effect, FocusController, FoldersRead, Input, Intent, LabelsRead, PickerField,
    PickerKind, PickerView, Policy, Reply, Request, RowFacts, Rows, SurfaceKind, ToastKind,
};
use postio_model::{
    AccountId, DraftId, Label, LabelId, Mailbox, MailboxId, MailboxRole, MessageId, ThreadId,
};
use postio_ui::keymap::KeyContext;
use postio_ui::pickers;

struct List {
    rows: Vec<RowFacts>,
}

impl List {
    fn of(len: i64) -> Self {
        List {
            rows: (0..len)
                .map(|at| RowFacts {
                    id: MessageId::new(100 + at),
                    digest: false,
                    threads: vec![ThreadId::new(500 + at)],
                    writes: false,
                })
                .collect(),
        }
    }
}

impl Rows for List {
    fn len(&self) -> u32 {
        self.rows.len() as u32
    }
    fn facts(&self, position: u32) -> Option<RowFacts> {
        self.rows.get(position as usize).cloned()
    }
    fn position_of(&self, message: MessageId) -> Option<u32> {
        self.rows
            .iter()
            .position(|row| row.id == message)
            .map(|at| at as u32)
    }
    fn said(&self, position: u32) -> Option<(String, String)> {
        (position < self.len()).then(|| ("Ada Example".to_owned(), format!("Subject {position}")))
    }
}

fn saturday_afternoon() -> jiff::ZonedDateTime {
    local_at(2026, 9, 26, 16, 9)
}

fn local_at(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> jiff::ZonedDateTime {
    jiff::civil::datetime(
        year as i16,
        month as i8,
        day as i8,
        hour as i8,
        minute as i8,
        0,
        0,
    )
    .to_zoned_datetime(jiff::tz::TimeZone::system())
    .unwrap()
}

fn controller(platform: Platform) -> FocusController {
    let mut focus = FocusController::new(Policy::for_platform(platform));
    focus.handle(Input::Clock(Some(saturday_afternoon())));
    focus
}

fn mac() -> FocusController {
    controller(Platform::Apple)
}

fn asked(effects: &[Effect]) -> Vec<Request> {
    asks(effects)
        .into_iter()
        .map(|(_, request)| request)
        .collect()
}

fn opened(effects: &[Effect]) -> PickerView {
    shown(effects)
        .into_iter()
        .find_map(|intent| match intent {
            Intent::OpenPicker(view) => Some(view),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no picker opened in {effects:?}"))
}

fn view(effects: &[Effect]) -> PickerView {
    shown(effects)
        .into_iter()
        .rev()
        .find_map(|intent| match intent {
            Intent::OpenPicker(view) | Intent::PickerRows(view) => Some(view),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no picker drawn in {effects:?}"))
}

fn token(view: &PickerView, name: &str) -> u64 {
    view.rows
        .iter()
        .find(|row| row.name == name)
        .unwrap_or_else(|| panic!("no row {name:?} in {:?}", view.rows))
        .token
}

fn run(focus: &mut FocusController, command: CommandId, rows: &List) -> Vec<Effect> {
    focus.handle_on(Input::Command(command), rows)
}

fn sent(effects: &[Effect]) -> (Command, Vec<MessageTarget>) {
    let sends: Vec<(Command, Vec<MessageTarget>)> = asked(effects)
        .into_iter()
        .filter_map(|request| match request {
            Request::Send { command, aims, .. } => Some((command, aims)),
            _ => None,
        })
        .collect();
    assert_eq!(sends.len(), 1, "one send in {effects:?}");
    sends[0].clone()
}

fn closes_the_picker(effects: &[Effect]) -> bool {
    shown(effects).contains(&Intent::CloseSurface(SurfaceKind::Picker))
}

fn label(id: i64, name: &str) -> Label {
    let mut label = Label::new(AccountId::new(1), name);
    label.id = LabelId::new(id);
    label
}

fn folder(id: i64, name: &str, role: MailboxRole) -> Mailbox {
    let mut folder = Mailbox::new(AccountId::new(1), name, None);
    folder.id = MailboxId::new(id);
    folder.role = role;
    folder
}

fn labels_read() -> LabelsRead {
    LabelsRead {
        account: AccountId::new(1),
        labels: vec![label(1, "Atlas"), label(2, "Harbor")],
        counts: vec![(LabelId::new(1), 4)],
        carried: vec![
            (ThreadId::new(500), label(1, "Atlas")),
            (ThreadId::new(501), label(1, "Atlas")),
        ],
    }
}

fn answer(
    focus: &mut FocusController,
    effects: &[Effect],
    rows: &List,
    reply: impl FnOnce(u64) -> Reply,
) -> Vec<Effect> {
    let (ticket, stamp) = asks(effects)
        .into_iter()
        .find_map(|(ticket, request)| match request {
            Request::Labels { stamp, .. }
            | Request::Folders { stamp }
            | Request::CreateLabel { stamp, .. }
            | Request::CreateFolder { stamp, .. }
            | Request::FolderNamed { stamp, .. } => Some((ticket, stamp)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no picker read in {effects:?}"));
    focus.handle_on(Input::Reply(ticket, reply(stamp)), rows)
}

#[test]
fn s_h_l_and_m_open_their_picker_at_the_cursors_row() {
    let rows = List::of(3);
    for (command, kind, title) in [
        (CommandId::Snooze, PickerKind::Snooze, pickers::SNOOZE_TITLE),
        (
            CommandId::RemindIfNoReply,
            PickerKind::Remind,
            pickers::REMIND_TITLE,
        ),
        (CommandId::AddLabel, PickerKind::Label, pickers::LABEL_TITLE),
        (CommandId::Move, PickerKind::Move, pickers::MOVE_TITLE),
    ] {
        let mut focus = mac();
        focus.handle_on(Input::Point(1), &rows);
        assert!(focus.answers(command), "{command:?} is the controller's");
        let effects = run(&mut focus, command, &rows);
        let view = opened(&effects);
        assert_eq!(view.kind, kind);
        assert_eq!(view.anchor, Anchor::Row(1), "hung from the cursor's row");
        assert_eq!(view.title, title);
        assert_eq!(view.target, "Ada Example \u{b7} Subject 1");
        assert_eq!(focus.key_context(), KeyContext::Picker, "{kind:?}");

        let back = run(&mut focus, CommandId::Back, &rows);
        assert!(closes_the_picker(&back), "{back:?}");
        assert!(shown(&back).contains(&Intent::KeyboardHome));
        assert_eq!(focus.key_context(), KeyContext::List);
    }
}

#[test]
fn the_label_and_move_pickers_read_what_they_list_when_they_open() {
    let rows = List::of(3);
    let mut focus = mac();
    focus.handle_on(Input::Point(1), &rows);
    let effects = run(&mut focus, CommandId::AddLabel, &rows);
    assert_eq!(opened(&effects).field, PickerField::Filter);
    assert_eq!(opened(&effects).placeholder, pickers::LABEL_FILTER);
    assert!(
        asked(&effects).iter().any(|request| matches!(
            request,
            Request::Labels { message: Some(message), threads, .. }
                if *message == MessageId::new(101) && *threads == [ThreadId::new(501)]
        )),
        "the cursor's message names the account; its conversations what is applied: {effects:?}"
    );

    let mut focus = mac();
    focus.handle_on(Input::Point(1), &rows);
    let effects = run(&mut focus, CommandId::Move, &rows);
    assert_eq!(opened(&effects).placeholder, pickers::MOVE_FILTER);
    assert!(
        asked(&effects)
            .iter()
            .any(|request| matches!(request, Request::Folders { .. })),
        "{effects:?}"
    );
}

#[test]
fn from_the_open_message_a_picker_hangs_from_it_and_aims_at_the_message() {
    let rows = List::of(3);
    let mut focus = mac();
    focus.handle_on(Input::Point(0), &rows);
    run(&mut focus, CommandId::ToggleSelection, &rows);
    focus.handle_on(Input::Point(2), &rows);
    run(&mut focus, CommandId::OpenMessage, &rows);
    assert_eq!(focus.reading(), Some(MessageId::new(102)));

    let effects = run(&mut focus, CommandId::Snooze, &rows);
    let view = opened(&effects);
    assert_eq!(view.anchor, Anchor::OpenMessage);
    assert_eq!(view.target, "Ada Example \u{b7} Subject 2");
    let effects = run(&mut focus, CommandId::PickerChoose1, &rows);
    let (_, aims) = sent(&effects);
    assert_eq!(
        aims,
        vec![MessageTarget::Threads(vec![ThreadId::new(502)])],
        "the message, not the selection"
    );
    assert!(closes_the_picker(&effects));
    assert!(
        !shown(&effects).contains(&Intent::KeyboardHome),
        "the message is still open under it"
    );
    assert_eq!(focus.key_context(), KeyContext::Reader);
}

#[test]
fn a_number_key_picks_a_numbered_preset() {
    let rows = List::of(3);
    let mut focus = mac();
    focus.handle_on(Input::Point(0), &rows);
    let effects = run(&mut focus, CommandId::Snooze, &rows);
    let view = opened(&effects);
    let now = saturday_afternoon();
    let presets = postio_ui::schedule::snooze_presets(now.clone());
    let drawn: Vec<(&str, &str, Option<&str>)> = view
        .rows
        .iter()
        .map(|row| (row.name.as_str(), row.detail.as_str(), row.key.as_deref()))
        .collect();
    let wanted: Vec<(String, String, Option<&str>)> = presets
        .iter()
        .zip(["1", "2", "3", "4"])
        .map(|((name, at), key)| {
            (
                (*name).to_owned(),
                pickers::when_label(at.clone(), now.clone()),
                Some(key),
            )
        })
        .collect();
    assert_eq!(
        drawn,
        wanted
            .iter()
            .map(|(name, detail, key)| (name.as_str(), detail.as_str(), *key))
            .collect::<Vec<_>>(),
        "the four presets, numbered in the controller"
    );
    assert_eq!(view.field, PickerField::Date);
    assert_eq!(view.placeholder, pickers::DATE_PLACEHOLDER);
    assert_eq!(view.hint.as_deref(), Some(pickers::TYPE_A_DATE));

    let effects = run(&mut focus, CommandId::PickerChoose2, &rows);
    assert_eq!(
        sent(&effects),
        (
            Command::Snooze {
                target: MessageTarget::Selection,
                until: Some(presets[1].1.timestamp()),
            },
            vec![MessageTarget::Threads(vec![ThreadId::new(500)])],
        ),
        "`2` is tomorrow morning"
    );
    assert!(closes_the_picker(&effects));
    assert!(shown(&effects).contains(&Intent::KeyboardHome));
}

#[test]
fn tab_then_tue_9am_is_the_same_instant_on_both_platforms() {
    let rows = List::of(1);
    let mut chosen = Vec::new();
    for platform in [Platform::Freedesktop, Platform::Apple] {
        let mut focus = controller(platform);
        focus.handle_on(Input::Point(0), &rows);
        run(&mut focus, CommandId::Snooze, &rows);
        assert_eq!(
            shown(&run(&mut focus, CommandId::PickerTypeDate, &rows)),
            vec![Intent::PickerField],
            "Tab puts the keyboard in the date field"
        );
        let effects = focus.handle_on(
            Input::PickerTyped {
                text: "receipts".to_owned(),
            },
            &rows,
        );
        assert_eq!(view(&effects).hint.as_deref(), Some(pickers::NOT_A_DATE));
        assert!(
            asked(&run(&mut focus, CommandId::PickerConfirm, &rows)).is_empty(),
            "words that are no date send nothing"
        );

        let effects = focus.handle_on(
            Input::PickerTyped {
                text: "tue 9am".to_owned(),
            },
            &rows,
        );
        assert_eq!(view(&effects).typed, "tue 9am");
        assert_eq!(view(&effects).hint.as_deref(), Some("Tue 29 Sep, 09:00"));
        let effects = run(&mut focus, CommandId::PickerConfirm, &rows);
        let (command, _) = sent(&effects);
        assert!(closes_the_picker(&effects));
        chosen.push(command);
    }
    let tuesday = local_at(2026, 9, 29, 9, 0).timestamp();
    assert_eq!(
        chosen,
        vec![
            Command::Snooze {
                target: MessageTarget::Selection,
                until: Some(tuesday),
            };
            2
        ],
        "both platforms read it through the one parser"
    );
}

#[test]
fn remind_offers_its_presets_and_sets_a_reminder() {
    let rows = List::of(1);
    let mut focus = mac();
    focus.handle_on(Input::Point(0), &rows);
    let effects = run(&mut focus, CommandId::RemindIfNoReply, &rows);
    let view = opened(&effects);
    let names: Vec<&str> = view.rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Tomorrow",
            "In 2 working days",
            "End of the week",
            "In a week"
        ]
    );
    assert_eq!(
        view.footnote,
        pickers::remind_footnote(saturday_afternoon())
    );
    let effects = focus.handle_on(Input::PickerChoose(token(&view, "Tomorrow")), &rows);
    assert_eq!(
        sent(&effects).0,
        Command::RemindIfNoReply {
            target: MessageTarget::Selection,
            at: Some(local_at(2026, 9, 27, 9, 0).timestamp()),
        },
        "a click chooses a row as its number would"
    );
}

#[test]
fn space_toggles_a_label_on_the_aim_and_return_closes() {
    let rows = List::of(3);
    let mut focus = mac();
    focus.handle_on(Input::Point(0), &rows);
    run(&mut focus, CommandId::ToggleSelection, &rows);
    run(&mut focus, CommandId::ExtendSelectionDown, &rows);
    assert_eq!(focus.cursor(), Some(1));

    let effects = run(&mut focus, CommandId::AddLabel, &rows);
    assert_eq!(opened(&effects).target, "2 threads");
    assert!(
        asked(&effects).iter().any(|request| matches!(
            request,
            Request::Labels { threads, .. }
                if *threads == [ThreadId::new(500), ThreadId::new(501)]
        )),
        "{effects:?}"
    );
    let effects = answer(&mut focus, &effects, &rows, |stamp| Reply::Labels {
        stamp,
        answer: Ok(labels_read()),
    });
    let listed = view(&effects);
    let atlas = listed.rows.iter().find(|row| row.name == "Atlas").unwrap();
    assert!(atlas.applied && atlas.dot);
    assert_eq!(atlas.detail, pickers::APPLIED);
    let harbor = listed.rows.iter().find(|row| row.name == "Harbor").unwrap();
    assert!(!harbor.applied);
    assert_eq!(harbor.detail, "0");
    assert!(harbor.key.is_none(), "labels are not numbered");

    let effects = focus.handle_on(Input::PickerToggle(token(&listed, "Harbor")), &rows);
    let (command, aims) = sent(&effects);
    assert_eq!(
        command,
        Command::AddLabel {
            target: MessageTarget::Selection,
            label: Some(LabelId::new(2)),
            on: Some(true),
        }
    );
    assert_eq!(
        aims,
        vec![MessageTarget::Threads(vec![
            ThreadId::new(500),
            ThreadId::new(501)
        ])]
    );
    assert!(!closes_the_picker(&effects));
    let listed = view(&effects);
    assert!(
        listed
            .rows
            .iter()
            .find(|row| row.name == "Harbor")
            .unwrap()
            .applied
    );

    let effects = focus.handle_on(Input::PickerToggle(token(&listed, "Atlas")), &rows);
    assert_eq!(
        sent(&effects).0,
        Command::AddLabel {
            target: MessageTarget::Selection,
            label: Some(LabelId::new(1)),
            on: Some(false),
        }
    );

    let effects = run(&mut focus, CommandId::PickerConfirm, &rows);
    assert!(closes_the_picker(&effects));
    assert!(asked(&effects).is_empty(), "Return sends nothing more");
    assert_eq!(focus.selection(), postio_core::state::Selection::default());
    assert_eq!(focus.key_context(), KeyContext::List);
}

#[test]
fn a_name_nobody_has_makes_a_label_and_puts_it_on() {
    let rows = List::of(1);
    let mut focus = mac();
    focus.handle_on(Input::Point(0), &rows);
    let effects = run(&mut focus, CommandId::AddLabel, &rows);
    answer(&mut focus, &effects, &rows, |stamp| Reply::Labels {
        stamp,
        answer: Ok(labels_read()),
    });
    let effects = focus.handle_on(
        Input::PickerTyped {
            text: "Receipts ".to_owned(),
        },
        &rows,
    );
    let listed = view(&effects);
    let create = &listed.rows[0];
    assert!(create.create, "{:?}", listed.rows);
    assert_eq!(create.name, pickers::create_label("Receipts"));

    let effects = focus.handle_on(Input::PickerToggle(create.token), &rows);
    assert!(
        asked(&effects).iter().any(|request| matches!(
            request,
            Request::CreateLabel { account, name, .. }
                if *account == AccountId::new(1) && name == "Receipts"
        )),
        "{effects:?}"
    );
    let effects = answer(&mut focus, &effects, &rows, |stamp| Reply::LabelCreated {
        stamp,
        answer: Ok(label(3, "Receipts")),
    });
    assert_eq!(
        sent(&effects).0,
        Command::AddLabel {
            target: MessageTarget::Selection,
            label: Some(LabelId::new(3)),
            on: Some(true),
        }
    );
    let listed = view(&effects);
    assert_eq!(listed.typed, "", "the filter empties for the next");
    let names: Vec<&str> = listed.rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(names, ["Atlas", "Harbor", "Receipts"]);
    assert!(listed.rows[2].applied);
}

fn folders_read() -> FoldersRead {
    FoldersRead {
        folders: vec![
            folder(1, "INBOX", MailboxRole::Inbox),
            folder(2, "Archive", MailboxRole::Archive),
            folder(3, "Travel", MailboxRole::Regular),
        ],
        conversations: Vec::new(),
        recent: Vec::new(),
    }
}

fn made(
    focus: &mut FocusController,
    effects: &[Effect],
    rows: &List,
    outcome: InvocationOutcome,
    folder: Mailbox,
) -> Vec<Effect> {
    let invocation = InvocationId::next();
    let path = folder.path.clone();
    let taken = answer(focus, effects, rows, |stamp| Reply::FolderAsked {
        stamp,
        answer: Ok((invocation, AccountId::new(1), path.clone())),
    });
    assert!(!closes_the_picker(&taken), "it waits for the session");
    let other = focus.handle_on(
        Input::Event(Event::InvocationFinished {
            invocation: InvocationId::next(),
            outcome: InvocationOutcome::Completed,
        }),
        rows,
    );
    assert!(
        asked(&other).is_empty(),
        "another command's ending: {other:?}"
    );
    let finished = focus.handle_on(
        Input::Event(Event::InvocationFinished {
            invocation,
            outcome,
        }),
        rows,
    );
    if !asked_for(&finished, &path) {
        return finished;
    }
    answer(focus, &finished, rows, |stamp| Reply::FolderCreated {
        stamp,
        answer: Ok(folder),
    })
}

fn asked_for(effects: &[Effect], wanted: &str) -> bool {
    asked(effects).iter().any(|request| {
        matches!(
            request,
            Request::FolderNamed { account, path, .. }
                if *account == AccountId::new(1) && path == wanted
        )
    })
}

fn asks_for_folder(effects: &[Effect], wanted: &str) -> bool {
    asked(effects).iter().any(|request| {
        matches!(
            request,
            Request::CreateFolder { message, name, .. }
                if *message == Some(MessageId::new(100)) && name == wanted
        )
    })
}

#[test]
fn a_name_no_folder_has_makes_the_folder_and_moves_the_mail_into_it() {
    let rows = List::of(1);
    let mut focus = mac();
    focus.handle_on(Input::Point(0), &rows);
    let effects = run(&mut focus, CommandId::Move, &rows);
    answer(&mut focus, &effects, &rows, |stamp| Reply::Folders {
        stamp,
        answer: Ok(folders_read()),
    });
    let effects = focus.handle_on(
        Input::PickerTyped {
            text: "Receipts ".to_owned(),
        },
        &rows,
    );
    let listed = view(&effects);
    let names: Vec<&str> = listed.rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(names, [pickers::create_folder("Receipts")]);
    assert!(listed.rows[0].create);

    let effects = focus.handle_on(Input::PickerChoose(listed.rows[0].token), &rows);
    assert!(asks_for_folder(&effects, "Receipts"), "{effects:?}");
    assert!(!closes_the_picker(&effects), "it waits for the folder");

    let effects = made(
        &mut focus,
        &effects,
        &rows,
        InvocationOutcome::Completed,
        folder(9, "Receipts", MailboxRole::Regular),
    );
    assert!(closes_the_picker(&effects));
    assert_eq!(
        sent(&effects).0,
        Command::Move {
            target: MessageTarget::Selection,
            to: Some(MailboxId::new(9)),
        }
    );
    assert!(asked(&effects).contains(&Request::NoteMove(MailboxId::new(9))));
    assert_eq!(focus.key_context(), KeyContext::List);
}

#[test]
fn return_on_a_new_name_makes_the_folder_too() {
    let rows = List::of(1);
    let mut focus = mac();
    focus.handle_on(Input::Point(0), &rows);
    let effects = run(&mut focus, CommandId::Move, &rows);
    answer(&mut focus, &effects, &rows, |stamp| Reply::Folders {
        stamp,
        answer: Ok(folders_read()),
    });
    focus.handle_on(
        Input::PickerTyped {
            text: "Receipts".to_owned(),
        },
        &rows,
    );
    let effects = run(&mut focus, CommandId::PickerConfirm, &rows);
    assert!(asks_for_folder(&effects, "Receipts"), "{effects:?}");
}

#[test]
fn a_taken_or_special_name_offers_no_new_folder() {
    let rows = List::of(1);
    let mut focus = mac();
    focus.handle_on(Input::Point(0), &rows);
    let effects = run(&mut focus, CommandId::Move, &rows);
    answer(&mut focus, &effects, &rows, |stamp| Reply::Folders {
        stamp,
        answer: Ok(folders_read()),
    });
    let effects = focus.handle_on(
        Input::PickerTyped {
            text: "Receipts".to_owned(),
        },
        &rows,
    );
    assert!(view(&effects).rows[0].create, "a free name is offered");
    for typed in ["travel", "inbox", "INBOX", "Trash", "Sent"] {
        let effects = focus.handle_on(
            Input::PickerTyped {
                text: typed.to_owned(),
            },
            &rows,
        );
        assert!(
            view(&effects).rows.iter().all(|row| !row.create),
            "{typed}: {:?}",
            view(&effects).rows
        );
    }
}

#[test]
fn a_folder_that_could_not_be_made_leaves_the_picker_up_and_moves_nothing() {
    let rows = List::of(1);
    let mut focus = mac();
    focus.handle_on(Input::Point(0), &rows);
    let effects = run(&mut focus, CommandId::Move, &rows);
    answer(&mut focus, &effects, &rows, |stamp| Reply::Folders {
        stamp,
        answer: Ok(folders_read()),
    });
    let effects = focus.handle_on(
        Input::PickerTyped {
            text: "A/B".to_owned(),
        },
        &rows,
    );
    let effects = focus.handle_on(Input::PickerChoose(view(&effects).rows[0].token), &rows);
    let effects = made(
        &mut focus,
        &effects,
        &rows,
        InvocationOutcome::Rejected {
            reason: "A folder's name cannot hold \"/\"".to_owned(),
        },
        folder(9, "A/B", MailboxRole::Regular),
    );
    assert!(asked(&effects).is_empty(), "nothing is read: {effects:?}");
    assert!(!closes_the_picker(&effects));
    assert!(
        asked(&effects)
            .iter()
            .all(|request| !matches!(request, Request::Send { .. })),
        "{effects:?}"
    );
}

#[test]
fn new_folder_asks_for_a_name_and_makes_the_folder_alone() {
    let rows = List::of(1);
    let mut focus = mac();
    focus.handle_on(Input::Point(0), &rows);
    let effects = run(&mut focus, CommandId::CreateFolder, &rows);
    let picker = opened(&effects);
    assert_eq!(picker.kind, PickerKind::NewFolder);
    assert_eq!(picker.title, pickers::NEW_FOLDER_TITLE);
    assert_eq!(picker.field, PickerField::Filter);
    assert_eq!(picker.placeholder, pickers::NEW_FOLDER_FIELD);
    assert!(picker.rows.is_empty());
    assert_eq!(focus.key_context(), KeyContext::Picker);
    answer(&mut focus, &effects, &rows, |stamp| Reply::Folders {
        stamp,
        answer: Ok(folders_read()),
    });

    let effects = focus.handle_on(
        Input::PickerTyped {
            text: "Travel".to_owned(),
        },
        &rows,
    );
    assert!(view(&effects).rows.is_empty(), "Travel is taken");
    let effects = focus.handle_on(
        Input::PickerTyped {
            text: "Receipts".to_owned(),
        },
        &rows,
    );
    let listed = view(&effects);
    assert_eq!(listed.rows.len(), 1);
    assert_eq!(listed.rows[0].name, pickers::create_folder("Receipts"));

    let effects = run(&mut focus, CommandId::PickerConfirm, &rows);
    assert!(
        asked(&effects).iter().any(|request| matches!(
            request,
            Request::CreateFolder { name, .. } if name == "Receipts"
        )),
        "{effects:?}"
    );
    let effects = made(
        &mut focus,
        &effects,
        &rows,
        InvocationOutcome::Completed,
        folder(9, "Receipts", MailboxRole::Regular),
    );
    assert!(closes_the_picker(&effects));
    assert!(
        asked(&effects)
            .iter()
            .all(|request| !matches!(request, Request::Send { .. } | Request::NoteMove(_))),
        "nothing moves: {effects:?}"
    );
    assert_eq!(focus.cursor(), Some(0));
}

#[test]
fn undoing_a_move_from_the_picker_puts_the_cursor_back_on_its_row() {
    let before = List::of(4);
    let mut focus = mac();
    focus.handle_on(Input::Point(1), &before);
    let effects = run(&mut focus, CommandId::Move, &before);
    let effects = answer(&mut focus, &effects, &before, |stamp| Reply::Folders {
        stamp,
        answer: Ok(folders_read()),
    });
    focus.handle_on(
        Input::PickerChoose(token(&view(&effects), "Travel")),
        &before,
    );
    let after = List {
        rows: before
            .rows
            .iter()
            .filter(|row| row.id != MessageId::new(101))
            .cloned()
            .collect(),
    };
    let _ = focus.landed(&after, false);
    let _ = run(&mut focus, CommandId::LastMessage, &after);
    let _ = focus.handle(Input::Event(Event::UndoPerformed {
        description: "Moved 1 thread, undone".into(),
    }));
    let cursor = shown(&focus.landed(&before, false))
        .into_iter()
        .rev()
        .find_map(|intent| match intent {
            Intent::Cursor { position, .. } => Some(position),
            _ => None,
        });
    assert_eq!(cursor, Some(1));
}

#[test]
fn move_offers_the_recent_folders_as_one_and_two() {
    let rows = List::of(1);
    let mut focus = mac();
    focus.handle_on(Input::Point(0), &rows);
    let effects = run(&mut focus, CommandId::Move, &rows);
    let effects = answer(&mut focus, &effects, &rows, |stamp| Reply::Folders {
        stamp,
        answer: Ok(FoldersRead {
            folders: vec![
                folder(1, "INBOX", MailboxRole::Inbox),
                folder(2, "Archive", MailboxRole::Archive),
                folder(3, "Travel", MailboxRole::Regular),
                folder(7, "Receipts", MailboxRole::Regular),
            ],
            conversations: Vec::new(),
            recent: vec![MailboxId::new(3), MailboxId::new(7)],
        }),
    });
    let listed = view(&effects);
    let drawn: Vec<(Option<&str>, &str, Option<&str>)> = listed
        .rows
        .iter()
        .map(|row| {
            (
                row.section.as_deref(),
                row.name.as_str(),
                row.key.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        drawn,
        [
            (Some(pickers::RECENT_HEADING), "Travel", Some("1")),
            (None, "Receipts", Some("2")),
            (Some(pickers::ALL_FOLDERS_HEADING), "Archive", None),
        ],
        "the inbox is where the mail is, and is no destination"
    );

    let effects = run(&mut focus, CommandId::PickerChoose2, &rows);
    assert_eq!(
        sent(&effects).0,
        Command::Move {
            target: MessageTarget::Selection,
            to: Some(MailboxId::new(7)),
        }
    );
    assert!(
        asked(&effects).contains(&Request::NoteMove(MailboxId::new(7))),
        "kept as a recent move"
    );
    assert!(closes_the_picker(&effects));
}

#[test]
fn a_move_just_made_is_recent_before_the_store_has_noted_it() {
    // The note that a folder was moved to is its own write; a person who
    // presses `m` again at once can be faster than it. The picker does not
    // wait on that race: this session's moves are recent already.
    let rows = List::of(2);
    let mut focus = mac();
    focus.handle_on(Input::Point(0), &rows);
    let folders = || {
        vec![
            folder(3, "Travel", MailboxRole::Regular),
            folder(7, "Receipts", MailboxRole::Regular),
        ]
    };
    let effects = run(&mut focus, CommandId::Move, &rows);
    let effects = answer(&mut focus, &effects, &rows, |stamp| Reply::Folders {
        stamp,
        answer: Ok(FoldersRead {
            folders: folders(),
            conversations: Vec::new(),
            recent: Vec::new(),
        }),
    });
    let _ = focus.handle_on(
        Input::PickerChoose(token(&view(&effects), "Receipts")),
        &rows,
    );

    let effects = run(&mut focus, CommandId::Move, &rows);
    let effects = answer(&mut focus, &effects, &rows, |stamp| Reply::Folders {
        stamp,
        answer: Ok(FoldersRead {
            folders: folders(),
            conversations: Vec::new(),
            recent: vec![MailboxId::new(3)],
        }),
    });
    let listed = view(&effects);
    let numbered: Vec<(&str, Option<&str>)> = listed
        .rows
        .iter()
        .filter(|row| row.key.is_some())
        .map(|row| (row.name.as_str(), row.key.as_deref()))
        .collect();
    assert_eq!(
        numbered,
        [("Receipts", Some("1")), ("Travel", Some("2"))],
        "the move just made first, then what the store remembers"
    );
}

#[test]
fn what_is_chosen_goes_where_the_picker_aimed_when_it_opened() {
    let rows = List::of(3);
    let mut focus = mac();
    focus.handle_on(Input::Point(0), &rows);
    let effects = run(&mut focus, CommandId::Move, &rows);
    let reply = |stamp| Reply::Folders {
        stamp,
        answer: Ok(FoldersRead {
            folders: vec![folder(7, "Receipts", MailboxRole::Regular)],
            conversations: Vec::new(),
            recent: Vec::new(),
        }),
    };
    let effects = answer(&mut focus, &effects, &rows, reply);
    focus.handle_on(Input::Point(2), &rows);
    let effects = focus.handle_on(
        Input::PickerChoose(token(&view(&effects), "Receipts")),
        &rows,
    );
    assert_eq!(
        sent(&effects).1,
        vec![MessageTarget::Threads(vec![ThreadId::new(500)])],
        "row 0, as when it opened"
    );
}

#[test]
fn an_answer_for_a_picker_since_closed_changes_nothing() {
    let rows = List::of(1);
    let mut focus = mac();
    focus.handle_on(Input::Point(0), &rows);
    let effects = run(&mut focus, CommandId::AddLabel, &rows);
    focus.handle_on(Input::SurfaceClosed(SurfaceKind::Picker), &rows);
    assert_eq!(focus.key_context(), KeyContext::List);
    let late = answer(&mut focus, &effects, &rows, |stamp| Reply::Labels {
        stamp,
        answer: Ok(labels_read()),
    });
    assert!(late.is_empty(), "{late:?}");
    assert!(
        focus.handle_on(Input::PickerToggle(1), &rows).is_empty(),
        "and its rows run nothing"
    );
}

#[test]
fn the_four_pickers_choose_nothing_with_0_or_5_to_9() {
    let rows = List::of(1);
    for opens in [
        CommandId::Snooze,
        CommandId::RemindIfNoReply,
        CommandId::AddLabel,
        CommandId::Move,
    ] {
        let mut focus = mac();
        focus.handle_on(Input::Point(0), &rows);
        run(&mut focus, opens, &rows);
        for key in [
            CommandId::PickerChoose0,
            CommandId::PickerChoose5,
            CommandId::PickerChoose6,
            CommandId::PickerChoose7,
            CommandId::PickerChoose8,
            CommandId::PickerChoose9,
        ] {
            assert!(focus.answers(key), "{opens:?}: {key:?} is the controller's");
            let effects = run(&mut focus, key, &rows);
            assert!(effects.is_empty(), "{opens:?}: {key:?} did {effects:?}");
            assert_eq!(
                focus.key_context(),
                KeyContext::Picker,
                "{opens:?}: {key:?}"
            );
        }
    }
}

#[test]
fn a_picker_with_nothing_to_aim_at_does_not_open() {
    let mut focus = mac();
    let empty = List::of(0);
    assert!(run(&mut focus, CommandId::Snooze, &empty).is_empty());
    assert_eq!(focus.key_context(), KeyContext::List);
}

#[test]
fn the_pickers_keys_are_the_controllers_even_with_no_picker_up() {
    let focus = mac();
    for command in [
        CommandId::PickerChoose1,
        CommandId::PickerChoose2,
        CommandId::PickerChoose3,
        CommandId::PickerChoose4,
        CommandId::PickerChoose0,
        CommandId::PickerChoose5,
        CommandId::PickerChoose9,
        CommandId::PickerTypeDate,
        CommandId::PickerToggle,
        CommandId::PickerConfirm,
    ] {
        assert!(focus.answers(command), "{command:?}");
    }
    let mut focus = mac();
    assert!(run(&mut focus, CommandId::PickerChoose1, &List::of(1)).is_empty());
}

#[test]
fn a_toast_stays_eight_seconds_unless_its_undo_lasts_longer() {
    assert_eq!(postio_ui::focus_target::TOAST_SECONDS, 8);
    let mut focus = mac();
    let effects = focus.handle(Input::Event(Event::ActionCompleted {
        description: "Archived 1 message".to_owned(),
        undoable: true,
    }));
    let Some(Intent::Toast { kind, .. }) = shown(&effects).into_iter().next() else {
        panic!("a toast: {effects:?}");
    };
    assert_eq!(kind.seconds(), 8);
    assert_eq!(ToastKind::Undone.seconds(), 8);
    assert_eq!(ToastKind::Notice.seconds(), 8);
    assert_eq!(
        ToastKind::Completed {
            undoable: true,
            seconds: Some(300),
        }
        .seconds(),
        300,
        "an answer's lasts as long as its Undo works"
    );
}

#[test]
fn a_queued_sends_own_undo_runs_first_until_a_new_toast_replaces_it() {
    let rows = List::of(1);
    let mut focus = mac();
    let draft = DraftId::new(9);
    let effects = focus.handle(Input::SendQueued { draft, at: None });
    assert_eq!(
        shown(&effects),
        vec![Intent::Toast {
            text: postio_ui::sending::QUEUED_TO_SEND.to_owned(),
            kind: ToastKind::Completed {
                undoable: true,
                seconds: None,
            },
        }]
    );
    let effects = run(&mut focus, CommandId::Undo, &rows);
    assert_eq!(
        asked(&effects),
        vec![Request::Post(Command::CancelSend { draft: Some(draft) })],
        "Undo takes the send back, not the stack's last action"
    );
    assert_eq!(
        asked(&run(&mut focus, CommandId::Undo, &rows)),
        vec![Request::Post(Command::Undo)],
        "once: the next Undo is the stack's"
    );

    let effects = focus.handle(Input::SendQueued {
        draft,
        at: Some(jiff::Timestamp::now()),
    });
    assert!(
        matches!(
            shown(&effects).as_slice(),
            [Intent::Toast { text, .. }] if text == postio_ui::sending::SEND_SCHEDULED
        ),
        "{effects:?}"
    );
    focus.handle(Input::Event(Event::ActionCompleted {
        description: "Archived 1 message".to_owned(),
        undoable: true,
    }));
    assert_eq!(
        asked(&run(&mut focus, CommandId::Undo, &rows)),
        vec![Request::Post(Command::Undo)],
        "the new toast replaced the old, and its Undo with it"
    );
}

#[test]
fn a_label_typed_before_the_labels_land_is_made_once_they_do() {
    let rows = List::of(1);
    let mut focus = mac();
    focus.handle_on(Input::Point(0), &rows);
    let opening = run(&mut focus, CommandId::AddLabel, &rows);
    focus.handle_on(
        Input::PickerTyped {
            text: "Receipts".to_owned(),
        },
        &rows,
    );
    let early = run(&mut focus, CommandId::PickerConfirm, &rows);
    assert!(asked(&early).is_empty(), "{early:?}");
    assert!(!closes_the_picker(&early), "it waits for the labels");
    let effects = answer(&mut focus, &opening, &rows, |stamp| Reply::Labels {
        stamp,
        answer: Ok(labels_read()),
    });
    assert!(
        asked(&effects).iter().any(|request| matches!(
            request,
            Request::CreateLabel { name, .. } if name == "Receipts"
        )),
        "made once the account is known: {effects:?}"
    );
    let effects = answer(&mut focus, &effects, &rows, |stamp| Reply::LabelCreated {
        stamp,
        answer: Ok(label(3, "Receipts")),
    });
    assert!(closes_the_picker(&effects), "and Return's close follows");
    assert_eq!(
        sent(&effects).0,
        Command::AddLabel {
            target: MessageTarget::Selection,
            label: Some(LabelId::new(3)),
            on: Some(true),
        }
    );
}

#[test]
fn a_name_typed_early_that_turns_out_to_exist_is_put_on_not_made() {
    let rows = List::of(1);
    let mut focus = mac();
    focus.handle_on(Input::Point(0), &rows);
    let opening = run(&mut focus, CommandId::AddLabel, &rows);
    focus.handle_on(
        Input::PickerTyped {
            text: "harbor".to_owned(),
        },
        &rows,
    );
    run(&mut focus, CommandId::PickerConfirm, &rows);
    let effects = answer(&mut focus, &opening, &rows, |stamp| Reply::Labels {
        stamp,
        answer: Ok(labels_read()),
    });
    assert!(
        !asked(&effects)
            .iter()
            .any(|request| matches!(request, Request::CreateLabel { .. })),
        "Harbor exists, in any case: {effects:?}"
    );
    assert_eq!(
        sent(&effects).0,
        Command::AddLabel {
            target: MessageTarget::Selection,
            label: Some(LabelId::new(2)),
            on: Some(true),
        }
    );
    assert!(closes_the_picker(&effects));
}

#[test]
fn a_reminder_for_the_draft_is_handed_back_and_sends_nothing() {
    let rows = List::of(1);
    let mut focus = mac();
    let effects = focus.open_draft_reminder("Plans");
    let view = opened(&effects);
    assert_eq!(view.kind, PickerKind::Remind);
    assert_eq!(view.target, "Plans");
    let effects = focus.handle_on(Input::PickerChoose(token(&view, "Tomorrow")), &rows);
    assert!(closes_the_picker(&effects), "{effects:?}");
    assert!(
        asked(&effects).is_empty(),
        "no mail was aimed at: {effects:?}"
    );
    assert!(
        shown(&effects).contains(&Intent::DraftReminder {
            at: local_at(2026, 9, 27, 9, 0).timestamp()
        }),
        "{effects:?}"
    );
}

fn filing_folders(travel: u32) -> FoldersRead {
    let mut travel_folder = folder(3, "Travel", MailboxRole::Regular);
    travel_folder.counts.total = travel;
    let mut receipts = folder(7, "Receipts", MailboxRole::Regular);
    receipts.counts.total = 5;
    FoldersRead {
        folders: vec![
            folder(1, "INBOX", MailboxRole::Inbox),
            folder(2, "Archive", MailboxRole::Archive),
            travel_folder,
            receipts,
        ],
        conversations: vec![(MailboxId::new(3), travel), (MailboxId::new(7), 5)],
        recent: Vec::new(),
    }
}

fn move_picker_on(focus: &mut FocusController, rows: &List, read: FoldersRead) -> PickerView {
    focus.handle_on(Input::Point(0), rows);
    let effects = run(focus, CommandId::Move, rows);
    let effects = answer(focus, &effects, rows, |stamp| Reply::Folders {
        stamp,
        answer: Ok(read),
    });
    view(&effects)
}

fn posted(effects: &[Effect]) -> Vec<Command> {
    asked(effects)
        .into_iter()
        .filter_map(|request| match request {
            Request::Post(command) => Some(command),
            _ => None,
        })
        .collect()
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

#[test]
fn f2_on_a_folder_row_opens_its_name_and_the_picker_stays_up_on_the_renamed_row() {
    let rows = List::of(1);
    let mut focus = mac();
    let listed = move_picker_on(&mut focus, &rows, filing_folders(0));
    let travel = token(&listed, "Travel");

    let effects = focus.handle_on(
        Input::PickerVerb {
            token: travel,
            verb: CommandId::RenameFolder,
        },
        &rows,
    );
    assert_eq!(
        shown(&effects),
        vec![Intent::RenamePickerRow {
            token: travel,
            name: "Travel".to_owned(),
        }]
    );

    let effects = focus.handle_on(
        Input::PickerRenameTo {
            token: travel,
            name: " Trips ".to_owned(),
        },
        &rows,
    );
    assert_eq!(
        posted(&effects),
        vec![Command::RenameFolder {
            mailbox: Some(MailboxId::new(3)),
            name: Some("Trips".to_owned()),
        }]
    );
    assert!(!closes_the_picker(&effects));

    let effects = focus.handle_on(
        Input::Event(Event::MailboxesChanged {
            account: AccountId::new(1),
        }),
        &rows,
    );
    let mut renamed = filing_folders(0);
    renamed.folders[2].name = "Trips".to_owned();
    let effects = answer(&mut focus, &effects, &rows, |stamp| Reply::Folders {
        stamp,
        answer: Ok(renamed),
    });
    let listed = view(&effects);
    assert_eq!(listed.current, Some(token(&listed, "Trips")), "{listed:?}");
}

#[test]
fn renaming_a_row_to_its_own_name_or_nothing_posts_nothing() {
    let rows = List::of(1);
    let mut focus = mac();
    let listed = move_picker_on(&mut focus, &rows, filing_folders(0));
    let travel = token(&listed, "Travel");
    for name in ["Travel", "  "] {
        let effects = focus.handle_on(
            Input::PickerRenameTo {
                token: travel,
                name: name.to_owned(),
            },
            &rows,
        );
        assert!(posted(&effects).is_empty(), "{name:?}: {effects:?}");
    }
}

#[test]
fn shift_f7_on_an_empty_folder_row_deletes_it() {
    let rows = List::of(1);
    let mut focus = mac();
    let listed = move_picker_on(&mut focus, &rows, filing_folders(0));
    let effects = focus.handle_on(
        Input::PickerVerb {
            token: token(&listed, "Travel"),
            verb: CommandId::DeleteFolder,
        },
        &rows,
    );
    assert_eq!(
        posted(&effects),
        vec![Command::DeleteFolder {
            mailbox: Some(MailboxId::new(3)),
        }]
    );
    assert!(!closes_the_picker(&effects));
}

#[test]
fn shift_f7_on_a_folder_with_mail_says_so_and_deletes_nothing() {
    let rows = List::of(1);
    let mut focus = mac();
    let listed = move_picker_on(&mut focus, &rows, filing_folders(0));
    let effects = focus.handle_on(
        Input::PickerVerb {
            token: token(&listed, "Receipts"),
            verb: CommandId::DeleteFolder,
        },
        &rows,
    );
    assert!(posted(&effects).is_empty(), "{effects:?}");
    assert_eq!(
        notice(&effects).as_deref(),
        Some(postio_ui::places::NOT_EMPTY)
    );
}

#[test]
fn the_archive_row_is_neither_renamed_nor_deleted() {
    let rows = List::of(1);
    let mut focus = mac();
    let listed = move_picker_on(&mut focus, &rows, filing_folders(0));
    let archive = token(&listed, "Archive");
    for verb in [CommandId::RenameFolder, CommandId::DeleteFolder] {
        let effects = focus.handle_on(
            Input::PickerVerb {
                token: archive,
                verb,
            },
            &rows,
        );
        assert!(posted(&effects).is_empty(), "{verb:?}: {effects:?}");
        assert_eq!(
            notice(&effects).as_deref(),
            Some(postio_ui::places::only_folders(verb)),
            "{verb:?}"
        );
    }
}
