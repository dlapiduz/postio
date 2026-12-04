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

fn formatting(composer: &Composer) -> std::rc::Rc<postio_widgets::widgets::pickers::Picker> {
    composer.dispatch(CommandId::Formatting);
    drain();
    let picker = composer
        .open_picker()
        .expect("mod+alt+f opened the formatting picker");
    let deadline = std::time::Instant::now() + postio_test_support::patience();
    while !picker.is_shown() && std::time::Instant::now() < deadline {
        gtk::glib::MainContext::default().iteration(true);
    }
    assert!(picker.is_shown(), "the formatting picker was never drawn");
    picker
}

pub fn the_formatting_picker_names_the_paragraph_and_its_digits_choose_the_level() {
    let window = Window::default();
    let composer = opened(&window, "<p>Plan</p>");
    composer.test_select_body(0, 2, 2);

    let picker = formatting(&composer);
    let texts = picker.texts();
    for said in [
        "Formatting",
        "Paragraph",
        "Text",
        "Lists",
        "Blocks",
        "Strikethrough",
        "~~text~~",
    ] {
        assert!(texts.iter().any(|t| t == said), "{said:?} in {texts:?}");
    }
    assert!(
        texts.iter().any(|t| t == "\u{2713}"),
        "Normal text is in force and checked: {texts:?}"
    );
    let bold = postio_ui::hints::short(
        &postio_ui::hints::key(postio_core::Keymap::defaults(), CommandId::Bold).unwrap(),
    );
    assert!(
        texts.contains(&bold),
        "each row teaches its key, {bold:?}: {texts:?}"
    );
    picker.command(CommandId::Back);
    drain();
    assert!(composer.open_picker().is_none(), "Esc closes it");
    assert_eq!(
        composer.document().blocks,
        [Block::Paragraph(vec![postio_body::Inline::Text(
            "Plan".into()
        )])],
        "and changes nothing"
    );

    let picker = formatting(&composer);
    picker.command(CommandId::PickerChoose2);
    drain();
    assert!(composer.open_picker().is_none(), "choosing closes it");
    assert!(
        matches!(
            composer.document().blocks[0],
            Block::Heading {
                level: postio_body::HeadingLevel::Two,
                ..
            }
        ),
        "2 is Heading 2: {:?}",
        composer.document().blocks
    );
}

pub fn the_formatting_picker_filters_says_when_nothing_matches_and_runs_a_chord() {
    let window = Window::default();
    let composer = opened(&window, "<p>Plan</p>");
    composer.test_select_body(0, 0, 4);

    let picker = formatting(&composer);
    picker.entry().set_text("str");
    drain();
    let texts = picker.texts();
    assert!(texts.iter().any(|t| t == "Strikethrough"), "{texts:?}");
    assert!(
        !texts.iter().any(|t| t == "Bold"),
        "the filter leaves Bold out: {texts:?}"
    );
    picker.entry().set_text("xyz");
    drain();
    assert!(
        picker
            .texts()
            .iter()
            .any(|t| t == "No formatting called \u{201c}xyz\u{201d}"),
        "{:?}",
        picker.texts()
    );
    picker.entry().set_text("");
    drain();
    assert!(picker.press(gtk::gdk::Key::b, gtk::gdk::ModifierType::CONTROL_MASK));
    drain();
    assert!(
        composer.open_picker().is_none(),
        "a formatting chord runs and closes"
    );
    assert_eq!(
        composer.document().blocks,
        [Block::Paragraph(vec![postio_body::Inline::Strong(vec![
            postio_body::Inline::Text("Plan".into())
        ])])]
    );
}

pub fn the_toolbar_ends_with_formatting_and_teaches_the_new_marks() {
    let window = Window::default();
    let composer = opened(&window, "<p>Plan</p>");
    let toolbar = crate::support_compose::find(composer.upcast_ref(), "postio-compose-toolbar")
        .expect("a toolbar");
    fn classes(widget: &gtk::Widget, out: &mut Vec<String>) {
        out.extend(
            widget
                .css_classes()
                .iter()
                .map(|class| class.to_string())
                .filter(|class| class.starts_with("postio-toolbar-")),
        );
        let mut child = widget.first_child();
        while let Some(current) = child {
            classes(&current, out);
            child = current.next_sibling();
        }
    }
    let mut order = Vec::new();
    classes(&toolbar, &mut order);
    let position = |class: &str| {
        order
            .iter()
            .position(|c| c == class)
            .unwrap_or_else(|| panic!("{class} in {order:?}"))
    };
    assert!(position("postio-toolbar-strikethrough") == position("postio-toolbar-italic") + 1);
    assert!(position("postio-toolbar-task-list") == position("postio-toolbar-numbered-list") + 1);
    assert!(position("postio-toolbar-inline-code") == position("postio-toolbar-quote-block") + 1);
    assert!(position("postio-toolbar-formatting") > position("postio-toolbar-image"));
    let button = crate::support_compose::find(&toolbar, "postio-toolbar-formatting")
        .unwrap()
        .downcast::<gtk::Button>()
        .unwrap();
    button.emit_clicked();
    drain();
    assert!(
        composer.open_picker().is_some(),
        "the button opens the picker"
    );
}

pub fn the_formatting_picker_opens_on_the_checked_block_so_return_runs_what_is_seen() {
    let window = Window::default();
    let composer = opened(&window, "<h2>Plan</h2>");
    composer.test_select_body(0, 2, 2);
    let picker = formatting(&composer);
    drain();
    assert_eq!(
        picker.selected_name().as_deref(),
        Some("Heading 2"),
        "the highlight is on the checked block row it scrolled to"
    );
}

fn table_of(composer: &Composer) -> postio_body::Table {
    composer
        .document()
        .blocks
        .into_iter()
        .find_map(|block| match block {
            Block::Table(table) => Some(table),
            _ => None,
        })
        .expect("a table")
}

pub fn table_inside_a_table_opens_its_picker_where_3_then_c_adds_and_centres_a_column() {
    use gtk::gdk;
    let window = Window::default();
    let composer = opened(&window, "<p></p>");
    composer.dispatch(CommandId::Table);
    drain();
    assert!(
        composer.open_picker().is_none(),
        "outside a table, table makes one"
    );
    assert_eq!(table_of(&composer).width(), 2);

    composer.dispatch(CommandId::Table);
    drain();
    let picker = composer
        .open_picker()
        .expect("table inside a table opened the table picker");
    let texts = picker.texts();
    for said in [
        "Table",
        "Header, column 1",
        "Add row below",
        "1",
        "Delete table",
    ] {
        assert!(texts.iter().any(|t| t == said), "{said:?} in {texts:?}");
    }
    let mut stack: Vec<gtk::Widget> = picker.popover().child().into_iter().collect();
    let mut details = 0;
    while let Some(widget) = stack.pop() {
        details += usize::from(widget.has_css_class("postio-picker-detail"));
        stack.extend(std::iter::successors(widget.first_child(), |w| {
            w.next_sibling()
        }));
    }
    assert_eq!(details, 0, "each row shows its key once, in its key cap");
    assert!(picker.press(gdk::Key::_3, gdk::ModifierType::empty()));
    drain();
    assert!(
        composer.open_picker().is_none(),
        "3 ran and closed the picker"
    );
    assert_eq!(table_of(&composer).width(), 3, "a column was added");

    composer.dispatch(CommandId::Table);
    drain();
    let picker = composer.open_picker().expect("the picker again");
    assert!(
        picker.texts().iter().any(|t| t == "Header, column 2"),
        "the caret went to the new column"
    );
    assert!(picker.press(gdk::Key::c, gdk::ModifierType::empty()));
    drain();
    assert_eq!(
        table_of(&composer).alignments(),
        [
            postio_body::Alignment::None,
            postio_body::Alignment::Center,
            postio_body::Alignment::None
        ],
        "c centred the new column"
    );
    composer.dispatch(CommandId::Table);
    drain();
    let picker = composer.open_picker().expect("the picker a third time");
    assert_eq!(
        picker.selected_name().as_deref(),
        Some("Align column center"),
        "it opens on the alignment in force, so pressing it again reads as clearing it"
    );
    assert!(
        picker.texts().iter().any(|t| t == "\u{2713}"),
        "and checks it"
    );
}
