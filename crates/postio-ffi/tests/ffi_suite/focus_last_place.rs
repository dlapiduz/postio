use postio_ffi::{FocusScopeFfi, Session, SessionOptions, UiEvent};
use postio_model::{FocusScope, ListScope, Resumed};
use postio_storage::test_support;

use crate::focus::heard;

async fn kept(database: &postio_storage::Store, want: &Resumed) -> bool {
    for _ in 0..200 {
        let place = postio_session::last_place::last_place(database)
            .await
            .expect("the last place");
        if place.as_ref() == Some(want) {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    false
}

#[tokio::test(flavor = "multi_thread")]
async fn flagged_at_quit_opens_flagged_at_the_next_start() {
    let database = test_support::memory().await;
    let before =
        Session::open(SessionOptions::in_memory_with(database.clone())).expect("a session");
    before.open_focus(FocusScopeFfi::Inbox);
    let s = before.clone();
    tokio::task::spawn_blocking(move || s.invoke("go_to_flagged"))
        .await
        .expect("go_to_flagged");
    assert!(
        kept(
            &database,
            &Resumed::Scope {
                scope: ListScope::Focus(FocusScope::Flagged),
                name: "Flagged".to_owned()
            }
        )
        .await,
        "going to Flagged is remembered"
    );
    before.shutdown();

    let after = Session::open(SessionOptions::in_memory_with(database.clone())).expect("a session");
    after.resume_focus();
    assert!(
        heard(&after, 20, |event| matches!(
            event,
            UiEvent::FocusPlace { name } if name == "Flagged"
        ))
        .await,
        "the next start opens Flagged"
    );
    after.shutdown();
}
