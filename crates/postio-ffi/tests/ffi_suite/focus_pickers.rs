use postio_ffi::{
    PickerKindFfi, PickerViewFfi, Session, SessionOptions, SurfaceKindFfi, ToastKindFfi, UiEvent,
};
use postio_model::Message;
use postio_storage::repository::{DraftRepository, MessageRepository};
use postio_storage::test_support;
use std::time::Duration;

use crate::focus::{cursor_on_the_first_row, heard};

async fn picker(
    session: &Session,
    mut wanted: impl FnMut(&PickerViewFfi) -> bool,
) -> PickerViewFfi {
    let mut seen = None;
    // Record what was drawn and said, so a failure shows whether the picker never opened or lacked
    // the wanted rows (#2154).
    let mut drawn = Vec::new();
    let mut said = Vec::new();
    let held = session.focus_resident_row_at(0).is_some();
    assert!(
        heard(session, 10, |event| match event {
            UiEvent::FocusOpenPicker { view } | UiEvent::FocusPickerRows { view } => {
                if wanted(view) {
                    seen = Some(view.clone());
                    return true;
                }
                drawn.push(format!("{:?} with {} rows", view.kind, view.rows.len()));
                false
            }
            other => {
                let words = format!("{other:?}");
                said.push(words.chars().take(80).collect::<String>());
                false
            }
        })
        .await,
        "the picker wanted was never drawn; drawn instead: {drawn:?}; the first row \
         held as the wait began: {held}; said meanwhile: {said:?}"
    );
    seen.expect("seen")
}

async fn the_list_lets_go_of(session: &Session, subject: &str) -> bool {
    let gone = || {
        !session
            .focus_resident_row_at(0)
            .is_some_and(|row| row.subject == subject)
    };
    gone() || heard(session, 10, |_| gone()).await
}

async fn closes_the_picker(session: &Session) -> bool {
    heard(session, 5, |event| {
        matches!(
            event,
            UiEvent::FocusCloseSurface {
                kind: SurfaceKindFfi::Picker
            }
        )
    })
    .await
}

async fn toast(session: &Session) -> (String, ToastKindFfi, bool, Option<u32>) {
    let mut said = None;
    assert!(
        heard(session, 10, |event| match event {
            UiEvent::FocusToast {
                text,
                kind,
                undoable,
                seconds,
            } => {
                said = Some((text.clone(), *kind, *undoable, *seconds));
                true
            }
            _ => false,
        })
        .await,
        "no toast"
    );
    said.expect("said")
}

async fn an_inbox_and_receipts() -> std::sync::Arc<Session> {
    let database = test_support::memory().await;
    {
        let connection = database.connect().await.expect("a connection");
        let (account, inbox) = test_support::account_with_inbox(&connection).await;
        test_support::mailbox(&connection, &account, "Receipts").await;
        let threads = postio_storage::repository::ThreadRepository::new(&connection);
        for (age, subject) in ["Invoice", "Lunch"].into_iter().enumerate() {
            let at = jiff::Timestamp::now() - jiff::SignedDuration::from_mins(age as i64);
            let mut message = Message::new(account.id, inbox, at);
            message.subject = Some(subject.to_owned());
            message.date = Some(at);
            message.from = vec![postio_model::EmailAddress::new(
                Some("Ada"),
                "ada@example.com",
            )];
            let id = MessageRepository::new(&connection)
                .create(&mut message)
                .await
                .expect("a message");
            let mut thread = postio_model::Thread::new(account.id);
            thread.subject = message.subject.clone();
            threads.create(&mut thread).await.expect("a thread");
            threads.add_message(thread.id, id).await.expect("threaded");
        }
    }
    Session::open(SessionOptions::in_memory_with(database)).expect("a session")
}

#[tokio::test(flavor = "multi_thread")]
async fn move_lists_the_destinations_and_choosing_one_moves_the_mail() {
    let session = an_inbox_and_receipts().await;
    cursor_on_the_first_row(&session).await;

    session.invoke("move");
    let view = picker(&session, |view| !view.rows.is_empty()).await;
    assert_eq!(view.kind, PickerKindFfi::Move);
    let names: Vec<&str> = view.rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(names, ["Receipts"], "the inbox is where the mail is");
    assert_eq!(
        view.rows[0].section.as_deref(),
        Some(postio_ui::pickers::ALL_FOLDERS_HEADING)
    );
    session.focus_picker_choose(view.rows[0].token);
    assert!(closes_the_picker(&session).await);
    let (text, kind, undoable, seconds) = toast(&session).await;
    assert_eq!(kind, ToastKindFfi::Completed, "{text}");
    assert!(undoable, "{text}");
    assert_eq!(
        seconds,
        Some(postio_ui::focus_target::TOAST_SECONDS),
        "the controller says how long, not the Mac"
    );

    // Let the move reach the list first: a loaded runner re-reads it before the next key, and `m`
    // then aims at the wrong row (#2154).
    assert!(
        the_list_lets_go_of(&session, "Invoice").await,
        "the moved mail left the inbox's list"
    );
    session.invoke("move");
    let view = picker(&session, |view| {
        view.rows.first().is_some_and(|row| row.key.is_some())
    })
    .await;
    assert_eq!(view.rows[0].name, "Receipts");
    assert_eq!(view.rows[0].key.as_deref(), Some("1"));
    assert_eq!(
        view.rows[0].section.as_deref(),
        Some(postio_ui::pickers::RECENT_HEADING)
    );
    session.invoke("back");
    assert!(closes_the_picker(&session).await, "Esc closes it");
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_pickers_row_renames_its_folder_and_the_renamed_row_comes_back_current() {
    let session = an_inbox_and_receipts().await;
    cursor_on_the_first_row(&session).await;

    session.invoke("move");
    let view = picker(&session, |view| !view.rows.is_empty()).await;
    let token = view.rows[0].token;
    session.focus_picker_verb(token, "rename_folder".to_owned());
    assert!(
        heard(&session, 10, |event| matches!(
            event,
            UiEvent::FocusRenamePickerRow { token: said, name }
                if *said == token && name == "Receipts"
        ))
        .await,
        "the row becomes a field holding the name it has"
    );

    session.focus_picker_rename_to(token, "Receipts 2026".to_owned());
    let renamed = picker(&session, |view| {
        view.rows.iter().any(|row| row.name == "Receipts 2026")
    })
    .await;
    let current = renamed.current.expect("the row to highlight");
    assert_eq!(
        renamed
            .rows
            .iter()
            .find(|row| row.token == current)
            .map(|row| row.name.as_str()),
        Some("Receipts 2026"),
        "the renamed row is the one to highlight, however the rows moved: {:?}",
        renamed.rows
    );
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_queued_send_says_so_and_undo_takes_the_send_back() {
    let database = test_support::memory().await;
    {
        let connection = database.connect().await.expect("a connection");
        test_support::account_with_inbox(&connection).await;
    }
    let scratch = tempfile::tempdir().expect("a scratch directory");
    let blobs = postio_storage::BlobStore::open(scratch.path(), &test_support::blob_keys())
        .expect("a blob store");
    let session = Session::open(
        SessionOptions::in_memory_with(database.clone()).with_blobs_for_test(blobs, scratch),
    )
    .expect("a session");
    session.open_focus(postio_ffi::FocusScopeFfi::Inbox);

    let mut draft = session.new_draft().await.expect("a draft");
    draft.to = "bo@example.com".to_owned();
    draft.subject = "The gate".to_owned();
    assert_eq!(session.send_draft(draft).await, None, "queued");
    let (text, kind, undoable, seconds) = toast(&session).await;
    assert_eq!(text, postio_ui::sending::QUEUED_TO_SEND);
    assert_eq!(kind, ToastKindFfi::Completed);
    assert!(undoable);
    assert_eq!(seconds, Some(postio_ui::focus_target::TOAST_SECONDS));

    session.invoke("undo");
    let connection = database.connect().await.expect("a connection");
    let drafts = DraftRepository::new(&connection);
    let cancelled = tokio::time::timeout(
        postio_test_support::scaled(Duration::from_secs(10)),
        async {
            loop {
                let listed = drafts
                    .list_for_account(postio_model::ids::AccountId::new(1))
                    .await
                    .expect("the drafts");
                if listed
                    .iter()
                    .all(|draft| draft.state == postio_model::DraftState::Editing)
                {
                    return true;
                }
                if session.next_event().await.is_none() {
                    return false;
                }
            }
        },
    )
    .await
    .unwrap_or(false);
    assert!(cancelled, "Undo cancelled the send");
    session.shutdown();
}
