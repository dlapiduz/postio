use gtk::prelude::*;
use std::sync::Arc;

use postio_ai::fake::{FakeRuntime, Reply};

use crate::support::{self, Fixture};

fn model(switches: &str) -> postio_config::Config {
    postio_config::Config::from_toml_str(&format!(
        "[focus.model]\nendpoint = \"http://127.0.0.1:11434/v1\"\nmodel = \"a-small-model\"\n\
         needs_action = false\n{switches}"
    ))
    .expect("a config")
}

async fn replying(
    config: postio_config::Config,
    answer: &str,
) -> (
    postio_gtk::window::FocusWindow,
    postio_widgets::composer::Composer,
) {
    let fixture = Fixture::empty().await;
    let connection = fixture.database.connect().await.expect("a connection");
    postio_storage::test_support::mailbox(&connection, &fixture.account, "Drafts").await;
    drop(connection);
    let (message, _) = fixture.file_from_ada("Budget", "", 5).await;
    fixture
        .write_body(message, "Can you approve the budget?")
        .await;
    let host = fixture.host();
    host.enable_focus(
        postio_host::FocusSetup::default()
            .with_config(config.focus.clone())
            .with_model_transport(Arc::new(FakeRuntime::always(Reply::content(answer)))),
    );
    let window = postio_gtk::window::FocusWindow::new(None);
    window.present();
    support::keep(postio_gtk::startup::adopt(&window, host, &config));
    support::rows_shown(&window, 1).await;
    support::keys(&window, &["r"]);
    assert!(
        crate::settle_until(async || window.compose_dialog().is_some()).await,
        "r opened no composer"
    );
    let composer = window.composer().expect("the composer");
    support::keep(fixture);
    (window, composer)
}

fn block(window: &postio_gtk::window::FocusWindow) -> Option<Vec<String>> {
    let dialog = window.compose_dialog()?;
    let shown = support::with_class(&dialog, "focus-suggestion")
        .into_iter()
        .find(|block| block.is_visible() && block.is_mapped())?;
    Some(
        support::descendants(&shown)
            .into_iter()
            .filter(|widget| widget.is_visible())
            .filter_map(|widget| widget.downcast::<gtk::Label>().ok())
            .map(|label| label.label().to_string())
            .filter(|words| !words.is_empty())
            .collect(),
    )
}

async fn shown(window: &postio_gtk::window::FocusWindow) -> Vec<String> {
    assert!(
        crate::settle_until(async || block(window).is_some()).await,
        "no suggestion came up"
    );
    block(window).expect("up")
}

fn written(composer: &postio_widgets::composer::Composer) -> String {
    postio_body::own_text(&composer.draft().body)
        .trim()
        .to_owned()
}

fn ask(window: &postio_gtk::window::FocusWindow, key: &str, state: gtk::gdk::ModifierType) {
    assert!(support::deliver_with(window, key, state), "{key} was taken");
}

pub fn a_suggested_reply_waits_above_the_draft_and_tab_puts_it_in_as_one_undo_step() {
    crate::gtk_case(async {
        let (window, composer) = replying(
            model("short_replies = false\n"),
            r#"{"reply":"Yes, I will approve it.\n\nExpect it on Friday."}"#,
        )
        .await;
        composer.test_set_body("Sounds good.");

        ask(&window, "j", gtk::gdk::ModifierType::CONTROL_MASK);

        let words = shown(&window).await;
        assert_eq!(
            words,
            [
                "Suggested reply",
                "Yes, I will approve it.",
                "Expect it on Friday.",
                "Use it",
                "Tab",
                "Dismiss",
                "Esc"
            ]
        );
        assert_eq!(written(&composer), "Sounds good.", "outside the draft");

        assert!(support::deliver(&window, "Tab"));
        assert!(block(&window).is_none(), "taken, so no longer offered");
        assert!(
            written(&composer).ends_with("Yes, I will approve it.\n\nExpect it on Friday."),
            "{:?}",
            written(&composer)
        );

        composer.test_undo();
        assert_eq!(written(&composer), "Sounds good.", "one undo step");
    });
}

pub fn short_answers_are_a_button_each_and_pressing_one_puts_that_one_in() {
    crate::gtk_case(async {
        let (window, composer) = replying(
            model(""),
            r#"{"simple":"yes","one":"Yes, I will.","two":"Sorry, I cannot.","three":""}"#,
        )
        .await;

        ask(&window, "j", gtk::gdk::ModifierType::CONTROL_MASK);

        let words = shown(&window).await;
        assert_eq!(
            words,
            [
                "Suggested reply",
                "Yes, I will.",
                "Tab",
                "Sorry, I cannot.",
                "Dismiss",
                "Esc"
            ]
        );
        let dialog = window.compose_dialog().expect("open");
        let second = support::with_class(&dialog, "focus-suggestion")
            .into_iter()
            .flat_map(|block| support::descendants(&block))
            .filter_map(|widget| widget.downcast::<gtk::Button>().ok())
            .find(|button| {
                support::descendants(button).iter().any(|widget| {
                    widget
                        .downcast_ref::<gtk::Label>()
                        .is_some_and(|label| label.label() == "Sorry, I cannot.")
                })
            })
            .expect("the second answer is a button");
        second.emit_clicked();

        assert!(
            crate::settle_until(async || written(&composer) == "Sorry, I cannot.").await,
            "{:?}",
            written(&composer)
        );
        assert!(block(&window).is_none());
    });
}

pub fn a_rewrite_names_its_style_and_tab_replaces_what_was_written() {
    crate::gtk_case(async {
        let (window, composer) = replying(model(""), r#"{"text":"Hi Tove, which bits?"}"#).await;
        composer.test_set_body("hi tove wich bits");

        ask(
            &window,
            "g",
            gtk::gdk::ModifierType::CONTROL_MASK | gtk::gdk::ModifierType::ALT_MASK,
        );

        let words = shown(&window).await;
        assert_eq!(words[..2], ["Spelling and grammar", "Hi Tove, which bits?"]);
        assert_eq!(written(&composer), "hi tove wich bits");

        assert!(support::deliver(&window, "Tab"));
        assert_eq!(written(&composer), "Hi Tove, which bits?");
    });
}
