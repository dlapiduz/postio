use postio_ffi::{Session, SessionOptions, UiEvent};

use crate::focus::heard;

#[tokio::test(flavor = "multi_thread")]
async fn g_r_lists_the_rules_and_return_opens_one_in_its_sheet() {
    let session = Session::open(SessionOptions::in_memory().with_config_for_test(
        "[[focus.digests]]\nname = \"Newsletters\"\nmatch = [\"from:news@ledger.example\"]\n\
         cadence = \"daily\"\nat = \"09:00\"\n",
    ))
    .expect("a session");
    let s = session.clone();
    tokio::task::spawn_blocking(move || s.invoke("go_to_digest_rules"))
        .await
        .expect("invoked");
    let mut drawn = None;
    assert!(
        heard(&session, 10, |event| match event {
            UiEvent::FocusRulesList { view: Some(view) } if view.rows[0].holds == "holds 0" => {
                drawn = Some(view.clone());
                true
            }
            _ => false,
        })
        .await,
        "the list, with what each rule holds"
    );
    let view = drawn.expect("drawn");
    assert_eq!(view.count, "1 rule");
    assert_eq!(view.rows[0].when.as_deref(), Some("Daily, 09:00"));
    assert_eq!(
        view.buttons
            .iter()
            .map(|b| (b.command.as_str(), b.label.as_str()))
            .collect::<Vec<_>>(),
        [("open_message", "Edit"), ("delete", "Remove")]
    );

    session.focus_rules_point(0);
    let s = session.clone();
    tokio::task::spawn_blocking(move || s.invoke("open_message"))
        .await
        .expect("invoked");
    let (mut closed, mut opened) = (false, false);
    assert!(
        heard(&session, 10, |event| {
            match event {
                UiEvent::FocusRulesList { view: None } => closed = true,
                UiEvent::FocusOpenRule { .. } => opened = true,
                _ => {}
            }
            closed && opened
        })
        .await,
        "closed {closed}, opened {opened}"
    );
    session.shutdown();
}
