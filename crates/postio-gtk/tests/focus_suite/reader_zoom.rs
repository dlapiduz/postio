use gtk::gdk::ModifierType;
use gtk::prelude::*;

use crate::support::{self, Fixture};

const CONTROL: ModifierType = ModifierType::CONTROL_MASK;

pub fn the_zoom_keys_work_in_the_dialog_and_the_pane_and_the_level_is_kept() {
    crate::gtk_case(async {
        for pane in [false, true] {
            let fixture = Fixture::empty().await;
            for (minutes, subject) in [(10, "First"), (20, "Second")] {
                let (message, _) = fixture
                    .file(("Lena Park", "lena@example.org"), subject, "x", minutes)
                    .await;
                fixture.write_body(message, "A body to read.").await;
            }
            let (window, _directory, path) =
                crate::settings::open_under(&fixture, "[reader]\nzoom = 100\n").await;
            if pane {
                window.set_focus_config(postio_config::FocusConfig {
                    reading: postio_config::Reading::Pane,
                    ..postio_config::FocusConfig::default()
                });
                crate::settle();
            }
            support::keys(&window, &["j"]);
            support::press(&window, "Return", ModifierType::empty());
            let reading = window.reading().expect("open");
            let zoom = || reading.reader().zoom();
            assert!(
                crate::settle_until(async || reading.body_text().contains("A body")).await,
                "the body never arrived (pane: {pane})"
            );

            support::press(&window, "plus", CONTROL);
            assert!(
                crate::settle_until(async || zoom() == 110).await,
                "mod+plus: {} (pane: {pane})",
                zoom()
            );
            assert!(
                crate::settle_until(async || std::fs::read_to_string(&path)
                    .is_ok_and(|text| text.contains("zoom = 110")))
                .await,
                "zooming in was never written to config.toml: {:?} (pane: {pane})",
                std::fs::read_to_string(&path)
            );
            support::keys(&window, &["j"]);
            assert!(
                crate::settle_until(async || reading.title() == "Second").await,
                "j did not step (pane: {pane})"
            );
            assert_eq!(zoom(), 110, "the next message lost the zoom (pane: {pane})");

            support::press(&window, "plus", CONTROL);
            support::press(&window, "minus", CONTROL);
            assert!(
                crate::settle_until(async || zoom() == 110).await,
                "mod+plus then mod+minus: {} (pane: {pane})",
                zoom()
            );
            support::press(&window, "minus", CONTROL);
            assert_eq!(zoom(), 100, "mod+minus (pane: {pane})");
            support::press(&window, "plus", CONTROL);
            support::press(&window, "plus", CONTROL);
            support::press(&window, "0", CONTROL);
            assert_eq!(zoom(), 100, "mod+0 is actual size (pane: {pane})");
            assert!(
                crate::settle_until(async || std::fs::read_to_string(&path)
                    .is_ok_and(|text| text.contains("zoom = 100")))
                .await,
                "the reset was never written (pane: {pane}): {:?}",
                std::fs::read_to_string(&path)
            );
        }
    });
}

pub fn a_late_read_back_of_an_older_zoom_does_not_undo_a_newer_one() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        let (message, _) = fixture
            .file(("Lena Park", "lena@example.org"), "First", "x", 10)
            .await;
        fixture.write_body(message, "A body to read.").await;
        let directory = tempfile::tempdir().expect("a config directory");
        let path = directory.path().join("config.toml");
        let text = "[reader]\nzoom = 100\n";
        std::fs::write(&path, text).expect("the config");
        let config = postio_config::Config::from_toml_str(text).expect("a config");
        let window = postio_gtk::window::FocusWindow::new(None);
        window.present();
        support::keep(postio_gtk::startup::adopt_at(
            &window,
            fixture.host(),
            &config,
            Some(&path),
        ));
        assert!(
            crate::settle_until(async || !window.rows_on_screen().is_empty()).await,
            "the inbox never reached the screen"
        );
        support::keys(&window, &["j"]);
        support::press(&window, "Return", ModifierType::empty());
        let reading = window.reading().expect("open");
        assert!(
            crate::settle_until(async || reading.body_text().contains("A body")).await,
            "the body never arrived"
        );

        support::press(&window, "plus", CONTROL);
        support::press(&window, "minus", CONTROL);
        assert_eq!(reading.reader().zoom(), 100);
        window.set_reader_config(&postio_config::ReaderConfig {
            zoom: 110,
            ..postio_config::ReaderConfig::default()
        });
        assert_eq!(
            reading.reader().zoom(),
            100,
            "the watcher's read-back of the 110 written before the 100 put it back"
        );

        window.set_reader_config(&postio_config::ReaderConfig {
            zoom: 150,
            ..postio_config::ReaderConfig::default()
        });
        assert_eq!(
            reading.reader().zoom(),
            150,
            "a zoom set in the file by hand still applies"
        );
    });
}
