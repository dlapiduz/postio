use crate::support::{self, Fixture};
use gtk::prelude::*;

pub fn mod_3_shows_today_with_its_parts_and_escape_goes_back_to_mail() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        let (window, _client) = fixture.open().await;

        support::deliver_with(&window, "3", gtk::gdk::ModifierType::CONTROL_MASK);
        assert!(
            crate::settle_until(async || window.today().is_some_and(|today| today
                .said()
                .contains(&"Nothing is waiting on you.".to_owned())))
            .await,
            "Today says nothing waits once it has read the store"
        );
        let said = window.today().expect("Today").said();
        assert!(said.contains(&"Needs you".to_owned()) && said.contains(&"Calendar".to_owned()));
        assert_eq!(window.chrome_section(), "Today");

        support::keys(&window, &["Escape"]);
        assert!(crate::settle_until(async || window.today().is_none()).await);
        assert_eq!(window.chrome_section(), "Mail");
        assert!(!support::subjects(&window).is_empty());

        support::keys(&window, &["g", "y"]);
        assert!(crate::settle_until(async || window.today().is_some()).await);
    });
}

async fn today_with_a_question_open_on_it() -> postio_gtk::window::FocusWindow {
    let fixture = Fixture::empty().await;
    let (message, _) = fixture
        .file_from_ada("Can you send the slides?", "Could you send them?", 5)
        .await;
    fixture.ask(message, "Could you send them?").await;
    let (window, _client) = fixture.open().await;
    support::deliver_with(&window, "3", gtk::gdk::ModifierType::CONTROL_MASK);
    assert!(
        crate::settle_until(async || window.today().is_some_and(|today| today
            .said()
            .contains(&"Can you send the slides?".to_owned())))
        .await,
        "the question is a row on Today"
    );
    support::keys(&window, &["Return"]);
    assert!(
        crate::settle_until(async || window.reading().is_some_and(|reading| reading.is_open()))
            .await,
        "Return opened the message"
    );
    window
}

fn footer_titles(window: &postio_gtk::window::FocusWindow) -> Vec<String> {
    support::with_class(window, "focus-scope-footer-title")
        .into_iter()
        .filter(|title| title.is_mapped())
        .filter_map(|title| {
            title
                .downcast_ref::<gtk::Label>()
                .map(|label| label.text().to_string())
        })
        .collect()
}

pub fn a_message_opened_from_today_has_the_readers_footer_not_todays() {
    crate::gtk_case(async {
        let window = today_with_a_question_open_on_it().await;
        assert!(
            crate::settle_until(async || {
                let titles = footer_titles(&window);
                !titles.is_empty() && !titles.contains(&"Today".to_owned())
            })
            .await,
            "Today's keys sit under the message: {:?}",
            footer_titles(&window)
        );
    });
}

pub fn escape_from_a_message_opened_on_today_returns_the_keyboard_to_todays_rows() {
    crate::gtk_case(async {
        let window = today_with_a_question_open_on_it().await;
        support::keys(&window, &["Escape"]);
        assert!(
            crate::settle_until(async || window.reading().is_none_or(|reading| !reading.is_open()))
                .await,
            "Escape closed the message"
        );
        let today = window.today().expect("Today is still up");
        assert!(
            crate::settle_until(async || footer_titles(&window) == ["Today"]).await,
            "Today's footer is back: {:?}",
            footer_titles(&window)
        );
        assert!(
            today.has_keyboard(),
            "the keyboard is not on Today: {}",
            support::focus_path(&window)
        );
    });
}
