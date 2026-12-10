use postio_ffi::{FocusRowFfi, Session, UiEvent};

use crate::focus::heard;

const SUBJECT: &str = "Intro: Harbor data vendor";

async fn the_cold_introduction() -> (std::sync::Arc<Session>, u32, FocusRowFfi) {
    let session = tokio::task::spawn_blocking(|| Session::open_demo("watched".to_owned()))
        .await
        .expect("opened")
        .expect("the watched demo");
    session.open_focus(postio_ffi::FocusScopeFfi::Inbox);
    let find = |session: &Session| {
        (0..session.focus_row_count())
            .filter_map(|position| Some((position, session.focus_row_at(position)?)))
            .find(|(_, row)| row.subject == SUBJECT)
    };
    if let Some((position, row)) = find(&session) {
        return (session, position, row);
    }
    let mut found = None;
    assert!(
        heard(&session, 20, |_| {
            found = find(&session);
            found.is_some()
        })
        .await,
        "the introduction never landed"
    );
    let (position, row) = found.expect("the introduction landed");
    (session, position, row)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_long_message_s_row_reads_its_gist_where_the_snippet_was() {
    let (session, _, row) = the_cold_introduction().await;
    assert_eq!(row.preview.as_deref(), Some(postio_demo::WATCHED_GIST));
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_flagged_message_says_what_it_asks_and_the_key_dismisses_it_for_good() {
    let (session, position, row) = the_cold_introduction().await;
    let warning = session
        .focus_message_view(row.id, position, 1)
        .warning
        .expect("the message was warned about");
    assert_eq!(
        warning.text,
        format!("\u{201c}{}\u{201d} Be careful.", postio_demo::WATCHED_ASKED)
    );
    assert_eq!(
        (warning.action.as_str(), warning.key.as_deref()),
        ("Dismiss warning", Some("_"))
    );
    let unwarned = (0..session.focus_row_count())
        .filter_map(|position| session.focus_row_at(position))
        .find(|other| other.subject != SUBJECT)
        .expect("another row");
    assert_eq!(
        session.focus_message_view(unwarned.id, 0, 1).warning,
        None,
        "most mail carries no line"
    );

    session.invoke("dismiss_warning");
    assert!(
        !heard(&session, 1, |event| matches!(
            event,
            UiEvent::FocusWarningDismissed { .. }
        ))
        .await,
        "with no message open the key dismisses nothing"
    );

    session.focus_activate(position);
    session.focus_surface_opened(postio_ffi::SurfaceKindFfi::Message);
    session.invoke("dismiss_warning");
    assert!(
        heard(&session, 10, |event| matches!(
            event,
            UiEvent::FocusWarningDismissed { message } if *message == row.id
        ))
        .await,
        "the line is taken down at once"
    );
    session.settle_focus_for_test().await;
    assert!(
        session
            .focus_message_view(row.id, position, 1)
            .warning
            .is_none(),
        "the dismissal was never kept"
    );
    session.shutdown();
}
