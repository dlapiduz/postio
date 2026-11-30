use gtk::gdk;
use gtk::prelude::*;
use postio_model::listing::MailStore as _;

use crate::support::{self};

pub fn m_moves_three_to_receipts_and_ctrl_z_returns_them() {
    crate::gtk_case(async {
        let fixture = support::Fixture::empty().await;
        for (from, subject, minutes) in [
            (("Ada Moreno", "ada@example.com"), "Atlas budget", 30),
            (("Lena Park", "lena@example.org"), "Harbor draft", 20),
            (("Tomás Reyes", "tomas@example.net"), "Staffing plan", 10),
        ] {
            fixture.file(from, subject, "Hello.", minutes).await;
        }
        let receipts = fixture.folder("Receipts").await;
        fixture.folder("Travel").await;
        {
            let connection = fixture.database.connect().await.expect("a connection");
            postio_storage::repository::SettingsRepository::new(&connection)
                .note_move(receipts)
                .await
                .expect("a recent move");
        }
        let (window, _client) = fixture.open().await;
        support::rows_shown(&window, 3).await;
        support::keys(&window, &["x", "j", "x", "j", "x"]);
        support::press(&window, "v", gdk::ModifierType::empty());
        let picker = window.open_picker().expect("v opened the move picker");
        assert!(
            crate::settle_until(async || picker.texts().iter().any(|line| line == "Travel")).await,
            "the folders never listed: {:?}",
            picker.texts()
        );
        let said = picker.texts();
        for wanted in [
            "Move to folder",
            "3 threads",
            "Recent",
            "Receipts",
            "All folders",
            "Archive",
        ] {
            assert!(
                said.iter().any(|line| line == wanted),
                "no {wanted:?} in {said:?}"
            );
        }
        support::press(&window, "1", gdk::ModifierType::empty());
        assert!(
            crate::settle_until(async || support::subjects(&window).is_empty()).await,
            "the three did not leave the inbox: {:?}",
            support::subjects(&window)
        );
        assert!(!picker.is_open(), "moving closed the picker");
        support::press(&window, "z", gdk::ModifierType::CONTROL_MASK);
        assert!(
            crate::settle_until(async || support::subjects(&window).len() == 3).await,
            "one Ctrl+Z did not return all three: {:?}",
            support::subjects(&window)
        );
    });
}

pub fn a_name_no_folder_has_makes_it_and_moves_the_mail_there() {
    crate::gtk_case(async {
        let fixture = support::Fixture::empty().await;
        fixture
            .file(
                ("Ada Moreno", "ada@example.com"),
                "Atlas budget",
                "Hello.",
                10,
            )
            .await;
        fixture.folder("Travel").await;
        let (window, client) = fixture.open().await;
        support::rows_shown(&window, 1).await;
        support::press(&window, "v", gdk::ModifierType::empty());
        let picker = window.open_picker().expect("v opened the move picker");
        assert!(
            crate::settle_until(async || picker.texts().iter().any(|line| line == "Travel")).await,
            "the folders never listed: {:?}",
            picker.texts()
        );
        let named = postio_ui::pickers::target(1, "Ada Moreno", "Atlas budget");
        assert!(
            picker.texts().contains(&named),
            "the picker does not name its thread: {:?}",
            picker.texts()
        );
        picker.entry().set_text("Taxes");
        let create = postio_ui::pickers::create_folder("Taxes");
        assert!(
            crate::settle_until(async || picker.texts().contains(&create)).await,
            "no {create:?} in {:?}",
            picker.texts()
        );
        support::press(&window, "Return", gdk::ModifierType::empty());
        assert!(
            crate::settle_until(async || support::subjects(&window).is_empty()).await,
            "the message did not leave the inbox: {:?}",
            support::subjects(&window)
        );
        assert!(!picker.is_open(), "moving closed the picker");
        let folders = client
            .mailboxes(fixture.account.id)
            .await
            .expect("the folders");
        let taxes = folders
            .iter()
            .find(|folder| folder.path == "Taxes")
            .expect("the new folder is in the store");
        assert_eq!(taxes.counts.total, 1, "the message is in it: {folders:?}");
    });
}
