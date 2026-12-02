use gtk::prelude::*;
use postio_body::{Block, Language};
use postio_core::CommandId;
use postio_model::ids::AccountId;
use postio_model::{Draft, MessageBody};
use postio_ui::format_picker::{LANGUAGE_ACTS_ON, LANGUAGE_REFUSED, LANGUAGE_TITLE};
use postio_widgets::composer::Composer;
use postio_widgets::storyboard::deliver::drain;

use crate::support_compose::{Window, composer};

fn opened(window: &Window, html: &str) -> Composer {
    window.present();
    let composer = composer::install(window);
    let mut draft = Draft::new(AccountId::new(1));
    draft.body = MessageBody {
        text: None,
        html: Some(html.to_owned()),
    };
    composer.open(draft);
    composer.test_focus_field(postio_widgets::composer::Field::Body);
    drain();
    composer
}

fn language(composer: &Composer) -> Option<Option<Language>> {
    composer
        .document()
        .blocks
        .iter()
        .find_map(|block| match block {
            Block::Code { language, .. } => Some(language.clone()),
            _ => None,
        })
}

fn named(composer: &Composer, typed: &str) {
    composer.dispatch(CommandId::CodeLanguage);
    drain();
    let picker = composer.open_picker().expect("the language picker opened");
    picker.entry().set_text(typed);
    picker.entry().emit_activate();
    drain();
}

pub fn the_code_language_picker_names_the_block_and_keeps_the_last_four() {
    let window = Window::default();
    let composer = opened(&window, "<p>prose</p><pre><code>let x = 1;</code></pre>");
    composer.test_select_body(1, 2, 2);

    composer.dispatch(CommandId::CodeLanguage);
    drain();
    let picker = composer.open_picker().expect("mod+alt+C opened a picker");
    let texts = picker.texts();
    assert!(texts.iter().any(|t| t == LANGUAGE_TITLE), "{texts:?}");
    assert!(texts.iter().any(|t| t == LANGUAGE_ACTS_ON), "{texts:?}");
    assert!(
        texts
            .iter()
            .any(|t| t == postio_ui::format_picker::LANGUAGE_NONE_YET),
        "no recent language yet says what to do, never a blank list: {texts:?}"
    );
    picker.entry().set_text("c sharp");
    picker.entry().emit_activate();
    drain();
    assert!(picker.is_open(), "a refused word keeps the picker");
    assert!(
        picker.texts().iter().any(|t| t == LANGUAGE_REFUSED),
        "{:?}",
        picker.texts()
    );
    assert_eq!(language(&composer), Some(None), "nothing changed");
    picker.command(CommandId::Back);
    drain();

    named(&composer, "python");
    assert_eq!(language(&composer), Some(Language::parse("python")));
    assert!(
        composer.open_picker().is_none(),
        "naming it closed the picker"
    );
    named(&composer, "rust");
    assert_eq!(language(&composer), Some(Language::parse("rust")));

    composer.dispatch(CommandId::CodeLanguage);
    drain();
    let picker = composer.open_picker().expect("the picker again");
    let texts = picker.texts();
    let rust = texts.iter().position(|t| t == "rust");
    let python = texts.iter().position(|t| t == "python");
    assert!(rust < python && rust.is_some(), "newest first: {texts:?}");
    picker.command(CommandId::PickerChoose2);
    drain();
    assert_eq!(
        language(&composer),
        Some(Language::parse("python")),
        "2 is the second"
    );

    composer.test_select_body(0, 1, 1);
    composer.dispatch(CommandId::CodeLanguage);
    drain();
    assert!(
        composer.open_picker().is_none(),
        "prose has no language to pick"
    );
}
