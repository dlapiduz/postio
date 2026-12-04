use crate::support_compose::{fonts, style};
use crate::support_reader::collect;
use gtk::gdk;
use gtk::prelude::*;
use postio_widgets::settings::SettingsPanel;

pub fn rows_render_one_per_command_with_its_current_binding() {
    let Some((window, panel)) = panel_with_text("") else {
        return;
    };

    let row = row_for(&panel, "Next message");
    assert_eq!(binding_in(&row), "j", "the built-in default, unoverridden");
    let others: Vec<String> = collect(
        row.upcast_ref::<gtk::Widget>(),
        "postio-settings-keys-column",
    )
    .iter()
    .flat_map(|column| collect(column, "postio-keyhint"))
    .filter_map(|w| w.downcast::<gtk::Label>().ok())
    .map(|label| label.text().to_string())
    .collect();
    assert_eq!(
        others,
        ["Down"],
        "every key it answers to, not only the one a rebind changes"
    );

    window.destroy();
}

pub fn recording_a_sequence_writes_it_to_the_buffer() {
    let Some((window, panel)) = panel_with_text("") else {
        return;
    };

    rebind_button_in(&row_for(&panel, "Next message")).emit_clicked();
    pump();
    assert_eq!(binding_in(&row_for(&panel, "Next message")), "Press a key…");

    press(&panel, "q");
    assert!(
        note_in(&row_for(&panel, "Next message")).is_some_and(|note| note.contains("second key")),
        "a bare key waits for a second"
    );
    press(&panel, "w");

    assert_eq!(binding_in(&row_for(&panel, "Next message")), "q w");
    assert!(
        panel.text().contains("next_message = [\"q w\"]"),
        "the recording must reach the buffer: {}",
        panel.text()
    );

    window.destroy();
}

pub fn a_taken_key_is_asked_about_and_moving_it_spares_its_holders_other_keys() {
    let Some((window, panel)) = panel_with_text("") else {
        return;
    };

    rebind_button_in(&row_for(&panel, "Next message")).emit_clicked();
    pump();
    // `k` is Previous message's and shares its contexts.
    press(&panel, "k");
    press(&panel, "Return");

    let row = row_for(&panel, "Next message");
    assert_eq!(binding_in(&row), "j", "nothing moves before the answer");
    assert_eq!(
        note_in(&row).as_deref(),
        Some("k is used by Previous message. Move k to Next message? Previous message keeps Up.")
    );
    assert!(!panel.text().contains("next_message"), "{}", panel.text());

    button_in(&row, "postio-settings-keys-move").emit_clicked();
    pump();

    assert_eq!(binding_in(&row_for(&panel, "Next message")), "k");
    assert_eq!(binding_in(&row_for(&panel, "Previous message")), "Up");
    assert!(
        panel.text().contains("next_message = [\"k\"]")
            && panel.text().contains("prev_message = [\"Up\"]"),
        "{}",
        panel.text()
    );

    window.destroy();
}

pub fn reset_gives_one_command_its_default_back() {
    let Some((window, panel)) = panel_with_text("[keys]\nnext_message = \"q\"\narchive = \"y\"\n")
    else {
        return;
    };

    let row = row_for(&panel, "Next message");
    assert_eq!(binding_in(&row), "q");
    button_in(&row, "postio-settings-keys-reset").emit_clicked();
    pump();

    assert_eq!(binding_in(&row_for(&panel, "Next message")), "j");
    assert!(
        !panel.text().contains("next_message") && panel.text().contains("archive = [\"y\"]"),
        "only the reset command's override goes: {}",
        panel.text()
    );
    assert!(
        !button_in(
            &row_for(&panel, "Next message"),
            "postio-settings-keys-reset"
        )
        .is_visible(),
        "a default has nothing to reset"
    );

    window.destroy();
}

pub fn find_a_setting_narrows_the_shortcuts_to_the_commands_it_names() {
    let Some((window, panel)) = panel_with_text("") else {
        return;
    };
    panel.show_section(postio_ui::settings::Section::Keyboard);
    let every = rows(&panel).len();
    assert!(
        collect(
            panel.upcast_ref::<gtk::Widget>(),
            "postio-settings-keys-search"
        )
        .is_empty(),
        "one search field: the page has none of its own"
    );

    panel.search_field().set_text("next message");
    pump();
    let titles: Vec<String> = rows(&panel).iter().map(title_in).collect();
    assert!(titles.contains(&"Next message".to_owned()), "{titles:?}");
    assert!(
        titles
            .iter()
            .all(|title| title.to_lowercase().contains("next message")),
        "{titles:?}"
    );
    assert!(
        panel
            .listed_sections()
            .contains(&postio_ui::settings::Section::Keyboard),
        "a command found keeps its page listed"
    );

    panel.search_field().set_text("shortcuts");
    pump();
    assert_eq!(
        rows(&panel).len(),
        every,
        "the page's own name lists every command"
    );

    window.destroy();
}

pub fn the_key_a_rebind_changes_comes_first_and_its_alternates_follow_it() {
    let Some((window, panel)) = panel_with_text("") else {
        return;
    };
    panel.show_section(postio_ui::settings::Section::Keyboard);
    pump();

    let next = row_for(&panel, "Next message");
    let at = |widget: &gtk::Widget| {
        widget
            .compute_point(&next, &gtk::graphene::Point::zero())
            .expect("laid out in the row")
            .x()
    };
    let keycap = rebind_button_in(&next).upcast::<gtk::Widget>();
    let also = collect(next.upcast_ref(), "postio-settings-keys-also")
        .into_iter()
        .find_map(|w| w.downcast::<gtk::Label>().ok())
        .expect("the alternates are introduced");
    let down = collect(next.upcast_ref(), "postio-settings-keys-column")
        .iter()
        .flat_map(|column| collect(column, "postio-keyhint"))
        .next()
        .expect("Down is drawn");
    assert_eq!(also.text(), "also");
    assert!(
        at(&keycap) < at(also.upcast_ref()) && at(also.upcast_ref()) < at(&down),
        "j, then also Down"
    );
    let previous = rebind_button_in(&row_for(&panel, "Previous message"));
    assert_eq!(
        at(&keycap),
        previous
            .compute_point(&next, &gtk::graphene::Point::zero())
            .unwrap()
            .x(),
        "the keys a rebind changes stay in one column"
    );

    window.destroy();
}

pub fn backspace_on_a_changed_key_resets_it_and_the_reset_wears_backspace() {
    let Some((window, panel)) = panel_with_text("[keys]\nnext_message = \"q\"\n") else {
        return;
    };

    let row = row_for(&panel, "Next message");
    let reset = button_in(&row, "postio-settings-keys-reset");
    let worn: Vec<String> = collect(reset.upcast_ref(), "postio-keyhint")
        .into_iter()
        .filter_map(|w| w.downcast::<gtk::Label>().ok())
        .map(|label| label.text().to_string())
        .collect();
    assert_eq!(worn, ["Backspace"], "the reset says its key");

    rebind_button_in(&row).grab_focus();
    panel.test_press_on_focus(gdk::Key::BackSpace, gdk::ModifierType::empty());
    pump();

    assert_eq!(binding_in(&row_for(&panel, "Next message")), "j");
    assert!(!panel.text().contains("next_message"), "{}", panel.text());

    window.destroy();
}

pub fn a_held_first_key_still_says_escape_cancels() {
    let Some((window, panel)) = panel_with_text("") else {
        return;
    };

    rebind_button_in(&row_for(&panel, "Next message")).emit_clicked();
    pump();
    press(&panel, "q");

    let note = note_in(&row_for(&panel, "Next message")).unwrap_or_default();
    assert!(note.contains("Escape cancels"), "{note}");

    window.destroy();
}

pub fn the_footer_says_valid_once() {
    let Some((window, panel)) = panel_with_text("") else {
        return;
    };

    let line = collect(panel.upcast_ref(), "postio-settings-footer")
        .into_iter()
        .find_map(|w| w.downcast::<gtk::Label>().ok())
        .expect("the footer's line")
        .text()
        .to_string();
    assert!(
        line.starts_with("parsed in") && !line.contains("valid") && !line.contains("applied live"),
        "the chip says valid and the target says applied live: {line}"
    );

    window.destroy();
}

fn press(panel: &SettingsPanel, chord: &str) {
    let chord: postio_ui::keymap::Chord = chord.parse().expect("a chord");
    let mut state = gdk::ModifierType::empty();
    if chord.modifiers.contains(postio_ui::keymap::Modifiers::CTRL) {
        state |= gdk::ModifierType::CONTROL_MASK;
    }
    let key = gdk::Key::from_name(chord.key.keysym_name()).expect("a keysym");
    panel.test_capture_key(key, state);
    pump();
}

fn panel_with_text(text: &str) -> Option<(gtk::Window, SettingsPanel)> {
    if adw::init().is_err() || gdk::Display::default().is_none() {
        eprintln!("skipping: no display (see scripts/test-headless.sh --status)");
        return None;
    }
    let display = gdk::Display::default().unwrap();
    fonts::install().expect("the embedded fonts should install");
    style::install(&display);

    let panel = SettingsPanel::new();
    let window = gtk::Window::new();
    style::track(&window);
    window.set_child(Some(&panel));
    window.present();
    panel.set_text(text);
    pump();
    Some((window, panel))
}

fn pump() {
    let context = glib::MainContext::default();
    while context.iteration(false) {}
}

fn rows(panel: &SettingsPanel) -> Vec<gtk::ListBoxRow> {
    collect(
        panel.upcast_ref::<gtk::Widget>(),
        "postio-settings-keys-row",
    )
    .into_iter()
    .filter_map(|w| w.downcast().ok())
    .collect()
}

fn row_for(panel: &SettingsPanel, title: &str) -> gtk::ListBoxRow {
    rows(panel)
        .into_iter()
        .find(|row| title_in(row) == title)
        .unwrap_or_else(|| panic!("no row for `{title}`"))
}

fn title_in(row: &gtk::ListBoxRow) -> String {
    collect(
        row.upcast_ref::<gtk::Widget>(),
        "postio-settings-keys-title",
    )
    .into_iter()
    .find_map(|w| w.downcast::<gtk::Label>().ok())
    .map(|label| label.text().to_string())
    .expect("every keys row has a title label")
}

fn binding_in(row: &gtk::ListBoxRow) -> String {
    rebind_button_in(row)
        .label()
        .map(|label| label.to_string())
        .expect("every keys row has a keycap")
}

fn note_in(row: &gtk::ListBoxRow) -> Option<String> {
    collect(row.upcast_ref::<gtk::Widget>(), "postio-settings-keys-note")
        .into_iter()
        .find_map(|w| w.downcast::<gtk::Label>().ok())
        .filter(|label| label.is_visible())
        .map(|label| label.text().to_string())
}

fn rebind_button_in(row: &gtk::ListBoxRow) -> gtk::Button {
    collect(
        row.upcast_ref::<gtk::Widget>(),
        "postio-settings-keys-binding",
    )
    .into_iter()
    .find_map(|w| w.downcast::<gtk::Button>().ok())
    .expect("every keys row has a keycap to press")
}

fn button_in(row: &gtk::ListBoxRow, class: &str) -> gtk::Button {
    collect(row.upcast_ref::<gtk::Widget>(), class)
        .into_iter()
        .find_map(|w| w.downcast::<gtk::Button>().ok())
        .unwrap_or_else(|| panic!("no `{class}` button in the row"))
}
