use gtk::prelude::*;
use gtk::{gdk, glib};
use postio_core::CommandId;
use postio_widgets::composer::surface::ComposerSurface;
use postio_widgets::storyboard::deliver::drain;
use serde::Deserialize;

use super::composer_native_input::{Shown, shown};

const TABLE: &str = include_str!("../../../postio-ui/tests/data/composer-conformance.toml");

#[derive(Deserialize)]
struct Table {
    case: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    start: Option<String>,
    steps: Vec<Step>,
    expect: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Step {
    Text(String),
    Key(String),
    Command(String),
    Mark(String),
    Commit(String),
}

fn chord(spelled: &str) -> (gdk::Key, gdk::ModifierType) {
    let (held, name) = spelled.rsplit_once('+').unwrap_or(("", spelled));
    let mut state = gdk::ModifierType::empty();
    for modifier in held.split('+').filter(|m| !m.is_empty()) {
        state |= match modifier {
            "shift" => gdk::ModifierType::SHIFT_MASK,
            "ctrl" => gdk::ModifierType::CONTROL_MASK,
            "alt" => gdk::ModifierType::ALT_MASK,
            other => panic!("{other}: no modifier"),
        };
    }
    let key = gdk::Key::from_name(name).unwrap_or_else(|| panic!("{name}: no key"));
    (key, state)
}

fn input_method(shown: &Shown) -> gtk::IMContext {
    shown
        .surface
        .view()
        .observe_controllers()
        .iter::<glib::Object>()
        .filter_map(Result::ok)
        .filter_map(|c| c.downcast::<gtk::EventControllerKey>().ok())
        .find_map(|keys| keys.im_context())
        .expect("the view's own input method")
}

fn play(case: &Case) -> Shown {
    let shown = shown(postio_body::parse(
        case.start.as_deref().unwrap_or("<p></p>"),
    ));
    let buffer = shown.surface.view().buffer();
    buffer.place_cursor(&buffer.end_iter());
    drain();
    let view = shown.surface.view().clone();
    for step in &case.steps {
        match step {
            Step::Text(text) => {
                for c in text.chars() {
                    shown.type_text(&c.to_string());
                }
            }
            Step::Key(spelled) => {
                let (key, state) = chord(spelled);
                shown.press(key, state);
            }
            Step::Command(id) => {
                let id: CommandId = id.parse().unwrap_or_else(|_| panic!("{id}: no command"));
                assert!(shown.surface.command(id), "{id}: not a composer edit");
                drain();
            }
            Step::Mark(text) => {
                view.emit_by_name::<()>("preedit-changed", &[text]);
                drain();
            }
            Step::Commit(text) => {
                input_method(&shown).emit_by_name::<()>("commit", &[text]);
                view.emit_by_name::<()>("preedit-changed", &[&""]);
                drain();
            }
        }
    }
    shown
}

pub fn every_script_in_the_conformance_table_leaves_its_draft_on_the_text_view() {
    let table: Table = toml::from_str(TABLE).expect("the table parses");
    assert!(!table.case.is_empty());
    let mut failures = Vec::new();
    for case in &table.case {
        let shown = play(case);
        let made = shown.surface.document().to_html();
        if made != case.expect {
            failures.push(format!(
                "{}:\n  made   {made}\n  wanted {}",
                case.name, case.expect
            ));
        }
        let projected = postio_body::project(&shown.surface.document(), None).text();
        if shown.text() != projected {
            failures.push(format!(
                "{}: the buffer {:?} drifted from the projection {projected:?}",
                case.name,
                shown.text()
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
