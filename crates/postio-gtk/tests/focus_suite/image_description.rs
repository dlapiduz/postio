use adw::prelude::*;

use crate::support::{self, Fixture};

fn seeing(vision: bool) -> postio_config::FocusConfig {
    postio_config::Config::from_toml_str(&format!(
        "[focus.model]\nendpoint = \"http://127.0.0.1:11434/v1\"\nmodel = \"m\"\nvision = {vision}\n"
    ))
    .expect("a config")
    .focus
}

async fn chooser_over(
    mime: &str,
    name: &str,
    config: postio_config::FocusConfig,
) -> postio_gtk::window::FocusWindow {
    let fixture = Fixture::empty().await;
    fixture.file_with_kept_part("Photos", name, mime).await;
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

async fn offers(window: &postio_gtk::window::FocusWindow) -> bool {
    let dialog = window.visible_dialog().expect("the chooser is up");
    assert!(
        crate::settle_until(async || !support::texts(&dialog).is_empty()).await,
        "the chooser drew its texts"
    );
    support::texts(&dialog)
        .iter()
        .any(|text| text == postio_ui::reader::parts::DESCRIBE)
}

pub fn the_chooser_offers_describe_on_a_picture_only_where_the_model_sees() {
    crate::gtk_case(async {
        let window = chooser_over("image/png", "harbor.png", seeing(true)).await;
        assert!(offers(&window).await);
        window.close();
        let window = chooser_over("image/png", "harbor.png", seeing(false)).await;
        assert!(
            !offers(&window).await,
            "a model that sees nothing is not offered"
        );
        window.close();
        let window = chooser_over("application/pdf", "lease.pdf", seeing(true)).await;
        assert!(!offers(&window).await, "a document is not a picture");
    });
}

pub fn a_picture_is_described_not_summarised_and_a_document_the_other_way_round() {
    crate::gtk_case(async {
        let says = async |window: &postio_gtk::window::FocusWindow| {
            let dialog = window.visible_dialog().expect("the chooser is up");
            assert!(
                crate::settle_until(async || !support::texts(&dialog).is_empty()).await,
                "the chooser drew its texts"
            );
            support::texts(&dialog)
                .iter()
                .any(|text| text == postio_ui::reader::parts::WHATS_IN_IT)
        };
        let window = chooser_over("image/png", "harbor.png", seeing(true)).await;
        assert!(
            !says(&window).await,
            "one verb per kind: a picture is described"
        );
        window.close();
        let window = chooser_over("application/pdf", "lease.pdf", seeing(true)).await;
        assert!(says(&window).await, "a document is summarised");
    });
}

pub fn pressing_describe_with_nothing_to_say_tells_the_person_so() {
    crate::gtk_case(async {
        let window = chooser_over("image/png", "harbor.png", seeing(true)).await;
        let dialog = window.visible_dialog().expect("the chooser is up");
        let ask = support::button_labelled(&dialog, postio_ui::reader::parts::DESCRIBE);
        support::settle_still(&ask, &window);
        support::click(&window, &ask, 1);
        assert!(
            crate::settle_until(async || window
                .toast_showing()
                .is_some_and(|said| said.contains("Nothing to say about harbor.png")))
            .await,
            "{:?}",
            window.toast_showing()
        );
    });
}

pub fn a_description_is_drawn_as_plain_characters() {
    crate::gtk_case(async {
        let window = chooser_over("image/png", "harbor.png", seeing(true)).await;
        window.visible_dialog().expect("the chooser").close();
        crate::settle();
        window.show_image_description("harbor.png", "A harbor, <b>two</b> boats.");
        assert!(
            crate::settle_until(async || window.visible_dialog().is_some_and(|dialog| {
                support::texts(&dialog)
                    .iter()
                    .any(|text| text.contains("A harbor, <b>two</b> boats."))
            }))
            .await
        );
    });
}
