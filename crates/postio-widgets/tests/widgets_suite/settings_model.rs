use crate::support_compose::{fonts, style};
use crate::support_reader::collect;
use gtk::gdk;
use gtk::prelude::*;
use postio_ui::model_settings as words;
use postio_widgets::settings::{Section, SettingsPanel};

const SAMPLE: &str = "\
[focus.model]
endpoint = \"http://127.0.0.1:11434/v1\"
model = \"llama\"
needs_action = false

[sync]
notify = false
";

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
    panel.show_section(Section::Model);
    pump();
    Some((window, panel))
}

fn pump() {
    let context = glib::MainContext::default();
    while context.iteration(false) {}
}

fn segments(panel: &SettingsPanel) -> Vec<gtk::ToggleButton> {
    let in_root = |root: &gtk::Widget| -> Vec<gtk::ToggleButton> {
        collect(root, "postio-segment")
            .into_iter()
            .filter_map(|widget| widget.downcast::<gtk::ToggleButton>().ok())
            .collect()
    };
    collect(panel.upcast_ref::<gtk::Widget>(), "postio-segmented")
        .iter()
        .map(in_root)
        .find(|buttons| {
            buttons.iter().any(|button| {
                button
                    .label()
                    .is_some_and(|text| text == "Your own runtime")
            })
        })
        .expect("the Model choice")
}

fn entry(panel: &SettingsPanel, class: &str) -> gtk::Entry {
    collect(panel.upcast_ref::<gtk::Widget>(), class)
        .into_iter()
        .find_map(|widget| widget.downcast::<gtk::Entry>().ok())
        .unwrap_or_else(|| panic!("no field {class}"))
}

fn shown(panel: &SettingsPanel, class: &str) -> Vec<String> {
    collect(panel.upcast_ref::<gtk::Widget>(), class)
        .into_iter()
        .filter_map(|widget| widget.downcast::<gtk::Label>().ok())
        .filter(|label| label.is_visible() && !label.text().is_empty())
        .map(|label| label.text().to_string())
        .collect()
}

pub fn the_gtk_app_offers_none_and_your_own_runtime_and_shows_the_file() {
    let Some((window, panel)) = panel_with_text(SAMPLE) else {
        return;
    };
    let labels: Vec<String> = segments(&panel)
        .iter()
        .filter_map(|button| button.label().map(|text| text.to_string()))
        .collect();
    assert_eq!(labels, ["None", "Your own runtime"]);
    assert!(segments(&panel)[1].is_active());
    assert_eq!(
        shown(&panel, "postio-settings-model-said"),
        [words::Choice::Runtime.description()]
    );
    assert_eq!(
        entry(&panel, "postio-settings-model-endpoint").text(),
        "http://127.0.0.1:11434/v1"
    );
    assert_eq!(entry(&panel, "postio-settings-model-name").text(), "llama");
    window.destroy();
}

pub fn choosing_none_removes_the_model_table_and_leaves_the_rest() {
    let Some((window, panel)) = panel_with_text(SAMPLE) else {
        return;
    };
    segments(&panel)[0].set_active(true);
    pump();
    assert_eq!(panel.text(), "\n[sync]\nnotify = false\n");
    assert_eq!(
        shown(&panel, "postio-settings-model-said"),
        [words::Choice::None.description()]
    );
    window.destroy();
}

pub fn a_runtime_is_written_on_return_and_another_computer_is_refused_in_words() {
    let Some((window, panel)) = panel_with_text("[sync]\nnotify = false\n") else {
        return;
    };
    segments(&panel)[1].set_active(true);
    pump();
    let endpoint = entry(&panel, "postio-settings-model-endpoint");
    let model = entry(&panel, "postio-settings-model-name");
    endpoint.set_text("http://model.example.com/v1");
    model.set_text("qwen");
    endpoint.emit_activate();
    pump();
    assert_eq!(
        panel.text(),
        "[sync]\nnotify = false\n",
        "nothing is written"
    );
    assert_eq!(
        shown(&panel, "postio-settings-model-problem"),
        [
            "the model must run on this computer: `model.example.com` is not this computer; use a \
          loopback address (127.0.0.1 or [::1]), localhost, or a local socket"
        ]
    );

    endpoint.set_text("http://localhost:8080/v1");
    endpoint.emit_activate();
    pump();
    assert_eq!(
        panel.text(),
        "[sync]\nnotify = false\n\n[focus.model]\nendpoint = \"http://localhost:8080/v1\"\nmodel = \"qwen\"\n"
    );
    assert_eq!(
        shown(&panel, "postio-settings-model-problem"),
        Vec::<String>::new()
    );
    window.destroy();
}

pub fn a_file_that_says_system_selects_nothing_and_says_why() {
    let Some((window, panel)) = panel_with_text("[focus.model]\nendpoint = \"system\"\n") else {
        return;
    };
    assert!(segments(&panel).iter().all(|button| !button.is_active()));
    assert_eq!(
        shown(&panel, "postio-settings-model-said"),
        [words::SYSTEM_ELSEWHERE]
    );
    window.destroy();
}

pub fn the_model_pane_says_why_filing_stopped_while_the_switch_is_on() {
    let on = SAMPLE.replace("needs_action = false", "filing = true");
    let Some((window, panel)) = panel_with_text(&on) else {
        return;
    };
    let class = "postio-settings-model-filing-stopped";
    assert!(shown(&panel, class).is_empty());
    panel.set_model_filing_stopped(true);
    pump();
    assert_eq!(
        shown(&panel, class),
        [
            "Filing by the model stopped because you corrected its filing. Turn Filing off and on to start it again."
        ]
    );
    panel.set_text(SAMPLE);
    pump();
    assert!(shown(&panel, class).is_empty(), "the switch is off");
    window.destroy();
}

pub fn the_model_pane_says_how_far_the_meaning_index_has_read_while_semantic_search_is_on() {
    let on = SAMPLE.replace("needs_action = false", "semantic_search = true");
    let Some((window, panel)) = panel_with_text(&on) else {
        return;
    };
    let class = "postio-settings-model-embedding";
    panel.set_embedding_progress(Some((12_400, 81_700)));
    pump();
    assert_eq!(shown(&panel, class), ["12,400 of 81,700 messages"]);
    panel.set_text(SAMPLE);
    pump();
    assert!(shown(&panel, class).is_empty(), "the switch is off");
    window.destroy();
}
