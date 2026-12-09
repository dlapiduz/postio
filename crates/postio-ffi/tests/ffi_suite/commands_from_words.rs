use std::sync::Mutex;
use std::time::Duration;

use postio_ffi::{DropdownStateFfi, DropdownViewFfi, Session, SessionOptions, UiEvent};

use crate::focus::heard;

#[derive(Debug, Default)]
struct Proposing(Mutex<Vec<String>>);

impl postio_ai::SystemModel for Proposing {
    fn ask(
        &self,
        _: &str,
        data: &str,
        _: &serde_json::Value,
        _: Duration,
    ) -> Result<String, postio_ai::SystemRefusal> {
        self.0.lock().expect("asked").push(data.to_owned());
        Ok(r#"{"query":"subject:atlas","command":"archive"}"#.to_owned())
    }

    fn is_available(&self) -> bool {
        true
    }

    fn identity(&self) -> String {
        "a-proposing-model".to_owned()
    }
}

fn said(runs: &[postio_ffi::RunFfi]) -> String {
    runs.iter().map(|run| run.text.as_str()).collect()
}

async fn drawn(
    session: &Session,
    mut wanted: impl FnMut(&DropdownViewFfi) -> bool,
) -> DropdownViewFfi {
    let mut seen = None;
    assert!(
        heard(session, 15, |event| match event {
            UiEvent::FocusDropdown { view } if wanted(view) => {
                seen = Some(view.clone());
                true
            }
            _ => false,
        })
        .await,
        "the dropdown never drew what was wanted"
    );
    seen.expect("seen")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sentence_offers_its_command_in_words_and_return_runs_it_with_undo() {
    let (database, _) = postio_demo::seeded(postio_demo::Seed::Search).await;
    let model = std::sync::Arc::new(Proposing::default());
    let session = Session::open(
        SessionOptions::in_memory_with(database)
            .with_config_for_test("[focus.model]\nendpoint = \"system\"\n")
            .with_system_model(model.clone()),
    )
    .expect("a session");
    session.open_focus(postio_ffi::FocusScopeFfi::Inbox);
    session.invoke("search");
    let _ = drawn(&session, |view| view.state == DropdownStateFfi::Empty).await;

    session.focus_bar_typed("archive the atlas mail".to_owned());
    let view = drawn(&session, |view| {
        view.sections
            .iter()
            .flat_map(|section| &section.rows)
            .any(|row| said(&row.title).starts_with("Archive "))
    })
    .await;
    let row = view
        .sections
        .iter()
        .flat_map(|section| &section.rows)
        .find(|row| said(&row.title).starts_with("Archive "))
        .expect("the proposed command");
    let title = said(&row.title);
    assert!(
        title.ends_with(" messages") || title == "Archive 1 message",
        "what it does and to how many: {title}"
    );
    assert_eq!(
        row.title[0].style,
        postio_ffi::RunStyleFfi::Strong,
        "the verb leads"
    );
    assert_eq!(said(&row.detail), "subject:atlas", "the query, as parsed");
    assert!(row.selectable);
    assert_eq!(
        model.0.lock().expect("asked").len(),
        1,
        "asked once, and nothing ran on the answer"
    );

    session.focus_search_highlighted(row.token);
    let hinted = drawn(&session, |view| {
        view.footer_hints.iter().any(|hint| hint.label == "do it")
    })
    .await;
    assert!(hinted.footer_hints.iter().any(|hint| hint.label == "do it"));

    session.focus_bar_run(row.token);
    assert!(
        heard(&session, 15, |event| matches!(
            event,
            UiEvent::FocusToast { undoable: true, .. }
        ))
        .await,
        "Return ran it, and it can be undone as any archive can"
    );
    session.shutdown();
}
