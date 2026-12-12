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

async fn stamp(fixture: &Fixture, message: postio_model::MessageId, code: Option<&str>) {
    use postio_storage::repository::MessageRepository;
    let connection = fixture.database.connect().await.expect("a connection");
    MessageRepository::new(&connection)
        .set_validation_code(message, code, support::now())
        .await
        .expect("stamped");
}

async fn code_message(fixture: &Fixture, body: &str, code: Option<&str>) {
    let (message, _) = fixture.file_from_ada("Sign in to Atlas", "A code", 5).await;
    fixture.write_body(message, body).await;
    stamp(fixture, message, code).await;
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
        assert_eq!(
            button.label().as_deref(),
            Some(postio_ui::focus_row::COPY_CODE)
        );
        assert!(
            crate::settle_until(async || button.is_mapped()).await,
            "the Copy code button was never placed"
        );
        assert!(
            button.is_focusable(),
            "the row's Copy code is not keyboard reachable"
        );
        assert!(gtk::test_accessible_has_property(
            &button,
            gtk::AccessibleProperty::Label
        ));
        gtk::gdk::Display::default()
            .expect("a display")
            .clipboard()
            .set_text("something else");
        button.emit_clicked();
        assert_eq!(clipboard_text().await.as_deref(), Some("483920"));
        assert!(
            crate::settle_until(async || window.toast_showing().as_deref()
                == Some(postio_ui::focus_row::CODE_COPIED))
            .await,
            "copying from the row says nothing"
        );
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
        assert!(
            button.is_focusable(),
            "the reader's Copy code is not keyboard reachable"
        );
        assert!(gtk::test_accessible_has_property(
            &button,
            gtk::AccessibleProperty::Label
        ));
        gtk::gdk::Display::default()
            .expect("a display")
            .clipboard()
            .set_text("something else");
        button.emit_clicked();
        assert_eq!(clipboard_text().await.as_deref(), Some("483920"));
        assert!(
            crate::settle_until(async || window.toast_showing().as_deref()
                == Some(postio_ui::focus_row::CODE_COPIED))
            .await,
            "copying from the open message says nothing"
        );
    });
}

pub fn stepping_in_a_thread_reloads_the_code() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        let (first, _) = fixture.file_from_ada("First", "A code", 10).await;
        fixture.write_body(first, "First body").await;
        let (second, _) = fixture.file_from_ada("Second", "No code", 20).await;
        fixture.write_body(second, "Second body").await;
        stamp(&fixture, first, Some("483920")).await;
        let window = crate::open_reading::opened(&fixture, 2).await;
        let reading = window.reading().expect("open");
        assert_eq!(reading.title(), "First");
        assert!(
            crate::settle_until(
                async || support::only(&reading.dialog(), "focus-open-code").is_visible()
            )
            .await,
            "the opening message's code never showed"
        );
        support::keys(&window, &["j"]);
        assert!(
            crate::settle_until(async || reading.title() == "Second").await,
            "j did not step to the next message"
        );
        assert!(
            crate::settle_until(
                async || !support::only(&reading.dialog(), "focus-open-code").is_visible()
            )
            .await,
            "the previous message's code stayed on screen"
        );
        crate::settle();
        support::keys(&window, &["k"]);
        assert!(
            crate::settle_until(async || reading.title() == "First").await,
            "k did not return to the coded message"
        );
        assert!(
            crate::settle_until(
                async || support::only(&reading.dialog(), "focus-open-code").is_visible()
            )
            .await,
            "the stepped-back message's code never returned"
        );
    });
}

pub fn a_code_button_stays_inside_the_row_at_a_constrained_width() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        code_message(
            &fixture,
            "Your verification code is 483920.",
            Some("483920"),
        )
        .await;
        let (window, _client) = fixture.open_sized(Some((500, 700))).await;
        let pane = window.pane().expect("a list pane");
        assert!(
            crate::settle_until(async || pane
                .rows_on_screen()
                .iter()
                .any(|row| row.code_shown().is_some()))
            .await,
            "the narrow row never drew the code"
        );
        let row = pane
            .rows_on_screen()
            .into_iter()
            .find(|row| row.code_shown().is_some())
            .expect("the code row");
        let button = row.copy_code_button().expect("a Copy code button");
        assert!(
            crate::settle_until(async || button.is_mapped()).await,
            "the narrow Copy code button was never placed"
        );
        let code = row.code_shown().expect("a code");
        let drawn = row.drawn();
        assert!(drawn.texts.iter().any(|text| text == &code));
        let bounds = drawn.copy_code_bounds.expect("button bounds");
        assert!(
            crate::settle_until(async || {
                button.compute_bounds(&row).is_some_and(|on_row| {
                    (on_row.x() - bounds[0]).abs() <= 1.0
                        && (on_row.y() - bounds[1]).abs() <= 1.0
                        && (on_row.width() - bounds[2]).abs() <= 1.0
                        && (on_row.height() - bounds[3]).abs() <= 1.0
                })
            })
            .await,
            "button sits at {:?}, drawn bounds {bounds:?}",
            button.compute_bounds(&row)
        );
        assert!(
            bounds[0] >= 0.0
                && bounds[1] >= 0.0
                && bounds[2] > 0.0
                && bounds[3] > 0.0
                && bounds[0] + bounds[2] <= row.width() as f32,
            "the button is outside the row: {bounds:?} in {}",
            row.width()
        );
        assert!(
            drawn.texts.iter().any(|text| text == "A code"),
            "the subject gave way entirely: {:?}",
            drawn.texts
        );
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
        assert!(!support::only(&dialog, "focus-open-code").is_visible());
        assert!(copy_button(&dialog).is_none());
    });
}
