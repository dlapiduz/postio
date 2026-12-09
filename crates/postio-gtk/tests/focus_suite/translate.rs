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

fn shown_button(reading: &postio_gtk::open::OpenMessage) -> Vec<gtk::Widget> {
    support::with_class(&reading.dialog(), "focus-open-translate")
        .into_iter()
        .filter(|button| button.is_mapped() && button.height() > 1)
        .collect()
}

fn button_says(reading: &postio_gtk::open::OpenMessage) -> (String, Vec<String>) {
    let button = shown_button(reading).remove(0);
    let words = support::descendants(&button)
        .into_iter()
        .filter_map(|widget| widget.downcast::<gtk::Label>().ok())
        .filter(|label| !label.has_css_class("postio-keyhint"))
        .map(|label| label.label().to_string())
        .collect::<Vec<_>>()
        .join("");
    let keys = support::with_class(&button, "postio-keyhint")
        .iter()
        .flat_map(support::descendants)
        .filter_map(|widget| widget.downcast::<gtk::Label>().ok())
        .map(|label| label.label().to_string())
        .collect();
    (words, keys)
}

pub fn translate_shows_the_words_marked_and_escape_gives_the_original_back() {
    crate::gtk_case(async {
        let (window, reading) = reading_german(true).await;
        let button = crate::settle_until(async || !shown_button(&reading).is_empty()).await;
        assert!(button, "the action row offers no Translate button");
        let button = shown_button(&reading).remove(0);
        let keys: Vec<String> = support::with_class(&button, "postio-keyhint")
            .iter()
            .flat_map(support::descendants)
            .filter_map(|widget| widget.downcast::<gtk::Label>().ok())
            .map(|label| label.label().to_string())
            .collect();
        assert_eq!(keys, ["t"], "the button teaches its key");
        support::click(&window, &button, 1);
        assert!(
            crate::settle_until(async || reading.body_text() == "The lease is signed.").await,
            "clicking Translate never drew the translation: {:?}",
            reading.body_text()
        );
        support::press(&window, "Escape", gtk::gdk::ModifierType::empty());
        assert!(crate::settle_until(async || reading.body_text().contains(GERMAN)).await);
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
        assert_eq!(
            button_says(&reading),
            ("Original".to_owned(), vec!["Esc".to_owned()]),
            "the way back is on the button, with its key"
        );
        let original = shown_button(&reading).remove(0);
        support::click(&window, &original, 1);
        assert!(
            crate::settle_until(async || reading.body_text().contains(GERMAN)).await,
            "clicking Original did not give the original back: {:?}",
            reading.body_text()
        );
        assert!(reading.is_open(), "Original undid the translation only");
        assert_eq!(
            button_says(&reading),
            ("Translate".to_owned(), vec!["t".to_owned()])
        );
        support::keys(&window, &["t"]);
        assert!(crate::settle_until(async || reading.translated_said().is_some()).await);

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
            shown_button(&reading).is_empty(),
            "Translate is offered with nothing to translate with"
        );
        assert!(
            reading.body_text().contains(GERMAN),
            "{:?}",
            reading.body_text()
        );
        assert_eq!(reading.translated_said(), None);
    });
}
