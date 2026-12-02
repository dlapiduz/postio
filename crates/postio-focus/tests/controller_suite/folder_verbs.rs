use crate::search_support::{List, asked, asks, mac, run, shown};
use postio_core::{Command, CommandId, Event};
use postio_focus::{Effect, FocusController, Input, Intent, PlacesRead, Reply, Request, ToastKind};
use postio_model::{AccountId, FocusScope, ListScope, MailboxId, MailboxRole};
use postio_ui::places::{self, Entry};

const RECEIPTS: MailboxId = MailboxId::new(7);

fn read() -> PlacesRead {
    let mailbox = |id: i64, name: &str, role: MailboxRole, total: u32| {
        let mut mailbox = postio_model::Mailbox::new(AccountId::new(1), name, None);
        mailbox.id = MailboxId::new(id);
        mailbox.role = role;
        mailbox.counts.total = total;
        mailbox
    };
    let mailboxes = [
        mailbox(1, "INBOX", MailboxRole::Inbox, 12),
        mailbox(2, "Sent", MailboxRole::Sent, 0),
        mailbox(7, "Receipts", MailboxRole::Regular, 0),
        mailbox(8, "Travel", MailboxRole::Regular, 3),
    ];
    let mut entries: Vec<Entry> = mailboxes.iter().map(places::mailbox_entry).collect();
    entries.extend(places::view_entries());
    PlacesRead {
        entries,
        places: mailboxes.iter().map(places::mailbox_place).collect(),
        folders: mailboxes
            .iter()
            .map(|mailbox| (mailbox.id, places::place_name(mailbox)))
            .collect(),
        ..PlacesRead::default()
    }
}

fn with_places(rows: &List) -> FocusController {
    with_places_asked(rows).0
}

fn with_places_asked(rows: &List) -> (FocusController, postio_focus::Ticket) {
    let mut focus = mac();
    let effects = run(&mut focus, CommandId::GoToFolders, rows);
    let (ticket, _) = asks(&effects)
        .into_iter()
        .find(|(_, request)| *request == Request::Places)
        .expect("the places are read");
    focus.handle_on(Input::Reply(ticket, Reply::Places(Ok(read()))), rows);
    (focus, ticket)
}

fn token(focus: &FocusController, name: &str) -> u64 {
    focus
        .places("")
        .into_iter()
        .find(|(_, entry)| entry.name == name)
        .unwrap_or_else(|| panic!("no place {name}"))
        .0
}

fn verb(focus: &mut FocusController, verb: CommandId, name: &str, rows: &List) -> Vec<Effect> {
    let token = token(focus, name);
    focus.handle_on(Input::PlaceVerb { token, verb }, rows)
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
fn f2_on_a_folder_opens_its_name_and_return_renames_it() {
    let rows = List::of(1);
    let mut focus = with_places(&rows);
    let receipts = token(&focus, "Receipts");

    let effects = verb(&mut focus, CommandId::RenameFolder, "Receipts", &rows);
    assert_eq!(
        shown(&effects),
        vec![Intent::RenameFolder {
            token: receipts,
            name: "Receipts".to_owned()
        }]
    );
    assert!(
        asked(&effects).is_empty(),
        "nothing changes yet: {effects:?}"
    );

    for kept in ["Receipts", "  ", ""] {
        let effects = focus.handle_on(
            Input::RenameFolderTo {
                token: receipts,
                name: kept.to_owned(),
            },
            &rows,
        );
        assert!(asked(&effects).is_empty(), "{kept:?} keeps it: {effects:?}");
    }
    let effects = focus.handle_on(
        Input::RenameFolderTo {
            token: receipts,
            name: " Invoices ".to_owned(),
        },
        &rows,
    );
    assert_eq!(
        asked(&effects),
        vec![Request::Post(Command::RenameFolder {
            mailbox: Some(RECEIPTS),
            name: Some("Invoices".to_owned()),
        })]
    );
}

#[test]
fn shift_f7_deletes_an_empty_folder() {
    let rows = List::of(1);
    let mut focus = with_places(&rows);
    let effects = verb(&mut focus, CommandId::DeleteFolder, "Receipts", &rows);
    assert_eq!(
        asked(&effects),
        vec![Request::Post(Command::DeleteFolder {
            mailbox: Some(RECEIPTS)
        })]
    );
}

#[test]
fn a_folder_with_mail_is_kept_and_says_why() {
    let rows = List::of(1);
    let mut focus = with_places(&rows);
    let effects = verb(&mut focus, CommandId::DeleteFolder, "Travel", &rows);
    assert!(asked(&effects).is_empty(), "{effects:?}");
    assert_eq!(notice(&effects).as_deref(), Some(places::NOT_EMPTY));
}

#[test]
fn a_mailbox_or_a_view_is_no_folder_to_rename_or_delete() {
    let rows = List::of(1);
    let mut focus = with_places(&rows);
    for name in ["Sent", "Inbox", "Flagged"] {
        for command in [CommandId::RenameFolder, CommandId::DeleteFolder] {
            let effects = verb(&mut focus, command, name, &rows);
            assert!(asked(&effects).is_empty(), "{name}: {effects:?}");
            assert!(
                !shown(&effects)
                    .iter()
                    .any(|intent| matches!(intent, Intent::RenameFolder { .. })),
                "{name}: {effects:?}"
            );
            assert_eq!(
                notice(&effects).as_deref(),
                Some(places::only_folders(command)),
                "{name}"
            );
        }
    }
}

#[test]
fn on_the_list_the_verbs_take_the_folder_in_view() {
    let rows = List::of(1);
    let mut focus = with_places(&rows);
    let receipts = token(&focus, "Receipts");
    focus.handle_on(Input::OpenPlace(receipts), &rows);
    focus.handle(Input::PlacesShown(false));

    let effects = run(&mut focus, CommandId::RenameFolder, &rows);
    let intents = shown(&effects);
    assert!(intents.contains(&Intent::OpenPlaces), "{effects:?}");
    assert_eq!(
        intents.last(),
        Some(&Intent::RenameFolder {
            token: receipts,
            name: "Receipts".to_owned()
        })
    );

    let effects = run(&mut focus, CommandId::DeleteFolder, &rows);
    assert_eq!(
        asked(&effects),
        vec![Request::Post(Command::DeleteFolder {
            mailbox: Some(RECEIPTS)
        })]
    );
    let effects = focus.handle(Input::Event(Event::ActionCompleted {
        description: "Deleted a folder".to_owned(),
        undoable: true,
    }));
    assert!(
        asked(&effects).iter().any(|request| matches!(
            request,
            Request::OpenScope {
                scope: ListScope::Focus(FocusScope::Inbox),
                ..
            }
        )),
        "the folder that went leaves the list for the inbox: {effects:?}"
    );
}

#[test]
fn on_the_inbox_the_verbs_say_there_is_no_folder() {
    let rows = List::of(1);
    let mut focus = with_places(&rows);
    focus.handle(Input::PlacesShown(false));
    for command in [CommandId::RenameFolder, CommandId::DeleteFolder] {
        let effects = run(&mut focus, command, &rows);
        assert!(asked(&effects).is_empty(), "{effects:?}");
        assert_eq!(
            notice(&effects).as_deref(),
            Some(places::only_folders(command))
        );
    }
}

#[test]
fn a_renamed_folder_in_view_takes_its_new_name() {
    let rows = List::of(1);
    let mut focus = with_places(&rows);
    focus.handle_on(Input::OpenPlace(token(&focus, "Receipts")), &rows);
    focus.handle(Input::PlacesShown(true));
    let effects = focus.handle(Input::Event(Event::MailboxesChanged {
        account: AccountId::new(1),
    }));
    let (ticket, _) = asks(&effects)
        .into_iter()
        .find(|(_, request)| *request == Request::Places)
        .expect("a folder change reads the places again");
    let mut renamed = read();
    for entry in &mut renamed.entries {
        if entry.name == "Receipts" {
            entry.name = "Invoices".to_owned();
        }
    }
    let effects = focus.handle(Input::Reply(ticket, Reply::Places(Ok(renamed))));
    assert!(
        shown(&effects).contains(&Intent::Place {
            name: "Invoices".to_owned()
        }),
        "{effects:?}"
    );
}

#[test]
fn undo_takes_a_folder_verb_back() {
    let rows = List::of(1);
    let mut focus = with_places(&rows);
    verb(&mut focus, CommandId::DeleteFolder, "Receipts", &rows);
    let effects = focus.handle(Input::Event(Event::ActionCompleted {
        description: "Deleted a folder".to_owned(),
        undoable: true,
    }));
    assert!(
        shown(&effects).contains(&Intent::Toast {
            text: "Deleted a folder".to_owned(),
            kind: ToastKind::Completed {
                undoable: true,
                seconds: None
            }
        }),
        "{effects:?}"
    );
    let effects = run(&mut focus, CommandId::Undo, &rows);
    assert_eq!(asked(&effects), vec![Request::Post(Command::Undo)]);
}

fn read_again(
    focus: &mut FocusController,
    ticket: postio_focus::Ticket,
    rows: &List,
    again: PlacesRead,
) {
    focus.handle_on(Input::Reply(ticket, Reply::Places(Ok(again))), rows);
}

fn without_receipts() -> PlacesRead {
    let mut again = read();
    again.entries.retain(|entry| entry.name != "Receipts");
    again.folders.retain(|(id, _)| *id != RECEIPTS);
    again
}

#[test]
fn a_verb_on_a_token_a_reread_replaced_acts_on_the_same_folder() {
    let rows = List::of(1);
    let (mut focus, ticket) = with_places_asked(&rows);
    let stale = token(&focus, "Receipts");
    read_again(&mut focus, ticket, &rows, read());
    assert_ne!(
        stale,
        token(&focus, "Receipts"),
        "the read moved the tokens on"
    );

    let effects = focus.handle_on(
        Input::PlaceVerb {
            token: stale,
            verb: CommandId::DeleteFolder,
        },
        &rows,
    );
    assert_eq!(
        asked(&effects),
        vec![Request::Post(Command::DeleteFolder {
            mailbox: Some(RECEIPTS)
        })],
        "a click is never lost to a read that landed first: {effects:?}"
    );

    let effects = focus.handle_on(
        Input::PlaceVerb {
            token: stale,
            verb: CommandId::RenameFolder,
        },
        &rows,
    );
    assert_eq!(
        shown(&effects),
        vec![Intent::RenameFolder {
            token: token(&focus, "Receipts"),
            name: "Receipts".to_owned()
        }],
        "the field answers to the token the new list holds"
    );
}

#[test]
fn a_rename_on_a_replaced_token_renames_the_same_folder() {
    let rows = List::of(1);
    let (mut focus, ticket) = with_places_asked(&rows);
    let stale = token(&focus, "Receipts");
    read_again(&mut focus, ticket, &rows, read());
    let effects = focus.handle_on(
        Input::RenameFolderTo {
            token: stale,
            name: "Invoices".to_owned(),
        },
        &rows,
    );
    assert_eq!(
        asked(&effects),
        vec![Request::Post(Command::RenameFolder {
            mailbox: Some(RECEIPTS),
            name: Some("Invoices".to_owned()),
        })]
    );
}

#[test]
fn a_verb_on_a_folder_the_reread_dropped_says_it_is_gone() {
    let rows = List::of(1);
    let (mut focus, ticket) = with_places_asked(&rows);
    let stale = token(&focus, "Receipts");
    read_again(&mut focus, ticket, &rows, without_receipts());
    for verb in [CommandId::DeleteFolder, CommandId::RenameFolder] {
        let effects = focus.handle_on(Input::PlaceVerb { token: stale, verb }, &rows);
        assert!(asked(&effects).is_empty(), "{effects:?}");
        assert_eq!(notice(&effects).as_deref(), Some(places::GONE), "{verb:?}");
    }
    let effects = focus.handle_on(
        Input::RenameFolderTo {
            token: stale,
            name: "Invoices".to_owned(),
        },
        &rows,
    );
    assert_eq!(notice(&effects).as_deref(), Some(places::GONE));
}
