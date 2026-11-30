use gtk::prelude::*;
use postio_body::{Block, Document, HeadingLevel, Href, Inline, ListItem, ListKind};
use postio_widgets::composer::native::NativeSurface;
use postio_widgets::composer::surface::ComposerSurface;

fn t(s: &str) -> Inline {
    Inline::Text(s.to_owned())
}

pub(crate) fn surface(document: Document) -> NativeSurface {
    let surface = NativeSurface::new(std::rc::Rc::new(|_: &str| None));
    surface.load(document);
    surface
}

pub(crate) fn tags_at(surface: &NativeSurface, needle: &str) -> Vec<String> {
    let buffer = surface.view().buffer();
    let text = buffer.slice(&buffer.start_iter(), &buffer.end_iter(), true);
    let at = text
        .find(needle)
        .unwrap_or_else(|| panic!("{needle:?} is not in {text:?}"));
    let iter = buffer.iter_at_offset(text[..at].chars().count() as i32);
    let mut names: Vec<String> = iter
        .tags()
        .iter()
        .filter_map(|tag| tag.name().map(|n| n.to_string()))
        .filter(|name| name != "block-end")
        .collect();
    names.sort();
    names
}

pub fn each_block_and_mark_is_drawn_by_its_tag() {
    let href = Href::parse("https://example.com/").unwrap();
    let surface = surface(Document {
        blocks: vec![
            Block::Heading {
                level: HeadingLevel::One,
                inlines: vec![t("Plan")],
            },
            Block::List {
                kind: ListKind::Bullet,
                items: vec![ListItem::new(vec![
                    Block::Paragraph(vec![t("milk")]),
                    Block::List {
                        kind: ListKind::NUMBERED,
                        items: vec![ListItem::new(vec![Block::Paragraph(vec![t("oat")])])],
                    },
                ])],
            },
            Block::Quote(vec![Block::Paragraph(vec![t("said")])]),
            Block::Paragraph(vec![
                Inline::Strong(vec![t("bold")]),
                t(" "),
                Inline::Link {
                    href,
                    inlines: vec![t("site")],
                },
                t(" "),
                Inline::Code("f()".into()),
            ]),
        ],
    });
    assert_eq!(tags_at(&surface, "Plan"), ["heading-1"]);
    assert_eq!(
        tags_at(&surface, "\u{2022}"),
        ["list-1", "prefix"],
        "the bullet is drawn, not text"
    );
    assert_eq!(tags_at(&surface, "milk"), ["list-1"]);
    assert_eq!(
        tags_at(&surface, "1. "),
        ["list-2", "prefix"],
        "a nested list sits deeper"
    );
    assert_eq!(tags_at(&surface, "oat"), ["list-2"]);
    assert_eq!(tags_at(&surface, "said"), ["quote-1"]);
    assert_eq!(tags_at(&surface, "bold"), ["strong"]);
    assert_eq!(tags_at(&surface, "site"), ["link"]);
    assert_eq!(tags_at(&surface, "f()"), ["code"]);
}

pub fn the_reply_quote_is_one_unit_no_caret_enters() {
    let surface = surface(Document {
        blocks: vec![
            Block::Paragraph(vec![t("Thanks")]),
            Block::Quoted(postio_body::quote_of(
                None,
                "Earlier words from Ada",
                "quote",
            )),
        ],
    });
    assert_eq!(tags_at(&surface, "Earlier"), ["quoted"]);
    let buffer = surface.view().buffer();
    assert!(
        !buffer.iter_at_offset(10).can_insert(true),
        "the quote is not editable"
    );
}

fn space_below(surface: &NativeSurface, needle: &str) -> i32 {
    let buffer = surface.view().buffer();
    let text = buffer.slice(&buffer.start_iter(), &buffer.end_iter(), true);
    let at = text
        .find(needle)
        .unwrap_or_else(|| panic!("{needle:?} is not in {text:?}"));
    let mut line = buffer.iter_at_offset(text[..at].chars().count() as i32);
    line.set_line_offset(0);
    line.tags()
        .iter()
        .filter(|tag| tag.is_pixels_below_lines_set())
        .map(|tag| tag.pixels_below_lines())
        .max()
        .unwrap_or_else(|| surface.view().pixels_below_lines())
}

pub fn the_persons_words_stand_apart_from_the_reply_as_the_reader_spaces_paragraphs() {
    let surface = surface(Document {
        blocks: vec![
            Block::Paragraph(vec![t("Pasted below:")]),
            Block::List {
                kind: ListKind::Bullet,
                items: vec![
                    ListItem::new(vec![Block::Paragraph(vec![t("milk")])]),
                    ListItem::new(vec![Block::Paragraph(vec![t("oat")])]),
                ],
            },
            Block::Paragraph(vec![t("On 2026-06-02, Ada wrote:")]),
            Block::Quoted(postio_body::quote_of(None, "first\nsecond", "quote")),
        ],
    });
    let gap = 12;
    assert_eq!(space_below(&surface, "Pasted below:"), gap, "a paragraph");
    assert_eq!(space_below(&surface, "milk"), 0, "items sit together");
    assert_eq!(space_below(&surface, "oat"), gap, "and the list ends");
    assert_eq!(space_below(&surface, "On 2026"), gap, "the attribution");
    assert_eq!(space_below(&surface, "first"), 0, "inside the quote");
}

pub fn struck_words_are_muted_and_inline_code_sits_on_the_code_ground() {
    let surface = surface(Document {
        blocks: vec![Block::Paragraph(vec![
            Inline::Strikethrough(vec![t("gone")]),
            t(" "),
            Inline::Code("make".into()),
        ])],
    });
    let table = surface.view().buffer().tag_table();
    let strike = table.lookup("strikethrough").expect("a strikethrough tag");
    assert!(strike.is_strikethrough_set() && strike.is_foreground_set());
    let code = table.lookup("code").expect("a code tag");
    assert!(code.is_background_set(), "inline code has a ground");
    assert_eq!(code.family().as_deref(), Some("monospace"));
}

pub fn an_empty_code_block_already_sits_on_the_code_ground() {
    let surface = surface(Document {
        blocks: vec![
            Block::Code {
                language: None,
                text: String::new(),
            },
            Block::Paragraph(vec![t("after")]),
        ],
    });
    let buffer = surface.view().buffer();
    let code = buffer
        .tag_table()
        .lookup("code-block")
        .expect("a code block tag");
    assert!(code.is_paragraph_background_set());
    assert!(
        buffer.start_iter().has_tag(&code),
        "the empty line is code, so the caret sits on its ground"
    );
}
