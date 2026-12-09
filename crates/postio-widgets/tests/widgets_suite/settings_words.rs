use std::cell::RefCell;
use std::rc::Rc;

use crate::support_compose::{fonts, style};
use crate::support_reader::collect;
use gtk::gdk;
use gtk::prelude::*;
use postio_client::protocol::{ProposedRule, RulesProposal};
use postio_widgets::settings::{RulesInWords, Section, SettingsPanel};

pub fn a_sentence_shows_its_rules_in_words_and_only_return_saves_them() {
    if adw::init().is_err() || gdk::Display::default().is_none() {
        eprintln!("skipping: no display (see scripts/test-headless.sh --status)");
        return;
    }
    let display = gdk::Display::default().unwrap();
    fonts::install().expect("the embedded fonts should install");
    style::install(&display);
    let panel = SettingsPanel::new();
    let window = gtk::Window::new();
    style::track(&window);
    window.set_child(Some(&panel));
    window.present();
    panel.set_text("[focus]\nfiltering = true\n");
    let written: Rc<RefCell<Vec<bool>>> = Rc::default();
    let log = written.clone();
    panel.connect_rules_in_words(RulesInWords {
        ask: Box::new(|_, shown| {
            shown(Ok(Some(RulesProposal {
                rules: vec![ProposedRule::Keep("@shop.example.com".to_owned())],
                matches: vec![None],
            })));
        }),
        save: Box::new(move |_, saving| log.borrow_mut().push(saving)),
    });
    panel.show_section(Section::Filtering);
    pump();

    let entry = only::<gtk::Entry>(&panel, "postio-settings-filtering-words");
    entry.set_text("never filter the shop");
    entry.emit_activate();
    pump();
    assert!(
        texts(&panel).contains(&"Never filter mail from everyone at shop.example.com".to_owned()),
        "{:?}",
        texts(&panel)
    );
    assert!(
        written.borrow().is_empty(),
        "nothing is saved before Return"
    );

    entry.emit_activate();
    pump();
    assert_eq!(*written.borrow(), [true], "Return saves");

    only::<gtk::Button>(&panel, "postio-settings-filtering-words-undo").emit_clicked();
    pump();
    assert_eq!(*written.borrow(), [true, false], "one undo takes it back");
    window.destroy();
}

fn pump() {
    let context = glib::MainContext::default();
    while context.iteration(false) {}
}

fn only<T: IsA<gtk::Widget>>(panel: &SettingsPanel, class: &str) -> T {
    collect(panel.upcast_ref::<gtk::Widget>(), class)
        .into_iter()
        .find_map(|widget| widget.downcast::<T>().ok())
        .unwrap_or_else(|| panic!("no {class}"))
}

fn texts(panel: &SettingsPanel) -> Vec<String> {
    collect(
        panel.upcast_ref::<gtk::Widget>(),
        "postio-settings-filtering-words-rule",
    )
    .into_iter()
    .filter_map(|widget| widget.downcast::<gtk::Label>().ok())
    .map(|label| label.label().to_string())
    .collect()
}
