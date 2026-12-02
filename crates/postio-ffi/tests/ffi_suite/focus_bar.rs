use postio_ffi::{BarModeFfi, DropdownRowKindFfi, DropdownStateFfi, UiEvent};

use crate::focus::{cursor_on_the_first_row, heard, inbox_of};

#[tokio::test(flavor = "multi_thread")]
async fn slash_opens_the_bar_and_in_lists_the_folders_counted() {
    let session = inbox_of(&["First", "Second"]).await;
    cursor_on_the_first_row(&session).await;

    session.invoke("search");
    assert!(
        heard(&session, 5, |event| matches!(
            event,
            UiEvent::FocusOpenBar {
                mode: BarModeFfi::Search,
                text,
                select: None,
            } if text.is_empty()
        ))
        .await,
        "`/` opens the bar for search"
    );
    assert!(
        heard(&session, 10, |event| matches!(
            event,
            UiEvent::FocusPlacesChanged
        ))
        .await,
        "the places are read as it opens"
    );
    session.focus_bar_typed("in:In".to_owned());
    let mut folder = None;
    let mut operator = None;
    assert!(
        heard(&session, 10, |event| match event {
            UiEvent::FocusDropdown { view } if view.state == DropdownStateFfi::Operator => {
                operator = view.operator_prefix.clone();
                folder = view
                    .sections
                    .iter()
                    .flat_map(|section| &section.rows)
                    .find(|row| row.kind == DropdownRowKindFfi::Folder)
                    .cloned();
                folder.is_some()
            }
            _ => false,
        })
        .await,
        "the folders `in:` completes to"
    );
    let folder = folder.expect("seen");
    assert_eq!(folder.right.as_deref(), Some("2"), "{folder:?}");
    let said =
        |runs: &[postio_ffi::RunFfi]| runs.iter().map(|run| run.text.as_str()).collect::<String>();
    assert_eq!(
        (said(&folder.title), said(&folder.detail)),
        ("Inbox".to_owned(), "in:Inbox".to_owned()),
        "IMAP's INBOX reads Inbox here too"
    );
    assert_eq!(
        operator.as_deref(),
        Some("in:"),
        "drawn tertiary in the field"
    );
    let adds = folder.highlighted.expect("↩ adds, while highlighted");
    assert_eq!((adds.key.as_str(), adds.label.as_str()), ("Return", "adds"));
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_folders_popover_lists_the_places_and_opens_one() {
    let session = inbox_of(&["First"]).await;
    cursor_on_the_first_row(&session).await;

    session.invoke("go_to_folders");
    assert!(
        heard(&session, 5, |event| matches!(
            event,
            UiEvent::FocusOpenPlaces
        ))
        .await,
        "`g o` opens the popover"
    );
    // Filtered is a place only once today's count, a read of its own, has landed.
    let mut places = Vec::new();
    let wanted = ["Inbox", "Snoozed", "Filtered", "Flagged"];
    assert!(
        heard(&session, 10, |event| {
            if matches!(event, UiEvent::FocusPlacesChanged) {
                places = session.focus_places(String::new());
            }
            places.iter().map(|place| place.name.as_str()).eq(wanted)
        })
        .await,
        "and the places are read: {places:?}"
    );
    let flagged = |places: &[postio_ffi::PlaceEntryFfi]| {
        places
            .iter()
            .find(|place| place.name == "Flagged")
            .and_then(|place| place.count.clone())
    };
    let before = flagged(&places);
    session.focus_places_shown(true);
    session.invoke("flag");
    assert!(
        heard(&session, 10, |event| {
            if matches!(event, UiEvent::FocusPlacesChanged) {
                places = session.focus_places(String::new());
            }
            flagged(&places) != before
        })
        .await,
        "with the popover up, Flagged's count follows the mail: {places:?}"
    );
    session.focus_places_shown(false);
    let inbox = &places[0];
    assert_eq!(inbox.count.as_deref(), Some("1"), "conversations, counted");
    assert_eq!(inbox.section, "Mailboxes");
    assert_eq!(inbox.command.as_deref(), Some("go_to_inbox"), "its key's");
    assert!(inbox.footer.contains("in:Inbox"), "{}", inbox.footer);
    assert_eq!(
        session.focus_places("snoo".to_owned()).len(),
        1,
        "filtered as typed"
    );

    let snoozed = places
        .iter()
        .find(|place| place.name == "Snoozed")
        .expect("Snoozed");
    session.focus_open_place(snoozed.token);
    assert!(
        heard(&session, 5, |event| matches!(
            event,
            UiEvent::FocusPlace { name } if name == "Snoozed"
        ))
        .await,
        "the strip names the place"
    );
    assert!(
        heard(&session, 10, |event| matches!(
            event,
            UiEvent::FocusListChanged { total: 0 }
        ))
        .await,
        "and the list shows it"
    );
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_whose_sync_pass_failed_is_listed_with_its_reason() {
    let database = postio_storage::test_support::memory().await;
    let (account, inbox) = {
        let connection = database.connect().await.expect("a connection");
        postio_storage::test_support::account_with_inbox(&connection).await
    };
    let session = postio_ffi::Session::open(postio_ffi::SessionOptions::in_memory_with(database))
        .expect("a session");
    session.open_focus(postio_ffi::FocusScopeFfi::Inbox);
    session.emit_for_test(postio_core::Event::MailboxSyncChanged {
        account: account.id,
        mailbox: inbox,
        failure: Some("The server refused the folder: quota exceeded".to_owned()),
    });
    session.invoke("go_to_folders");
    let mut places = Vec::new();
    assert!(
        heard(&session, 10, |event| {
            if matches!(event, UiEvent::FocusPlacesChanged) {
                places = session.focus_places(String::new());
            }
            places
                .iter()
                .any(|place| place.name == "Inbox" && place.failure.is_some())
        })
        .await,
        "the places are read with the failure: {places:?}"
    );
    let inbox = places
        .iter()
        .find(|place| place.name == "Inbox")
        .expect("Inbox");
    assert_eq!(
        inbox.failure.as_deref(),
        Some("The server refused the folder: quota exceeded"),
        "the reason is the tooltip and the description"
    );
    assert_eq!(
        inbox.failure_label.as_deref(),
        Some("Inbox can't sync"),
        "what VoiceOver says"
    );
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folders_row_renames_it_and_an_empty_one_can_be_deleted() {
    let database = postio_storage::test_support::memory().await;
    {
        let connection = database.connect().await.expect("a connection");
        let (account, _) = postio_storage::test_support::account_with_inbox(&connection).await;
        postio_storage::test_support::mailbox(&connection, &account, "Receipts").await;
        postio_storage::test_support::mailbox(&connection, &account, "Old receipts").await;
    }
    let session = postio_ffi::Session::open(postio_ffi::SessionOptions::in_memory_with(database))
        .expect("a session");
    session.open_focus(postio_ffi::FocusScopeFfi::Inbox);
    session.invoke("go_to_folders");

    let mut places = Vec::new();
    assert!(
        heard(&session, 10, |event| {
            if matches!(event, UiEvent::FocusPlacesChanged) {
                places = session.focus_places(String::new());
            }
            places.iter().any(|place| place.name == "Receipts")
        })
        .await,
        "the folder is a place: {places:?}"
    );
    let receipts = places
        .iter()
        .find(|place| place.name == "Receipts")
        .expect("Receipts");
    assert_eq!(
        receipts.verbs,
        vec!["rename_folder".to_owned(), "delete_folder".to_owned()],
        "an empty folder of one's own takes both verbs"
    );
    let inbox = places
        .iter()
        .find(|place| place.name == "Inbox")
        .expect("Inbox");
    assert!(inbox.verbs.is_empty(), "a mailbox takes neither");

    let token = receipts.token;
    // As the popover does when it goes up, so a rename has the places read again.
    session.focus_places_shown(true);
    session.focus_place_verb(token, "rename_folder".to_owned());
    assert!(
        heard(&session, 5, |event| matches!(
            event,
            UiEvent::FocusRenameFolder { token: said, name }
                if *said == token && name == "Receipts"
        ))
        .await,
        "the row becomes a field holding the name it has"
    );

    session.focus_rename_folder_to(token, "Receipts 2026".to_owned());
    let mut renamed = Vec::new();
    assert!(
        heard(&session, 10, |event| {
            if matches!(event, UiEvent::FocusPlacesChanged) {
                renamed = session.focus_places(String::new());
            }
            renamed.iter().any(|place| place.name == "Receipts 2026")
        })
        .await,
        "and the places are read again under the new name: {renamed:?}"
    );

    // Not the one just renamed: deleting under a rename still on its way out is refused.
    let token_of = |places: &[postio_ffi::PlaceEntryFfi]| {
        places
            .iter()
            .find(|place| place.name == "Old receipts")
            .map(|place| place.token)
    };
    let mut asked = token_of(&renamed).expect("Old receipts");
    session.focus_place_verb(asked, "delete_folder".to_owned());
    let mut left = Vec::new();
    let mut said = Vec::new();
    assert!(
        heard(&session, 10, |event| {
            if matches!(event, UiEvent::FocusPlacesChanged) {
                left = session.focus_places(String::new());
                if let Some(token) = token_of(&left).filter(|token| *token != asked) {
                    asked = token;
                    session.focus_place_verb(token, "delete_folder".to_owned());
                }
            }
            if let UiEvent::FocusToast { text, .. } = event {
                said.push(text.clone());
            }
            !left.is_empty() && !left.iter().any(|place| place.name == "Old receipts")
        })
        .await,
        "deleting the empty folder takes it out of the places: {left:?}, said {said:?}"
    );
    session.shutdown();
}
