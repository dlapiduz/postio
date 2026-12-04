use gtk::gdk::ModifierType;

use crate::support::{self, Fixture};

fn none() -> ModifierType {
    ModifierType::empty()
}

async fn picker_on(
    window: &postio_gtk::window::FocusWindow,
    name: &str,
) -> std::rc::Rc<postio_widgets::widgets::pickers::Picker> {
    support::rows_shown(window, 1).await;
    support::press(window, "v", none());
    let picker = window.open_picker().expect("v opened the move picker");
    assert!(
        crate::settle_until(async || picker.texts().iter().any(|line| line == name)).await,
        "no {name} in {:?}",
        picker.texts()
    );
    highlight(window, &picker, name, "Down");
    picker
}

fn highlight(
    window: &postio_gtk::window::FocusWindow,
    picker: &postio_widgets::widgets::pickers::Picker,
    name: &str,
    key: &str,
) {
    for _ in 0..8 {
        if picker.selected_name().as_deref() == Some(name) {
            return;
        }
        support::press(window, key, none());
    }
    panic!("{key} never reached {name} in {:?}", picker.texts());
}

pub fn f2_in_the_move_picker_renames_the_highlighted_folder_and_stays_on_it() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture.file_from_ada("Budget", "Numbers.", 5).await;
        fixture.folder("Receipts").await;
        fixture.folder("Travel").await;
        let (window, _client) = fixture.open().await;
        let picker = picker_on(&window, "Receipts").await;

        support::press(&window, "F2", none());
        assert!(
            crate::settle_until(async || picker.renaming().as_deref() == Some("Receipts")).await,
            "F2 did not turn the row into its name: {:?}",
            picker.texts()
        );
        picker.set_renaming("Invoices");
        support::press(&window, "Return", none());
        assert!(
            crate::settle_until(async || picker.selected_name().as_deref() == Some("Invoices"))
                .await,
            "the picker is not on the renamed row: {:?}, on {:?}",
            picker.texts(),
            picker.selected_name()
        );
        assert!(picker.is_open(), "Return renamed and left the picker up");
        assert_eq!(picker.renaming(), None);
        assert_eq!(support::subjects(&window), ["Budget"], "nothing was moved");
    });
}

pub fn shift_f7_in_the_move_picker_deletes_an_empty_folder_and_keeps_a_full_one() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture.file_from_ada("Budget", "Numbers.", 5).await;
        fixture.folder("Receipts").await;
        let travel = fixture.folder("Travel").await;
        fixture.file_in(travel, "Flight", 10).await;
        let (window, _client) = fixture.open().await;
        let picker = picker_on(&window, "Travel").await;

        support::press(&window, "F7", ModifierType::SHIFT_MASK);
        assert!(
            crate::settle_until(async || {
                window.toast_showing().as_deref() == Some(postio_ui::places::NOT_EMPTY)
            })
            .await,
            "a folder with mail went without a word: {:?}",
            window.toast_showing()
        );
        assert!(picker.texts().iter().any(|line| line == "Travel"));

        highlight(&window, &picker, "Receipts", "Up");
        support::press(&window, "F7", ModifierType::SHIFT_MASK);
        assert!(
            crate::settle_until(async || {
                window.toast_showing().as_deref() == Some("Deleted a folder")
                    && !picker.texts().iter().any(|line| line == "Receipts")
            })
            .await,
            "Receipts stayed: {:?}, {:?}",
            picker.texts(),
            window.toast_showing()
        );
        assert!(picker.is_open(), "deleting left the picker up");
    });
}
