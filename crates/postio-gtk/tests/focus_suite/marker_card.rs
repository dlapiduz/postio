use crate::support::{self, Fixture};

const SENTENCE: &str = "Please leave comments by Wednesday";

pub fn a_marked_message_opens_with_its_card_and_its_sentence_highlighted() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        let (message, _) = fixture
            .file(
                ("Lena Park", "lena@example.org"),
                "Harbor API draft v3",
                "Uploaded v3.",
                5,
            )
            .await;
        fixture
            .write_body(
                message,
                &format!(
                    "Hi all,\n\nUploaded v3 with the pagination changes.\n\n{SENTENCE}; I'd like to freeze it Thursday.\n\nLena\n"
                ),
            )
            .await;
        fixture.ask(message, SENTENCE).await;
        let (window, _client) = fixture.open().await;
        support::rows_shown(&window, 1).await;
        support::keys(&window, &["j"]);
        support::press(&window, "Return", gtk::gdk::ModifierType::empty());
        let reading = window.reading().expect("open");

        assert!(
            crate::settle_until(async || !reading.marker_card_said().is_empty()).await,
            "no marker card"
        );
        let card = reading.marker_card_said();
        for expected in ["Question", SENTENCE, "Reply", "r"] {
            assert!(
                card.iter().any(|said| said.contains(expected)),
                "the card does not say {expected:?}: {card:?}"
            );
        }

        assert!(
            crate::settle_until(async || !reading.reader().view().highlight_rects().is_empty())
                .await,
            "the sentence was not highlighted"
        );
        let document = reading.reader().view().document().expect("rendered");
        let found = document.text.find(SENTENCE);
        assert_eq!(found.len(), 1, "the sentence is drawn once");
        assert_eq!(
            reading.reader().view().highlight_rects(),
            document.text.rects(found[0].clone()),
            "the highlight covers the sentence, and only it"
        );
    });
}

pub fn the_card_dismisses_its_marker() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        let (message, _) = fixture
            .file(
                ("Lena Park", "lena@example.org"),
                "Harbor API draft v3",
                "Uploaded v3.",
                5,
            )
            .await;
        fixture
            .write_body(message, &format!("Hi all,\n\n{SENTENCE}.\n\nLena\n"))
            .await;
        fixture.ask(message, SENTENCE).await;
        let (window, _client) = fixture.open().await;
        support::rows_shown(&window, 1).await;
        support::keys(&window, &["j"]);
        support::press(&window, "Return", gtk::gdk::ModifierType::empty());
        let reading = window.reading().expect("open");
        assert!(
            crate::settle_until(async || !reading.marker_card_said().is_empty()).await,
            "no marker card"
        );
        let card = reading.marker_card_said();
        assert!(
            card.iter().any(|said| said == "Dismiss") && card.iter().any(|said| said == "-"),
            "the card offers Dismiss with its key: {card:?}"
        );
        assert!(reading.dismiss_marker(), "the card's Dismiss was pressed");
        assert!(
            crate::settle_until(async || reading.marker_card_said().is_empty()).await,
            "the card stayed: {:?}",
            reading.marker_card_said()
        );
        assert!(
            crate::settle_until(async || {
                window.cursor_row().is_some_and(|row| !row.two_lines())
            })
            .await,
            "the row still draws its marker"
        );
    });
}

/// The first and last characters covered are the sentence's own, not the preceding period or short
/// of its "?".
pub fn the_highlight_starts_and_ends_on_the_sentences_own_words() {
    crate::gtk_case(async {
        const ASK: &str = "Can you approve these by Friday so finance can close the quarter?";
        let fixture = Fixture::empty().await;
        let (message, _) = fixture
            .file(
                ("Lena Park", "lena@example.org"),
                "Re: Atlas Q3 budget",
                "x",
                5,
            )
            .await;
        fixture
            .write_body(
                message,
                &format!("The final Q3 numbers are in the attached sheet. {ASK}\n"),
            )
            .await;
        fixture.ask(message, ASK).await;
        let (window, _client) = fixture.open().await;
        support::rows_shown(&window, 1).await;
        support::keys(&window, &["j"]);
        support::press(&window, "Return", gtk::gdk::ModifierType::empty());
        let reading = window.reading().expect("open");
        assert!(
            crate::settle_until(async || !reading.reader().view().highlight_rects().is_empty())
                .await,
            "the sentence was not highlighted"
        );
        let document = reading.reader().view().document().expect("rendered");
        let range = reading.reader().view().highlighted().expect("a range");
        assert_eq!(document.text.slice(range), ASK);
    });
}

pub fn a_notice_s_card_draws_its_chip_in_the_secondary_ink() {
    crate::gtk_case(async {
        use gtk::prelude::*;
        const OWED: &str = "A payment of $142.18 is due by Friday.";
        let fixture = Fixture::empty().await;
        let (bill, _) = fixture
            .file(
                ("Harbour Bank", "statements@bank.example"),
                "Your statement",
                "Your statement is ready.",
                5,
            )
            .await;
        fixture
            .write_body(bill, &format!("Your statement is ready. {OWED}\n"))
            .await;
        fixture.notice(bill, OWED).await;
        let (window, _client) = fixture.open().await;
        support::rows_shown(&window, 1).await;
        support::keys(&window, &["j"]);
        support::press(&window, "Return", gtk::gdk::ModifierType::empty());
        let reading = window.reading().expect("open");
        assert!(
            crate::settle_until(async || !reading.marker_card_said().is_empty()).await,
            "no marker card"
        );

        let chip = support::only(&window, "focus-marker-chip");
        let quote = support::only(&window, "focus-marker-quote");
        let manager = adw::StyleManager::default();
        let accent = manager.accent_color().to_standalone_rgba(manager.is_dark());
        assert_ne!(chip.color(), accent, "a bill's chip is not in the accent");
        assert_ne!(
            chip.color(),
            quote.color(),
            "it wears the secondary ink, not the quote's"
        );
        assert!(
            reading
                .marker_card_said()
                .iter()
                .any(|said| said == "To-do")
        );
    });
}

pub fn a_passage_the_model_quotes_is_highlighted_in_a_message_with_no_marker() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        let (message, _) = fixture
            .file(
                ("Lena Park", "lena@example.org"),
                "Harbor API draft v3",
                "Uploaded v3.",
                5,
            )
            .await;
        fixture
            .write_body(message, &format!("Hi all,\n\n{SENTENCE}.\n\nLena\n"))
            .await;
        let (window, _client) = fixture.open().await;
        support::rows_shown(&window, 1).await;
        support::keys(&window, &["j"]);
        support::press(&window, "Return", gtk::gdk::ModifierType::empty());
        let reading = window.reading().expect("open");
        assert!(crate::settle_until(async || reading.reader().view().document().is_some()).await);
        assert!(reading.reader().view().highlight_rects().is_empty());

        reading.show_passage(message, SENTENCE.to_owned());

        assert!(
            crate::settle_until(async || !reading.reader().view().highlight_rects().is_empty())
                .await,
            "the quoted passage was not highlighted"
        );
    });
}
