use crate::support::{self, Fixture};
use gtk::prelude::*;

// Today drops a question nobody dated once it is two weeks old, and the fixture's mail is dated
// at the fixture's hour, not today's.
fn at_the_fixtures_hour() {
    postio_model::clock::freeze(support::now().to_zoned_datetime(jiff::tz::TimeZone::UTC));
}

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
    today_with_a_question_open_on_it_beside(false).await
}

async fn today_with_a_question_open_on_it_beside(
    other_mail_under_the_cursor: bool,
) -> postio_gtk::window::FocusWindow {
    let fixture = Fixture::empty().await;
    if other_mail_under_the_cursor {
        fixture
            .file_from_ada("Lunch on Friday?", "Noon works.", 1)
            .await;
    }
    let message = if other_mail_under_the_cursor {
        fixture.thread_of("Can you send the slides?", 2, 5).await[0]
    } else {
        fixture
            .file_from_ada("Can you send the slides?", "Could you send them?", 5)
            .await
            .0
    };
    fixture.ask(message, "Could you send them?").await;
    at_the_fixtures_hour();
    let (window, _client) = fixture.open().await;
    if other_mail_under_the_cursor {
        support::keys(&window, &["j"]);
    }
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

pub fn a_message_opened_from_today_is_titled_for_itself_not_for_the_mail_cursor() {
    crate::gtk_case(async {
        let window = today_with_a_question_open_on_it_beside(true).await;
        let reading = window.reading().expect("the message is open");
        assert_eq!(reading.title(), "Can you send the slides?");
        assert!(
            !reading.subtitle().contains("Found by search"),
            "the headers read {:?}",
            reading.subtitle()
        );
    });
}

pub fn todays_footer_draws_keys_as_mail_does_not_as_names() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture.file_from_ada("Hello", "Hi", 5).await;
        let (window, _client) = fixture.open().await;
        support::deliver_with(&window, "3", gtk::gdk::ModifierType::CONTROL_MASK);
        let caps = || -> Vec<String> {
            support::with_class(&window, "postio-keyhint")
                .into_iter()
                .filter(|cap| cap.is_mapped())
                .filter_map(|cap| {
                    cap.downcast_ref::<gtk::Label>()
                        .map(|label| label.text().to_string())
                })
                .collect()
        };
        assert!(
            crate::settle_until(async || {
                let caps = caps();
                caps.iter().any(|cap| cap == "\u{21b5}") && caps.iter().any(|cap| cap == "Esc")
            })
            .await,
            "Today's footer says {:?}",
            caps()
        );
        assert!(
            !caps().iter().any(|cap| cap == "Return" || cap == "Escape"),
            "Today's footer says {:?}",
            caps()
        );
    });
}

pub fn the_row_under_the_cursor_keeps_the_next_row_in_view() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        for n in 0..30 {
            let (message, _) = fixture
                .file_from_ada(&format!("Question {n}"), "Could you?", 5 + n)
                .await;
            fixture.ask(message, "Could you?").await;
        }
        at_the_fixtures_hour();
        let (window, _client) = fixture.open().await;
        support::deliver_with(&window, "3", gtk::gdk::ModifierType::CONTROL_MASK);
        assert!(
            crate::settle_until(async || window.today().is_some_and(|today| today
                .said()
                .iter()
                .filter(|said| said.starts_with("Question"))
                .count()
                >= 5))
            .await
        );
        for _ in 0..20 {
            support::keys(&window, &["j"]);
        }
        let today = window.today().expect("Today");
        assert!(
            crate::settle_until(async || today.room_below_the_cursor()).await,
            "the row after the cursor is cut off at the edge"
        );
        assert!(
            crate::settle_until(async || today.nothing_cut_at_the_top()).await,
            "a heading or a row is cut by the top edge"
        );
    });
}
