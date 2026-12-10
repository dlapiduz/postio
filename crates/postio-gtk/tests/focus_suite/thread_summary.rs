use gtk::prelude::*;
use postio_focus::{ThreadSummaryBody, ThreadSummaryView};
use postio_gtk::thread_summary::SummaryCard;
use postio_model::MessageId;
use postio_ui::thread_summary::{Line, Section};

fn view(body: ThreadSummaryBody, footer: Option<&str>) -> ThreadSummaryView {
    ThreadSummaryView {
        message: MessageId::new(7),
        title: None,
        body,
        footer: footer.map(str::to_owned),
        keys: vec![("Back", "Escape".to_owned())],
        reference: None,
    }
}

pub fn the_card_draws_each_state_as_plain_text_and_hides_when_there_is_none() {
    crate::gtk_case(async {
        let card = SummaryCard::new();
        assert!(!card.widget().is_visible());

        card.set(Some(&view(
            ThreadSummaryBody::Waiting("Summarising\u{2026}".to_owned()),
            None,
        )));
        assert!(card.widget().is_visible());
        assert_eq!(card.said()[0], "Summarising\u{2026}");

        let section = Section {
            heading: "Decided",
            lines: vec![Line {
                index: 0,
                text: "Read <a href=\"https://phish.example/\">this</a>.".to_owned(),
                number: 2,
                message: MessageId::new(5),
            }],
        };
        card.set(Some(&view(
            ThreadSummaryBody::Sections {
                sections: vec![section],
                focused: Some(0),
            },
            Some("Written by a-small-model on this computer \u{b7} All 3 messages"),
        )));
        let said = card.said();
        assert_eq!(said[0], "Decided");
        assert_eq!(
            said[1],
            "Read <a href=\"https://phish.example/\">this</a>. [2]"
        );
        assert!(said[2].starts_with("Written by a-small-model"), "{said:?}");

        card.set(Some(&view(
            ThreadSummaryBody::Passage {
                title: "[2] Ada".to_owned(),
                quote: "May works for me".to_owned(),
            },
            None,
        )));
        assert_eq!(card.said()[..2], ["[2] Ada", "May works for me"]);

        card.set(None);
        assert!(!card.widget().is_visible());
        assert!(card.said().is_empty());
    });
}
