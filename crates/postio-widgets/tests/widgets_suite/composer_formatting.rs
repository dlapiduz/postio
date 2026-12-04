use gtk::prelude::*;
use postio_body::{Block, Document, Inline};
use postio_core::CommandId;
use postio_model::ids::AccountId;
use postio_model::{Draft, MessageBody};
use postio_widgets::composer::Composer;
use postio_widgets::storyboard::deliver::drain;

use crate::support_compose::{Window, composer};

fn native(window: &Window) -> Composer {
    window.present();
    let composer = composer::install(window);
    let mut draft = Draft::new(AccountId::new(1));
    draft.body = MessageBody {
        text: Some(String::new()),
        html: None,
    };
    composer.open(draft);
    composer.test_focus_field(postio_widgets::composer::Field::Body);
    drain();
    composer
}

fn typed(composer: &Composer, text: &str) -> Vec<Inline> {
    composer.test_set_body(text);
    drain();
    match composer.document().blocks.first() {
        Some(Block::Paragraph(inlines)) => inlines.clone(),
        other => panic!("{text:?} left {other:?}"),
    }
}

fn t(s: &str) -> Inline {
    Inline::Text(s.to_owned())
}

pub fn typed_inline_sequences_become_their_marks() {
    let window = Window::default();
    let composer = native(&window);

    assert_eq!(
        typed(&composer, "~~gone~~"),
        [Inline::Strikethrough(vec![t("gone")])],
        "no tilde remains"
    );
    let sent = composer.draft().body;
    assert!(
        sent.text
            .as_deref()
            .is_some_and(|text| text.contains("~~gone~~")),
        "the plain text reads the Markdown: {:?}",
        sent.text
    );

    assert_eq!(
        typed(&composer, "`make check`"),
        [Inline::Code("make check".into())]
    );
    let view = composer
        .test_body_widget()
        .downcast::<gtk::TextView>()
        .unwrap();
    let buffer = view.buffer();
    for at in [5, 12] {
        buffer.place_cursor(&buffer.iter_at_offset(at));
        buffer.insert_interactive_at_cursor("**", true);
        drain();
    }
    assert_eq!(
        composer.document().blocks,
        [Block::Paragraph(vec![Inline::Code(
            "make **check**".into()
        )])],
        "`**` typed inside inline code stays two asterisks"
    );
    assert_eq!(
        typed(&composer, "snake_case_name"),
        [t("snake_case_name")],
        "`_` neither opens nor closes inside a word"
    );
    assert_eq!(
        typed(&composer, "2 * 3 * 4"),
        [t("2 * 3 * 4")],
        "a spaced asterisk is arithmetic"
    );

    assert_eq!(
        typed(&composer, "[plan](javascript:alert(1))"),
        [t("[plan](javascript:alert(1))")],
        "a script address stays literal"
    );
    let html = composer.draft().body.html.unwrap_or_default();
    assert!(!html.contains("javascript"), "{html}");
    window.close();
}

pub fn a_typed_address_becomes_a_link_and_one_undo_leaves_the_words() {
    let window = Window::default();
    let composer = native(&window);
    let inlines = typed(&composer, "see https://example.com/plan ");
    assert!(
        matches!(&inlines[..], [Inline::Text(_), Inline::Link { href, .. }, Inline::Text(_)]
            if href.as_str() == "https://example.com/plan"),
        "{inlines:?}"
    );
    composer.test_undo();
    drain();
    assert_eq!(
        composer.document().blocks,
        [Block::Paragraph(vec![t("see https://example.com/plan ")])],
        "one undo leaves it as plain words"
    );
    window.close();
}

pub fn strikethrough_and_inline_code_mark_the_selection() {
    let window = Window::default();
    let composer = native(&window);
    typed(&composer, "one two");
    let view = composer
        .test_body_widget()
        .downcast::<gtk::TextView>()
        .unwrap();
    let buffer = view.buffer();
    buffer.select_range(&buffer.iter_at_offset(0), &buffer.iter_at_offset(3));
    composer.dispatch(CommandId::Strikethrough);
    drain();
    assert_eq!(
        composer.document(),
        Document {
            blocks: vec![Block::Paragraph(vec![
                Inline::Strikethrough(vec![t("one")]),
                t(" two"),
            ])]
        }
    );
    assert!(
        !composer.status().contains("Markdown view"),
        "no refusal: {:?}",
        composer.status()
    );
    assert!(
        composer.marks_lit().contains(&"strikethrough"),
        "the toolbar's Strikethrough button shows it is in force: {:?}",
        composer.marks_lit()
    );

    composer.test_select_body(1, 1, 4);
    composer.dispatch(CommandId::InlineCode);
    drain();
    assert_eq!(
        composer.document().blocks,
        [Block::Paragraph(vec![
            Inline::Strikethrough(vec![t("one")]),
            t(" "),
            Inline::Code("two".into()),
        ])]
    );
    window.close();
}

pub fn a_backslash_keeps_the_marker_after_it_literal() {
    let window = Window::default();
    let composer = native(&window);
    assert_eq!(
        typed(&composer, "\\*not italic\\*"),
        [t("*not italic*")],
        "no backslashes and no italics"
    );
    let view = composer
        .test_body_widget()
        .downcast::<gtk::TextView>()
        .unwrap();
    let buffer = view.buffer();
    buffer.place_cursor(&buffer.start_iter());
    buffer.insert_interactive_at_cursor("so ", true);
    drain();
    buffer.place_cursor(&buffer.end_iter());
    buffer.insert_interactive_at_cursor("*", true);
    drain();
    assert_eq!(
        composer.document().blocks,
        [Block::Paragraph(vec![t("so *not italic**")])],
        "a later `*` pairs with neither escaped one, after an edit before them"
    );
    window.close();
}

pub fn shift_return_runs_line_break_in_both_views() {
    let window = Window::default();
    let composer = native(&window);
    typed(&composer, "one two");
    let view = composer
        .test_body_widget()
        .downcast::<gtk::TextView>()
        .unwrap();
    let buffer = view.buffer();
    buffer.place_cursor(&buffer.iter_at_offset(3));
    postio_widgets::storyboard::deliver::deliver(
        window.gtk(),
        gtk::gdk::Key::Return,
        gtk::gdk::ModifierType::SHIFT_MASK,
    );
    drain();
    assert_eq!(
        composer.document().blocks,
        [Block::Paragraph(vec![t("one"), Inline::Break, t(" two")])],
        "one paragraph, broken where the caret was"
    );

    composer.dispatch(CommandId::ToggleMarkdownSource);
    crate::support_compose::settle_until("the Markdown view", || {
        composer.test_source_text().is_some()
    });
    let source = composer.test_source_text().expect("the Markdown view");
    let end = source.len();
    composer.test_source_select(end, end);
    composer.dispatch(CommandId::LineBreak);
    drain();
    assert_eq!(
        composer.test_source_text().as_deref(),
        Some(format!("{source}\\\n").as_str()),
        "the Markdown view writes the break it reads"
    );
}

pub fn the_rich_view_runs_its_block_commands() {
    use postio_body::{HeadingLevel, ListKind, Task};
    let heading = |level| {
        Some(Block::Heading {
            level,
            inlines: vec![t("words")],
        })
    };
    for (command, wanted) in [
        (CommandId::Heading2, heading(HeadingLevel::Two)),
        (CommandId::Heading6, heading(HeadingLevel::Six)),
        (
            CommandId::CodeBlock,
            Some(Block::Code {
                language: None,
                text: "words".into(),
            }),
        ),
        (
            CommandId::TaskList,
            Some(Block::List {
                kind: ListKind::Bullet,
                items: vec![postio_body::ListItem {
                    task: Some(Task::Open),
                    blocks: vec![Block::Paragraph(vec![t("words")])],
                }],
            }),
        ),
        (CommandId::Divider, None),
    ] {
        let window = Window::default();
        let composer = native(&window);
        typed(&composer, "words");
        composer.dispatch(command);
        drain();
        let blocks = composer.document().blocks;
        match wanted {
            Some(block) => assert_eq!(blocks.first(), Some(&block), "{command:?}"),
            None => assert!(blocks.contains(&Block::Rule), "{command:?}: {blocks:?}"),
        }
        assert!(
            !composer.status().contains("Markdown view"),
            "{command:?} refused: {:?}",
            composer.status()
        );
    }
}

pub fn normal_text_and_clear_formatting_undo_a_heading_and_a_mark() {
    let window = Window::default();
    let composer = native(&window);
    typed(&composer, "words");
    composer.dispatch(CommandId::Heading2);
    drain();
    composer.dispatch(CommandId::NormalText);
    drain();
    assert_eq!(
        composer.document().blocks,
        [Block::Paragraph(vec![t("words")])]
    );
    composer.dispatch(CommandId::Bold);
    drain();
    let view = composer
        .test_body_widget()
        .downcast::<gtk::TextView>()
        .unwrap();
    let buffer = view.buffer();
    buffer.select_range(&buffer.iter_at_offset(0), &buffer.iter_at_offset(5));
    composer.dispatch(CommandId::Bold);
    drain();
    assert_eq!(
        composer.document().blocks,
        [Block::Paragraph(vec![Inline::Strong(vec![t("words")])])],
        "bold before it is cleared"
    );
    composer.dispatch(CommandId::ClearFormatting);
    drain();
    assert_eq!(
        composer.document().blocks,
        [Block::Paragraph(vec![t("words")])]
    );
    assert!(
        !composer.status().contains("Markdown view"),
        "{:?}",
        composer.status()
    );
}
