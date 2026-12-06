use gtk::prelude::*;
use std::sync::Arc;

use crate::support::{self, Fixture};

const GERMAN: &str = "Der Mietvertrag ist unterschrieben.";

#[derive(Debug)]
struct Fixed;

impl postio_ai::Translator for Fixed {
    fn language_of(&self, _: &str) -> Option<String> {
        Some("de".to_owned())
    }

    fn installed(&self, _: &str, _: &str) -> bool {
        true
    }

    fn translate(&self, _: &str, _: &str, _: &str) -> Option<String> {
        Some("The lease is signed.".to_owned())
    }
}

async fn reading_german(
    translator: bool,
) -> (
    postio_gtk::window::FocusWindow,
    Rc<postio_gtk::open::OpenMessage>,
) {
    let fixture = Fixture::empty().await;
    let (message, _) = fixture.file_from_ada("Lease", "", 5).await;
    fixture.write_body(message, GERMAN).await;
    let host = fixture.host();
    if translator {
        host.enable_focus(postio_host::FocusSetup::default().with_translator(Arc::new(Fixed)));
    }
    let window = postio_gtk::window::FocusWindow::new(None);
    window.present();
    support::keep(postio_gtk::startup::adopt(
        &window,
        host,
        &postio_config::Config::default(),
    ));
    support::rows_shown(&window, 1).await;
    support::press(&window, "Return", gtk::gdk::ModifierType::empty());
    let reading = window.reading().expect("Return opened the message");
    assert!(
        crate::settle_until(async || reading.body_text().contains(GERMAN)).await,
        "the message never drew: {:?}",
        reading.body_text()
    );
    support::keep(fixture);
    (window, reading)
}

use std::rc::Rc;

pub fn translate_shows_the_words_marked_and_escape_gives_the_original_back() {
    crate::gtk_case(async {
        let (window, reading) = reading_german(true).await;
        support::keys(&window, &["t"]);
        assert!(
            crate::settle_until(async || reading.body_text() == "The lease is signed.").await,
            "t never drew the translation: {:?}",
            reading.body_text()
        );
        assert_eq!(
            reading.translated_said().as_deref(),
            Some("Translated on this computer")
        );

        support::press(&window, "Escape", gtk::gdk::ModifierType::empty());
        assert!(
            crate::settle_until(async || reading.body_text().contains(GERMAN)).await,
            "Esc did not give the original back: {:?}",
            reading.body_text()
        );
        assert_eq!(reading.translated_said(), None);
        assert!(
            reading.is_open(),
            "Esc undid the translation, not the message"
        );
    });
}

pub fn without_a_translator_t_does_nothing() {
    crate::gtk_case(async {
        let (window, reading) = reading_german(false).await;
        support::keys(&window, &["t"]);
        crate::settle();
        assert!(
            reading.body_text().contains(GERMAN),
            "{:?}",
            reading.body_text()
        );
        assert_eq!(reading.translated_said(), None);
    });
}
