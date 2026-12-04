use std::cell::RefCell;
use std::rc::Rc;

use postio_core::{CommandId, Keymap};
use postio_widgets::widgets::pickers::{Field, Picked, Picker, Row};

pub fn the_frame_takes_0_and_5_to_9_and_chooses_with_1_to_4_only() {
    let picker = Picker::new(Keymap::defaults(), "Move to folder", Field::Filter(""), "");
    let rows = (1..=6)
        .map(|n| Row {
            name: format!("Folder {n}"),
            numbered: true,
            ..Row::default()
        })
        .collect();
    picker.set_rows(rows);
    let picked = Rc::new(RefCell::new(Vec::new()));
    picker.connect_picked({
        let picked = Rc::clone(&picked);
        move |choice| picked.borrow_mut().push(choice)
    });

    for command in [
        CommandId::PickerChoose0,
        CommandId::PickerChoose5,
        CommandId::PickerChoose6,
        CommandId::PickerChoose7,
        CommandId::PickerChoose8,
        CommandId::PickerChoose9,
    ] {
        assert!(
            picker.command(command),
            "{command:?} left the picker for the window beneath"
        );
    }
    assert_eq!(
        *picked.borrow(),
        [],
        "the formatting picker's digits chose a folder"
    );

    assert!(picker.command(CommandId::PickerChoose4));
    assert_eq!(*picked.borrow(), [Picked::Choose(3)]);
}

pub fn a_picker_can_name_its_own_digits_and_check_its_rows() {
    let picker = Picker::new(Keymap::defaults(), "Formatting", Field::Filter(""), "");
    let rows = (0..=6)
        .map(|n| Row {
            name: format!("Level {n}"),
            checked: n == 2,
            ..Row::default()
        })
        .collect();
    picker.set_rows(rows);
    picker.set_digits((0..=6).map(|digit| (digit, digit)).collect());
    let window = gtk::Window::new();
    gtk::prelude::GtkWindowExt::present(&window);
    picker.open(&window, None);
    let picked = Rc::new(RefCell::new(Vec::new()));
    picker.connect_picked({
        let picked = Rc::clone(&picked);
        move |choice| picked.borrow_mut().push(choice)
    });
    assert!(picker.command(CommandId::PickerChoose0));
    assert!(picker.command(CommandId::PickerChoose6));
    assert_eq!(*picked.borrow(), [Picked::Choose(0), Picked::Choose(6)]);
    assert!(
        picker.texts().iter().any(|text| text == "\u{2713}"),
        "a checked row shows its check: {:?}",
        picker.texts()
    );
}

pub fn a_key_the_frame_does_not_answer_goes_to_its_owner() {
    let picker = Picker::new(Keymap::defaults(), "Formatting", Field::Filter(""), "");
    let heard = Rc::new(RefCell::new(Vec::new()));
    picker.connect_unanswered({
        let heard = Rc::clone(&heard);
        move |key, _| {
            heard.borrow_mut().push(key);
            true
        }
    });
    assert!(picker.press(gtk::gdk::Key::b, gtk::gdk::ModifierType::CONTROL_MASK));
    assert_eq!(*heard.borrow(), [gtk::gdk::Key::b]);
}

pub fn a_picker_opens_above_its_point_when_there_is_no_room_below() {
    use gtk::prelude::*;
    let picker = Picker::new(Keymap::defaults(), "Table", Field::None, "");
    picker.set_rows(
        (1..=10)
            .map(|n| Row {
                name: format!("Row {n}"),
                ..Row::default()
            })
            .collect(),
    );
    let window = gtk::Window::new();
    window.set_default_size(800, 600);
    window.present();
    assert!(super::storyboard_support::until(|| window.height() > 0));
    let low = gtk::gdk::Rectangle::new(100, window.height() - 120, 1, 20);
    picker.open(&window, Some(&low));
    assert_eq!(
        picker.popover().position(),
        gtk::PositionType::Top,
        "ten rows do not fit in the 100 px under the point"
    );
    picker.close();
    let high = gtk::gdk::Rectangle::new(100, 40, 1, 20);
    picker.open(&window, Some(&high));
    assert_eq!(picker.popover().position(), gtk::PositionType::Bottom);
    picker.close();
    window.destroy();
}
