use gtk::gdk::ModifierType;

use crate::support::{self, Fixture};

pub fn mod_alt_f_opens_the_picker_at_the_caret_and_2_makes_heading_2() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        let window = postio_gtk::window::FocusWindow::new(None);
        gtk::prelude::GtkWindowExt::present(&window);
        let session =
            postio_gtk::startup::adopt(&window, fixture.host(), &postio_config::Config::default());
        support::keep(session);
        assert!(
            crate::settle_until(async || window.composer().is_some()).await,
            "Focus mounted no composer"
        );
        support::keys(&window, &["c"]);
        assert!(
            crate::settle_until(async || window.compose_dialog().is_some()).await,
            "c opened no composer"
        );
        let composer = window.composer().expect("the composer");
        composer.test_focus_field(postio_widgets::composer::Field::Body);
        composer.test_set_body("Plan");
        crate::settle();

        let both = ModifierType::CONTROL_MASK | ModifierType::ALT_MASK;
        support::press(&window, "f", both);
        let picker = window
            .open_picker()
            .expect("mod+alt+f in the body opened the formatting picker");
        assert!(crate::settle_until(async || picker.is_shown()).await);
        let texts = picker.texts();
        assert!(texts.iter().any(|t| t == "Formatting"), "{texts:?}");
        assert!(
            texts.iter().any(|t| t == "Paragraph"),
            "it names what it acts on: {texts:?}"
        );
        assert!(picker.field_has_keyboard(), "the filter is focused");

        support::press(&window, "Escape", ModifierType::empty());
        assert!(!picker.is_open(), "Esc closes it");
        assert!(composer.is_open(), "and leaves the composer open");
        assert!(
            matches!(
                composer.document().blocks.first(),
                Some(postio_body::Block::Paragraph(_))
            ),
            "nothing changed"
        );

        support::press(&window, "f", both);
        let picker = window.open_picker().expect("the picker again");
        assert!(crate::settle_until(async || picker.is_shown()).await);
        support::press(&window, "2", ModifierType::empty());
        assert!(!picker.is_open(), "choosing closed it");
        assert!(
            matches!(
                composer.document().blocks.first(),
                Some(postio_body::Block::Heading {
                    level: postio_body::HeadingLevel::Two,
                    ..
                })
            ),
            "2 is Heading 2: {:?}",
            composer.document().blocks
        );
    });
}
