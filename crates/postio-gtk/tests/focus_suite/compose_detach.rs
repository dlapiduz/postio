use adw::prelude::*;

use crate::support;

fn detach_key(window: &postio_gtk::window::FocusWindow) {
    support::press(
        window,
        "o",
        gtk::gdk::ModifierType::CONTROL_MASK | gtk::gdk::ModifierType::SHIFT_MASK,
    );
}

fn focused_window(window: &postio_gtk::window::FocusWindow) -> Option<postio_focus::Window> {
    window.pane().map(|pane| pane.feed().focused_window())
}

async fn composing_popped_out(
    window: &postio_gtk::window::FocusWindow,
) -> postio_widgets::composer::Composer {
    let composer = window.composer().expect("the composer is mounted");
    support::keys(window, &["c"]);
    assert!(
        crate::settle_until(async || composer.is_open()).await,
        "`c` did not open the composer"
    );
    detach_key(window);
    assert!(
        crate::settle_until(async || composer.is_detached()).await,
        "mod+shift+o left the composer in its dialog"
    );
    composer
}

pub fn mod_shift_o_pops_the_composer_out_and_back_in() {
    use postio_widgets::storyboard::deliver;

    crate::gtk_case(async {
        let (_fixture, window) = support::three_in_the_inbox().await;
        let composer = composing_popped_out(&window).await;
        assert_eq!(
            window.observe().keyboard.region,
            postio_ui::observe::Region::Composer,
            "a detached composition left the keyboard on the list"
        );
        assert_eq!(
            focused_window(&window),
            Some(postio_focus::Window::Composer)
        );

        let host: gtk::Window = composer.detached_window().expect("its own window").upcast();
        deliver::deliver(
            &host,
            gtk::gdk::Key::o,
            gtk::gdk::ModifierType::CONTROL_MASK | gtk::gdk::ModifierType::SHIFT_MASK,
        );
        assert!(
            crate::settle_until(async || !composer.is_detached() && composer.is_open()).await,
            "the same chord in its window did not bring it back"
        );
        assert_eq!(focused_window(&window), Some(postio_focus::Window::Main));
    });
}

pub fn the_detach_button_pops_the_composer_out_and_back_in() {
    crate::gtk_case(async {
        let (_fixture, window) = support::three_in_the_inbox().await;
        let composer = window.composer().expect("the composer is mounted");
        support::keys(&window, &["c"]);
        assert!(
            crate::settle_until(async || composer.is_open()).await,
            "`c` did not open the composer"
        );
        let detach = support::only(&window, "focus-compose-detach")
            .downcast::<gtk::Button>()
            .expect("Detach is a button");
        detach.emit_clicked();
        assert!(
            crate::settle_until(async || composer.is_detached()).await,
            "pressing Detach left the composer in its dialog"
        );
        assert_eq!(
            focused_window(&window),
            Some(postio_focus::Window::Composer)
        );
        detach.emit_clicked();
        assert!(
            crate::settle_until(async || !composer.is_detached() && composer.is_open()).await,
            "pressing it again did not bring the composition home"
        );
    });
}

pub fn mod_w_closes_a_detached_composer_as_its_x_does() {
    use postio_widgets::storyboard::deliver;

    crate::gtk_case(async {
        let (_fixture, window) = support::three_in_the_inbox().await;
        let composer = composing_popped_out(&window).await;
        let host: gtk::Window = composer.detached_window().expect("its own window").upcast();
        deliver::deliver(
            &host,
            gtk::gdk::Key::w,
            gtk::gdk::ModifierType::CONTROL_MASK,
        );
        assert!(
            crate::settle_until(async || !composer.is_open() && !composer.is_detached()).await,
            "mod+w left the detached composition open"
        );
        assert!(window.is_visible(), "the main window stays");
        assert_eq!(focused_window(&window), Some(postio_focus::Window::Main));

        let composer = composing_popped_out(&window).await;
        composer.detached_window().expect("its own window").close();
        assert!(
            crate::settle_until(async || !composer.is_open() && !composer.is_detached()).await,
            "its X left the composition open"
        );
        assert_eq!(
            focused_window(&window),
            Some(postio_focus::Window::Main),
            "the controller still holds a window that is gone"
        );
        support::keys(&window, &["c"]);
        assert!(
            crate::settle_until(async || composer.is_open() && !composer.is_detached()).await,
            "`c` after the X did not write a new message in the main window"
        );
    });
}

pub fn a_detached_composer_window_holds_the_keyboard() {
    crate::gtk_case(async {
        let (_fixture, window) = support::three_in_the_inbox().await;
        let composer = window.composer().expect("the composer is mounted");
        support::keys(&window, &["c"]);
        assert!(
            crate::settle_until(async || composer.is_open()).await,
            "`c` did not open the composer"
        );
        detach_key(&window);
        assert!(
            crate::settle_until(async || composer.is_detached()).await,
            "mod+shift+o left the composer in its dialog"
        );
        let host = composer.detached_window().expect("the detached window");
        assert!(
            crate::settle_until(async || {
                gtk::prelude::GtkWindowExt::focus(&host)
                    .is_some_and(|focus| focus.is_ancestor(&composer))
            })
            .await,
            "the detached window's focus is {:?}, not inside the composition",
            gtk::prelude::GtkWindowExt::focus(&host)
        );
        let seen = window.observe();
        assert!(
            seen.keyboard.widget.contains("PostioComposer"),
            "the observation says the keyboard is on {:?}",
            seen.keyboard.widget
        );
        assert_eq!(
            seen.app.get("focus.composer.holds_keyboard"),
            Some(&serde_json::json!(true)),
            "the observation does not report the detached window holding the keyboard"
        );
    });
}

pub fn a_key_typed_in_a_detached_composition_lands_in_it() {
    use postio_widgets::storyboard::deliver;

    crate::gtk_case(async {
        let (_fixture, window) = support::three_in_the_inbox().await;
        let composer = window.composer().expect("the composer is mounted");
        support::keys(&window, &["c"]);
        assert!(
            crate::settle_until(async || composer.is_open()).await,
            "`c` did not open the composer"
        );
        detach_key(&window);
        assert!(
            crate::settle_until(async || composer.detached_window().is_some()).await,
            "the composer never left its dialog"
        );
        let host: gtk::Window = composer.detached_window().expect("its own window").upcast();
        assert!(
            crate::settle_until(
                async || composer.focused_field() == Some(postio_widgets::composer::Field::To)
            )
            .await,
            "detaching did not leave the keyboard in To"
        );

        let seen = window.observe();
        assert_eq!(seen.keyboard.field.as_deref(), Some("to"));
        assert!(
            seen.keyboard.typing,
            "the keyboard is in a text field of the detached window and the \
             observation says it is not typing"
        );

        assert!(
            matches!(
                deliver::deliver(&host, gtk::gdk::Key::j, gtk::gdk::ModifierType::empty()),
                deliver::Delivery::Dropped
            ),
            "a letter typed in the detached composer was taken as a command"
        );
        assert_eq!(
            deliver::type_text(&host, "ada@example.com", None),
            deliver::TypeOutcome::Typed
        );
        assert!(
            composer
                .draft()
                .to
                .iter()
                .any(|address| address.to_string().contains("ada@example.com")),
            "what was typed in the detached window did not reach the composition: {:?}",
            composer.draft().to
        );
    });
}

pub fn a_detached_composer_is_the_dialogs_width_and_column() {
    use postio_ui::focus_dialog;

    crate::gtk_case(async {
        let (_fixture, window) = support::three_in_the_inbox().await;
        let wide = focus_dialog::dialog_width(window.width());
        let composer = composing_popped_out(&window).await;
        let host = composer.detached_window().expect("its own window");
        assert!(
            crate::settle_until(async || host.width() == wide).await,
            "the detached window is {}px, the dialog it left is {wide}px",
            host.width()
        );
        let column =
            focus_dialog::column_width(wide, postio_body::treatment::Treatment::AppColours) as f32;
        let left = (wide as f32 - column) / 2.0;
        let rows = support::with_class(&host, "postio-compose-row")
            .into_iter()
            .filter(gtk::Widget::is_mapped);
        let toolbar = support::only(&host, "postio-compose-toolbar");
        let keys = support::with_class(&toolbar, "postio-keyhint")
            .into_iter()
            .chain(support::with_class(&toolbar, "postio-key"))
            .filter(gtk::Widget::is_mapped)
            .count();
        assert!(keys > 0, "the formatting toolbar dropped its keys");
        for widget in rows.chain([toolbar]) {
            let at = widget
                .compute_bounds(&host)
                .expect("laid out in the window");
            assert!(
                (at.x() - left).abs() <= 1.0 && (at.width() - column).abs() <= 1.0,
                "{:?} runs {}..{}, not the dialog's column {left}..{}",
                support::texts(&widget),
                at.x(),
                at.x() + at.width(),
                left + column
            );
        }
    });
}
