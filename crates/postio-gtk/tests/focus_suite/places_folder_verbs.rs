use gtk::gdk::ModifierType;
use postio_core::CommandId;

use crate::support::{self, Fixture};

fn none() -> ModifierType {
    ModifierType::empty()
}

async fn on_folder(window: &postio_gtk::window::FocusWindow, name: &str, verbs: &[CommandId]) {
    support::keys(window, &["g", "l"]);
    let places = window.places().expect("g l opened the folders popover");
    places.set_filter(name);
    assert!(
        crate::settle_until(async || places.names() == [name] && places.verbs_shown() == verbs)
            .await,
        "{name} offered {:?} among {:?}",
        places.verbs_shown(),
        places.names()
    );
}

async fn listed(window: &postio_gtk::window::FocusWindow, name: &str) -> bool {
    support::keys(window, &["g", "l"]);
    let places = window.places().expect("g l opened the folders popover");
    let found = crate::settle_until(async || places.names().contains(&name.to_owned())).await;
    support::press(window, "Escape", none());
    found
}

pub fn f2_turns_a_folders_row_into_its_name_and_return_renames_it() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture.file_from_ada("Budget", "Numbers.", 5).await;
        fixture.folder("Receipts").await;
        let (window, _client) = fixture.open().await;
        on_folder(
            &window,
            "Receipts",
            &[CommandId::RenameFolder, CommandId::DeleteFolder],
        )
        .await;
        let places = window.places().expect("the popover");

        support::press(&window, "F2", none());
        assert!(
            crate::settle_until(async || places.renaming().as_deref() == Some("Receipts")).await,
            "F2 did not turn the row into its name"
        );
        assert_eq!(places.footer(), postio_ui::places::renaming_footer());
        assert!(
            places.verbs_shown().is_empty(),
            "{:?}",
            places.verbs_shown()
        );
        places.set_renaming("Invoices");
        support::press(&window, "Return", none());
        assert!(
            crate::settle_until(async || {
                places.set_filter("");
                places.names().contains(&"Invoices".to_owned())
            })
            .await,
            "the folder was not renamed: {:?}",
            places.names()
        );
        assert!(places.is_open(), "Return renamed and left the popover up");
        assert_eq!(places.renaming(), None);
        assert_eq!(window.toast_showing().as_deref(), Some("Renamed a folder"));

        support::press(&window, "Escape", none());
        support::press(&window, "z", none());
        assert!(
            listed(&window, "Receipts").await,
            "z did not take the rename back"
        );
    });
}

pub fn shift_f7_deletes_an_empty_folder_and_says_why_it_keeps_a_full_one() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture.file_from_ada("Budget", "Numbers.", 5).await;
        fixture.folder("Receipts").await;
        let travel = fixture.folder("Travel").await;
        fixture.file_in(travel, "Flight", 10).await;
        let (window, _client) = fixture.open().await;

        on_folder(&window, "Travel", &[CommandId::RenameFolder]).await;
        support::press(&window, "F7", ModifierType::SHIFT_MASK);
        assert!(
            crate::settle_until(async || {
                window.toast_showing().as_deref() == Some(postio_ui::places::NOT_EMPTY)
            })
            .await,
            "a folder with mail went without a word: {:?}",
            window.toast_showing()
        );
        support::press(&window, "Escape", none());
        assert!(listed(&window, "Travel").await, "Travel was deleted");

        on_folder(
            &window,
            "Receipts",
            &[CommandId::RenameFolder, CommandId::DeleteFolder],
        )
        .await;
        support::press(&window, "F7", ModifierType::SHIFT_MASK);
        let places = window.places().expect("the popover");
        assert!(
            crate::settle_until(async || {
                window.toast_showing().as_deref() == Some("Deleted a folder")
                    && places.names().is_empty()
                    && places.says_nothing_matches()
            })
            .await,
            "Receipts stayed: {:?}, {:?}",
            places.names(),
            window.toast_showing()
        );
        support::press(&window, "Escape", none());
        support::press(&window, "z", none());
        assert!(
            listed(&window, "Receipts").await,
            "z did not bring Receipts back"
        );
    });
}
