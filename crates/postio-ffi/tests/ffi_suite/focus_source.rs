use postio_ffi::{
    FocusScopeFfi, Session, SourceOverFfi, SourceTabFfi, SourceVerbFfi, SurfaceKindFfi, UiEvent,
};

use crate::focus::heard;

const SUBJECT: &str = "Signed: lock-keeper rota, April";

async fn on_the_signed_message() -> (std::sync::Arc<Session>, i64) {
    let session = Session::open_demo("signed".to_owned()).expect("the demo opens");
    session.open_focus(FocusScopeFfi::Inbox);
    let find = |session: &Session| {
        (0..12).find_map(|at| {
            session
                .focus_row_at(at)
                .filter(|row| row.subject == SUBJECT)
                .map(|row| row.id)
        })
    };
    if let Some(id) = find(&session) {
        return (session, id);
    }
    let mut found = None;
    assert!(
        heard(&session, 10, |_| {
            found = find(&session);
            found.is_some()
        })
        .await,
        "the signed message never landed"
    );
    (session, found.expect("the signed message landed"))
}

fn position_of(session: &Session, id: i64) -> u32 {
    (0..12)
        .find(|at| session.focus_row_at(*at).is_some_and(|row| row.id == id))
        .expect("on the list")
}

#[tokio::test(flavor = "multi_thread")]
async fn v_on_a_row_opens_the_source_over_the_list_and_the_keys_after_it_are_the_surfaces() {
    let (session, id) = on_the_signed_message().await;
    session.focus_point(position_of(&session, id));
    session.invoke("view_source");
    assert!(
        heard(&session, 10, |event| matches!(
            event,
            UiEvent::FocusOpenSource { message, over: SourceOverFfi::List } if *message == id
        ))
        .await,
        "V opens the Source surface"
    );

    session.invoke("source_tab_headers");
    assert!(
        heard(&session, 10, |event| matches!(
            event,
            UiEvent::FocusSource {
                verb: SourceVerbFfi::Tab {
                    tab: SourceTabFfi::Headers
                }
            }
        ))
        .await,
        "2 picks Headers"
    );
    session.invoke("back");
    assert!(
        heard(&session, 10, |event| matches!(
            event,
            UiEvent::FocusCloseSurface {
                kind: SurfaceKindFfi::Source
            }
        ))
        .await,
        "Esc closes it"
    );
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_surface_is_read_in_the_words_it_draws_and_the_bytes_stay_whole() {
    let (session, id) = on_the_signed_message().await;
    let view = session.focus_source_view(id).expect("the source view");

    assert_eq!(view.message, id);
    assert_eq!(view.title, format!("Source · {SUBJECT}"));
    assert_eq!(view.save_name, "Signed lock-keeper rota, April.eml");
    let titles: Vec<_> = view
        .tabs
        .iter()
        .map(|tab| tab.button.title.as_str())
        .collect();
    assert_eq!(titles, ["Verification", "Headers", "Raw"]);
    assert_eq!(
        view.tabs
            .iter()
            .map(|tab| tab.button.key.as_deref())
            .collect::<Vec<_>>(),
        [Some("1"), Some("2"), Some("3")]
    );
    assert_eq!(view.copy.title, "Copy all");
    assert_eq!(
        (view.close.command.as_str(), view.close.key.as_deref()),
        ("back", Some("Escape"))
    );
    assert_eq!(view.save.command, "save_source");
    assert_eq!(
        (
            view.import_key.title.as_str(),
            view.import_key.key.as_deref()
        ),
        ("Import key…", Some("i")),
        "a key with a button, for the mouse"
    );

    let signature = view
        .verification
        .iter()
        .find(|section| section.title == "Signature")
        .expect("a signature section");
    let accept = signature
        .lines
        .iter()
        .find_map(|line| line.action.as_ref())
        .expect("a way to accept the key");
    assert_eq!(accept.command, "accept_key");
    assert_eq!(accept.title, "Accept this key for ada@example.com");

    let raw = std::str::from_utf8(&view.raw.bytes).expect("text");
    assert!(raw.contains("Subject: Signed: lock-keeper rota, April"));
    assert!(view.raw.state_line.is_none());
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn save_writes_the_bytes_the_store_holds_and_says_what_it_saved() {
    let (session, id) = on_the_signed_message().await;
    let view = session.focus_source_view(id).expect("the source view");
    let dir = tempfile::tempdir().expect("a directory");
    let to = dir.path().join(&view.save_name);
    let said = session
        .focus_source_save(id, to.to_string_lossy().into_owned())
        .expect("saved");
    assert_eq!(said, format!("Saved {}", view.save_name));
    assert_eq!(std::fs::read(&to).expect("the file"), view.raw.bytes);
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_with_no_key_attached_says_to_ask_for_a_file_and_a_file_is_imported() {
    let (session, id) = on_the_signed_message().await;
    let attached = session.focus_source_import_attached(id).expect("an answer");
    assert!(attached.needs_file, "{attached:?}");

    let dir = tempfile::tempdir().expect("a directory");
    let file = dir.path().join("ada.asc");
    std::fs::write(
        &file,
        include_bytes!("../../../postio-model/tests/corpus/keys/ada-b.asc"),
    )
    .expect("a key file");
    let said = session
        .focus_source_import_file(file.to_string_lossy().into_owned())
        .expect("imported");
    assert!(said.starts_with("Imported 1 key for"), "{said}");
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_signed_message_wears_the_mark_that_opens_verification_and_an_ordinary_one_wears_none() {
    let (session, id) = on_the_signed_message().await;
    let mark = session
        .focus_message_view(id, 0, 12)
        .signed
        .expect("the mark");
    assert_eq!(mark.label, "Signed");
    assert_eq!(mark.accessible_name, "Signed. Open verification");
    assert_eq!(mark.command, "view_source");

    let other = (0..12)
        .find_map(|at| session.focus_row_at(at).filter(|row| row.id != id))
        .expect("another row")
        .id;
    assert!(session.focus_message_view(other, 1, 12).signed.is_none());
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn print_uses_the_message_under_the_cursor() {
    let (session, id) = on_the_signed_message().await;
    session.focus_point(position_of(&session, id));
    session.invoke("print");
    assert!(
        heard(&session, 10, |event| matches!(
            event,
            UiEvent::FocusPrint { message } if *message == id
        ))
        .await
    );
    session.shutdown();
}
