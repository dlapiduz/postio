use crate::support::{self, Fixture};
use adw::prelude::*;

fn with_a_model() -> postio_config::FocusConfig {
    postio_config::Config::from_toml_str(
        "[focus.model]\nendpoint = \"http://127.0.0.1:11434/v1\"\nmodel = \"a-small-model\"\n",
    )
    .expect("a config")
    .focus
}

async fn chooser_over_a_pdf(config: postio_config::FocusConfig) -> postio_gtk::window::FocusWindow {
    let fixture = Fixture::empty().await;
    fixture.file_with_kept_attachment("Invoice").await;
    let (window, _client) = fixture.open().await;
    window.set_focus_config(config);
    support::rows_shown(&window, 1).await;
    support::keys(&window, &["j"]);
    support::press(&window, "Return", gtk::gdk::ModifierType::empty());
    let reading = window.reading().expect("open");
    assert!(crate::settle_until(async || !reading.attachment_chips().is_empty()).await);
    support::keys(&window, &["A"]);
    assert!(crate::settle_until(async || !window.choices_shown().is_empty()).await);
    std::mem::forget(fixture);
    window
}

pub fn the_chooser_offers_whats_in_it_only_while_its_switch_has_a_model_behind_it() {
    crate::gtk_case(async {
        let window = chooser_over_a_pdf(with_a_model()).await;
        let dialog = window.visible_dialog().expect("the chooser is up");
        support::button_labelled(&dialog, postio_ui::reader::parts::WHATS_IN_IT);
        window.close();

        let window = chooser_over_a_pdf(postio_config::FocusConfig::default()).await;
        let dialog = window.visible_dialog().expect("the chooser is up");
        assert!(
            !support::texts(&dialog)
                .iter()
                .any(|text| text == postio_ui::reader::parts::WHATS_IN_IT),
            "offered with no model: {:?}",
            support::texts(&dialog)
        );
    });
}

pub fn pressing_it_with_nothing_to_say_tells_the_person_so() {
    crate::gtk_case(async {
        let window = chooser_over_a_pdf(with_a_model()).await;
        let dialog = window.visible_dialog().expect("the chooser is up");
        let ask = support::button_labelled(&dialog, postio_ui::reader::parts::WHATS_IN_IT);
        support::settle_still(&ask, &window);
        support::click(&window, &ask, 1);
        assert!(
            crate::settle_until(async || window
                .toast_showing()
                .is_some_and(|said| said.contains("Nothing to say about report.pdf")))
            .await,
            "{:?}",
            window.toast_showing()
        );
    });
}

pub fn a_summary_lists_each_statement_with_the_page_it_came_from() {
    crate::gtk_case(async {
        let window = chooser_over_a_pdf(with_a_model()).await;
        window.visible_dialog().expect("the chooser").close();
        crate::settle();
        window.show_attachment_summary(
            "lease.pdf",
            &postio_model::summary::AttachmentSummary {
                statements: vec![postio_model::summary::AttachmentStatement {
                    text: "It runs for a year.".to_owned(),
                    place: "Page 3".to_owned(),
                    passage: 2,
                    excerpt: "twelve months from 1 March".to_owned(),
                }],
            },
        );
        assert!(
            crate::settle_until(async || window
                .visible_dialog()
                .is_some_and(|dialog| !support::texts(&dialog).is_empty()))
            .await
        );
        let dialog = window.visible_dialog().expect("the summary is up");
        let said = support::texts(&dialog);
        for wanted in ["What's in lease.pdf", "It runs for a year.", "Page 3"] {
            assert!(
                said.iter().any(|text| text.contains(wanted)),
                "{wanted}: {said:?}"
            );
        }
    });
}
