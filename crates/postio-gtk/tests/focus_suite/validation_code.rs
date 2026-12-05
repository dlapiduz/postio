use gtk::prelude::*;

use crate::support::{self, Fixture};

async fn clipboard_text() -> Option<String> {
    let clipboard = gtk::gdk::Display::default().expect("a display").clipboard();
    let text = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot = text.clone();
    clipboard.read_text_async(None::<&gtk::gio::Cancellable>, move |result| {
        *slot.borrow_mut() = Some(result.ok().flatten().map(|text| text.to_string()));
    });
    assert!(
        crate::settle_until(async || text.borrow().is_some()).await,
        "the clipboard never answered"
    );
    text.borrow().clone().flatten()
}

async fn code_message(fixture: &Fixture, body: &str, code: Option<&str>) {
    use postio_storage::repository::MessageRepository;
    let (message, _) = fixture.file_from_ada("Sign in to Atlas", "A code", 5).await;
    fixture.write_body(message, body).await;
    let connection = fixture.database.connect().await.expect("a connection");
    MessageRepository::new(&connection)
        .set_validation(message, code, support::now())
        .await
        .expect("stamped");
}

fn copy_button(root: &impl IsA<gtk::Widget>) -> Option<gtk::Button> {
    support::buttons(root)
        .into_iter()
        .find(|button| button.label().as_deref() == Some(postio_ui::focus_row::COPY_CODE))
}

pub fn a_row_shows_the_code_and_copies_exactly_it() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        code_message(
            &fixture,
            "Your verification code is 483920.",
            Some("483920"),
        )
        .await;
        let (window, _client) = fixture.open().await;
        let pane = window.pane().expect("a list pane");
        assert!(
            crate::settle_until(async || pane
                .rows_on_screen()
                .iter()
                .any(|row| row.code_shown().as_deref() == Some("Code: 483920")))
            .await,
            "the row never drew the code"
        );
        let row = pane
            .rows_on_screen()
            .into_iter()
            .find(|row| row.code_shown().is_some())
            .expect("the code row");
        let button = row.copy_code_button().expect("a Copy code button");
        assert!(
            crate::settle_until(async || button.is_mapped()).await,
            "the Copy code button was never placed"
        );
        gtk::gdk::Display::default()
            .expect("a display")
            .clipboard()
            .set_text("something else");
        button.emit_clicked();
        assert_eq!(clipboard_text().await.as_deref(), Some("483920"));
    });
}

pub fn the_open_message_shows_the_same_code_and_copies_exactly_it() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        code_message(
            &fixture,
            "Your verification code is 483920.",
            Some("483920"),
        )
        .await;
        let window = crate::open_reading::opened(&fixture, 1).await;
        let reading = window.reading().expect("open");
        let dialog = reading.dialog();
        assert!(
            crate::settle_until(async || support::only(&dialog, "focus-open-code").is_visible())
                .await,
            "the header never showed the code"
        );
        let code = support::only(&dialog, "focus-open-code")
            .downcast::<gtk::Label>()
            .expect("a label");
        assert_eq!(code.text(), "483920");
        let button = copy_button(&dialog).expect("a Copy code button in the reader");
        gtk::gdk::Display::default()
            .expect("a display")
            .clipboard()
            .set_text("something else");
        button.emit_clicked();
        assert_eq!(clipboard_text().await.as_deref(), Some("483920"));
    });
}

pub fn a_message_without_a_code_shows_neither_surface() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        code_message(&fixture, "Lunch on Thursday?", None).await;
        let window = crate::open_reading::opened(&fixture, 1).await;
        let pane = window.pane().expect("a list pane");
        crate::settle();
        for row in pane.rows_on_screen() {
            assert_eq!(row.code_shown(), None);
            assert!(row.copy_code_button().is_none());
        }
        let dialog = window.reading().expect("open").dialog();
        let code = support::only(&dialog, "focus-open-code");
        assert!(!code.is_visible());
        assert!(copy_button(&dialog).is_none());
    });
}
