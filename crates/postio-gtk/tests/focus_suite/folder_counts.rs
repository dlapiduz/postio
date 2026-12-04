use gtk::gdk::ModifierType;

use crate::support::{self, Fixture};

const ADA: (&str, &str) = ("Ada Moreno", "ada@example.com");

pub fn the_move_picker_and_the_places_count_a_folder_alike() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture.file_from_ada("Budget", "Numbers.", 5).await;
        let projects = fixture.folder("Projects").await;
        fixture
            .thread_in(projects, "Atlas plan", &[ADA, ADA, ADA], 30)
            .await;
        fixture.file_in(projects, "Harbor notes", 20).await;
        let (window, _client) = fixture.open().await;
        support::rows_shown(&window, 1).await;

        support::keys(&window, &["g", "l"]);
        let places = window.places().expect("g l opened the folders popover");
        places.set_filter("Projects");
        assert!(
            crate::settle_until(async || places.count_of("Projects").is_some()).await,
            "no Projects in {:?}",
            places.names()
        );
        let in_places = places.count_of("Projects");
        assert_eq!(
            in_places.as_deref(),
            Some("2"),
            "the places count the conversations the folder lists"
        );
        support::press(&window, "Escape", ModifierType::empty());

        support::press(&window, "v", ModifierType::empty());
        let picker = window.open_picker().expect("v opened the move picker");
        let detail = || {
            let said = picker.texts();
            let at = said.iter().position(|line| line == "Projects")?;
            said.get(at + 1).cloned()
        };
        assert!(
            crate::settle_until(async || detail().is_some()).await,
            "no Projects in {:?}",
            picker.texts()
        );
        assert_eq!(
            detail(),
            in_places,
            "the move picker counts Projects as the places do: {:?}",
            picker.texts()
        );
    });
}
