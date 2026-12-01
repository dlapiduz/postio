use crate::search_support::{asks, shown};
use postio_config::paths::Platform;
use postio_core::CommandId;
use postio_focus::{
    BarMode, Effect, FocusController, Input, Intent, Opened, PlacesRead, Policy, Reply, Request,
    RowFacts, Rows,
};
use postio_model::{
    AccountId, FocusScope, Label, LabelId, LastPlace, ListScope, Mailbox, MailboxId, MailboxRole,
    MessageId, Resumed, ThreadId,
};

const INBOX: ListScope = ListScope::Focus(FocusScope::Inbox);
const RECEIPTS: MailboxId = MailboxId::new(7);
const TRAVEL: LabelId = LabelId::new(3);

struct List(u32);

impl Rows for List {
    fn len(&self) -> u32 {
        self.0
    }

    fn facts(&self, position: u32) -> Option<RowFacts> {
        (position < self.0).then(|| RowFacts {
            id: MessageId::new(100 + i64::from(position)),
            digest: false,
            threads: vec![ThreadId::new(500 + i64::from(position))],
            writes: false,
        })
    }

    fn position_of(&self, message: MessageId) -> Option<u32> {
        let at = u32::try_from(message.get() - 100).ok()?;
        (at < self.0).then_some(at)
    }
}

fn mac() -> FocusController {
    FocusController::new(Policy::for_platform(Platform::Apple))
}

fn asked(effects: &[Effect]) -> Vec<Request> {
    asks(effects)
        .into_iter()
        .map(|(_, request)| request)
        .collect()
}

fn remembered(effects: &[Effect]) -> Vec<LastPlace> {
    asked(effects)
        .into_iter()
        .filter_map(|request| match request {
            Request::RememberPlace(place) => Some(place),
            _ => None,
        })
        .collect()
}

fn opened_scopes(effects: &[Effect]) -> Vec<ListScope> {
    asked(effects)
        .into_iter()
        .filter_map(|request| match request {
            Request::OpenScope { scope, .. } => Some(scope),
            _ => None,
        })
        .collect()
}

fn bar_text(effects: &[Effect]) -> Option<String> {
    shown(effects).into_iter().find_map(|intent| match intent {
        Intent::OpenBar {
            mode: BarMode::Search,
            text,
            ..
        } => Some(text),
        _ => None,
    })
}

fn saved_searches(focus: &mut FocusController) {
    let _ = focus.handle(Input::SavedSearches(vec![
        postio_ui::saved_search::SavedSearch {
            key: "budget".to_owned(),
            name: "Budget".to_owned(),
            query: "subject:budget".to_owned(),
            notify: false,
        },
        postio_ui::saved_search::SavedSearch {
            key: "ada".to_owned(),
            name: "Ada".to_owned(),
            query: "from:ada".to_owned(),
            notify: false,
        },
    ]));
}

/// Starts the controller with nothing remembered and lands Focus's inbox, as a window does.
fn started(focus: &mut FocusController) {
    let resume = focus.resume();
    let (ticket, request) = asks(&resume)[0].clone();
    assert_eq!(request, Request::LastPlace);
    let effects = focus.handle(Input::Reply(ticket, Reply::LastPlace(None)));
    let (ticket, _) = asks(&effects)
        .into_iter()
        .find(|(_, request)| matches!(request, Request::OpenScope { .. }))
        .expect("a start opens a list");
    let _ = focus.handle(Input::Reply(
        ticket,
        Reply::Opened(Opened {
            scope: INBOX,
            accounts: vec![AccountId::new(1)],
            folders: vec![(MailboxId::new(1), true), (RECEIPTS, false)],
            total: Ok(3),
            surfaced: Some(Ok(Vec::new())),
        }),
    ));
}

fn resumed(answer: Option<Resumed>) -> (FocusController, Vec<Effect>) {
    let mut focus = mac();
    saved_searches(&mut focus);
    let resume = focus.resume();
    assert_eq!(
        asked(&resume),
        vec![Request::LastPlace],
        "a start reads the last place before opening any list"
    );
    let (ticket, _) = asks(&resume)[0].clone();
    let effects = focus.handle_on(Input::Reply(ticket, Reply::LastPlace(answer)), &List(3));
    (focus, effects)
}

fn places() -> PlacesRead {
    let mailbox = |id: i64, name: &str, role: MailboxRole| {
        let mut mailbox = Mailbox::new(AccountId::new(1), name, None);
        mailbox.id = MailboxId::new(id);
        mailbox.role = role;
        mailbox
    };
    let mailboxes = [
        mailbox(1, "INBOX", MailboxRole::Inbox),
        mailbox(7, "Receipts", MailboxRole::Regular),
    ];
    let mut travel = Label::new(AccountId::new(1), "Travel");
    travel.id = TRAVEL;
    let mut entries: Vec<_> = mailboxes
        .iter()
        .map(postio_ui::places::mailbox_entry)
        .collect();
    entries.push(postio_ui::places::label_entry(&travel, None));
    PlacesRead {
        entries,
        places: mailboxes
            .iter()
            .map(postio_ui::places::mailbox_place)
            .collect(),
        folders: mailboxes
            .iter()
            .map(|mailbox| (mailbox.id, postio_ui::places::place_name(mailbox)))
            .collect(),
        owners: Vec::new(),
        contacts: Vec::new(),
        messages: 3,
    }
}

fn open_place(focus: &mut FocusController, name: &str) -> Vec<Effect> {
    let rows = List(3);
    let effects = focus.handle_on(Input::Command(CommandId::GoToFolders), &rows);
    let (ticket, _) = asks(&effects)
        .into_iter()
        .find(|(_, request)| *request == Request::Places)
        .expect("the places are read");
    let _ = focus.handle_on(Input::Reply(ticket, Reply::Places(Ok(places()))), &rows);
    let token = focus.places(name)[0].0;
    focus.handle_on(Input::OpenPlace(token), &rows)
}

#[test]
fn going_to_a_folder_remembers_it_once() {
    let mut focus = mac();
    started(&mut focus);
    let effects = open_place(&mut focus, "Receipts");
    assert_eq!(
        remembered(&effects),
        vec![LastPlace::Scope(ListScope::Mailbox(RECEIPTS))]
    );
    let effects = focus.handle_on(Input::Command(CommandId::GoToFlagged), &List(3));
    assert_eq!(
        remembered(&effects),
        vec![LastPlace::Scope(ListScope::Focus(FocusScope::Flagged))]
    );
    let effects = focus.handle_on(Input::Command(CommandId::GoToFlagged), &List(3));
    assert_eq!(remembered(&effects), Vec::new(), "nothing changed");
}

#[test]
fn going_to_a_label_or_a_saved_search_remembers_it_by_id() {
    let mut focus = mac();
    saved_searches(&mut focus);
    started(&mut focus);
    let effects = open_place(&mut focus, "Travel");
    assert_eq!(remembered(&effects), vec![LastPlace::Label(TRAVEL)]);
    let effects = focus.handle_on(Input::Command(CommandId::SavedSearch2), &List(3));
    assert_eq!(
        remembered(&effects),
        vec![LastPlace::SavedSearch("ada".to_owned())]
    );
}

#[test]
fn a_hand_typed_search_is_not_a_place() {
    let mut focus = mac();
    started(&mut focus);
    let effects = focus.handle_on(Input::Command(CommandId::Search), &List(3));
    assert_eq!(remembered(&effects), Vec::new());
}

#[test]
fn a_start_with_nothing_remembered_opens_focus_s_inbox() {
    let (_, effects) = resumed(None);
    assert_eq!(opened_scopes(&effects), vec![INBOX]);
    assert_eq!(remembered(&effects), Vec::new(), "the start saves nothing");
}

#[test]
fn a_start_opens_the_folder_left_at_quit() {
    let (_, effects) = resumed(Some(Resumed::Scope {
        scope: ListScope::Mailbox(RECEIPTS),
        name: "Receipts".to_owned(),
    }));
    assert_eq!(opened_scopes(&effects), vec![ListScope::Mailbox(RECEIPTS)]);
    assert!(
        shown(&effects).contains(&Intent::Place {
            name: "Receipts".to_owned()
        }),
        "the window names it: {effects:?}"
    );
    assert_eq!(
        remembered(&effects),
        Vec::new(),
        "it is already the one kept"
    );
}

#[test]
fn a_start_opens_another_account_s_outbox() {
    let outbox = ListScope::Outbox(AccountId::new(2));
    let (_, effects) = resumed(Some(Resumed::Scope {
        scope: outbox,
        name: "Outbox".to_owned(),
    }));
    assert_eq!(opened_scopes(&effects), vec![outbox]);
}

#[test]
fn a_start_in_a_label_searches_it_over_the_inbox() {
    let (_, effects) = resumed(Some(Resumed::Label {
        id: TRAVEL,
        name: "Travel".to_owned(),
    }));
    assert_eq!(opened_scopes(&effects), vec![INBOX]);
    assert_eq!(bar_text(&effects).as_deref(), Some("label:\"Travel\""));
    assert_eq!(remembered(&effects), Vec::new());
}

#[test]
fn a_start_in_a_saved_search_runs_it() {
    let (_, effects) = resumed(Some(Resumed::SavedSearch("ada".to_owned())));
    assert_eq!(opened_scopes(&effects), vec![INBOX]);
    assert_eq!(bar_text(&effects).as_deref(), Some("from:ada"));
}

#[test]
fn a_saved_search_that_is_gone_falls_back_to_the_inbox() {
    let (_, effects) = resumed(Some(Resumed::SavedSearch("removed".to_owned())));
    assert_eq!(opened_scopes(&effects), vec![INBOX]);
    assert_eq!(bar_text(&effects), None);
    assert!(
        !shown(&effects)
            .iter()
            .any(|intent| matches!(intent, Intent::Toast { .. })),
        "falls back without a word: {effects:?}"
    );
}

#[test]
fn a_list_a_frontend_opens_is_remembered_too() {
    let mut focus = mac();
    started(&mut focus);
    let effects = focus.open(ListScope::Mailbox(RECEIPTS));
    assert_eq!(
        remembered(&effects),
        vec![LastPlace::Scope(ListScope::Mailbox(RECEIPTS))]
    );
    let effects = focus.open(ListScope::Focus(FocusScope::HasAction));
    assert_eq!(remembered(&effects), Vec::new(), "a filter is not a place");
}
