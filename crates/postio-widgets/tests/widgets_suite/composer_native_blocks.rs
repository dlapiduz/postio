use gtk::gdk;
use gtk::prelude::*;
use postio_body::{Block, Document, HeadingLevel, Inline, ListItem, ListKind, Task};

use postio_widgets::composer::surface::ComposerSurface;

use super::composer_native_input::shown;

const NONE: gdk::ModifierType = gdk::ModifierType::empty();

fn p(s: &str) -> Block {
    Block::Paragraph(if s.is_empty() {
        vec![]
    } else {
        vec![Inline::Text(s.into())]
    })
}

fn empty() -> Document {
    Document {
        blocks: vec![p("")],
    }
}

pub fn four_hashes_and_a_space_make_a_level_4_heading() {
    let shown = shown(empty());
    shown.at(&[0], 0);
    shown.type_text("#### Plan");
    let document = shown.surface.document();
    assert_eq!(
        document.blocks[0],
        Block::Heading {
            level: HeadingLevel::Four,
            inlines: vec![Inline::Text("Plan".into())],
        }
    );
    assert!(
        document.to_html().contains("<h4>Plan</h4>"),
        "{}",
        document.to_html()
    );
    shown.assert_in_step();
}

pub fn equals_under_a_line_make_it_a_level_1_heading() {
    let shown = shown(Document {
        blocks: vec![p("Plan")],
    });
    shown.at(&[0], 4);
    shown.press(gdk::Key::Return, NONE);
    shown.type_text("===");
    shown.press(gdk::Key::Return, NONE);
    let blocks = shown.surface.document().blocks;
    assert_eq!(
        blocks[0],
        Block::Heading {
            level: HeadingLevel::One,
            inlines: vec![Inline::Text("Plan".into())],
        }
    );
    assert!(
        !blocks.contains(&p("===")),
        "the === block is gone: {blocks:?}"
    );
    shown.assert_in_step();
}

pub fn dashes_alone_are_a_divider_and_under_a_break_a_level_2_heading() {
    let divider = shown(empty());
    divider.at(&[0], 0);
    divider.type_text("---");
    divider.press(gdk::Key::Return, NONE);
    let blocks = divider.surface.document().blocks;
    assert_eq!(
        blocks[0],
        Block::Rule,
        "a divider, not a heading: {blocks:?}"
    );
    divider.assert_in_step();

    let setext = shown(Document {
        blocks: vec![p("Plan")],
    });
    setext.at(&[0], 4);
    setext.press(gdk::Key::Return, gdk::ModifierType::SHIFT_MASK);
    setext.type_text("---");
    setext.press(gdk::Key::Return, NONE);
    assert_eq!(
        setext.surface.document().blocks[0],
        Block::Heading {
            level: HeadingLevel::Two,
            inlines: vec![Inline::Text("Plan".into())],
        }
    );
    setext.assert_in_step();
}

pub fn a_tasks_box_is_a_checkbox_that_marks_it_done() {
    let shown = shown(empty());
    shown.at(&[0], 0);
    shown.type_text("- [ ] buy milk");
    let item = |task| Block::List {
        kind: ListKind::Bullet,
        items: vec![ListItem {
            task: Some(task),
            blocks: vec![p("buy milk")],
        }],
    };
    assert_eq!(shown.surface.document().blocks[0], item(Task::Open));

    let mut boxes = Vec::new();
    let mut unseen = vec![shown.surface.view().clone().upcast::<gtk::Widget>()];
    while let Some(widget) = unseen.pop() {
        if widget.accessible_role() == gtk::AccessibleRole::Checkbox {
            boxes.push(widget.clone());
        }
        let mut child = widget.first_child();
        while let Some(next) = child {
            child = next.next_sibling();
            unseen.push(next);
        }
    }
    let [task_box] = boxes.as_slice() else {
        panic!("one checkbox for one task, found {}", boxes.len());
    };
    task_box.activate();
    postio_widgets::storyboard::deliver::drain();

    let document = shown.surface.document();
    assert_eq!(document.blocks[0], item(Task::Done));
    assert!(
        document.to_html().contains("\u{2611}"),
        "{}",
        document.to_html()
    );
    assert!(
        document.to_flowed_text().starts_with("- [x] buy milk"),
        "{:?}",
        document.to_flowed_text()
    );
    shown.assert_in_step();
}

pub fn seven_dot_space_starts_a_list_at_7() {
    let shown = shown(empty());
    shown.at(&[0], 0);
    shown.type_text("7. seventh");
    let document = shown.surface.document();
    assert!(
        matches!(
            &document.blocks[0],
            Block::List { kind: ListKind::Ordered { start: 7 }, items } if items.len() == 1
        ),
        "{:?}",
        document.blocks
    );
    assert!(
        document.to_html().contains("<ol start=\"7\">"),
        "{}",
        document.to_html()
    );
    shown.assert_in_step();
}

pub fn a_rust_fence_opens_a_labelled_code_block_that_keeps_markers_literal() {
    let shown = shown(Document {
        blocks: vec![p(""), p("after")],
    });
    shown.at(&[0], 0);
    shown.type_text("```rust");
    shown.press(gdk::Key::Return, NONE);
    let buffer = shown.surface.view().buffer();
    let code = buffer.tag_table().lookup("code-block").unwrap();
    assert!(
        buffer.iter_at_mark(&buffer.get_insert()).has_tag(&code),
        "the empty code block is on its ground before anything is typed"
    );
    shown.type_text("**x**");
    let document = shown.surface.document();
    let Block::Code { language, text } = &document.blocks[0] else {
        panic!("a code block: {:?}", document.blocks);
    };
    assert_eq!(language.as_ref().map(|l| l.as_str()), Some("rust"));
    assert_eq!(text, "**x**", "no bold inside code");
    assert!(
        document.to_flowed_text().starts_with("```rust\n**x**\n```"),
        "{:?}",
        document.to_flowed_text()
    );
    shown.assert_in_step();
}

pub fn a_quote_marker_inside_a_quote_quotes_one_level_deeper() {
    let shown = shown(Document {
        blocks: vec![Block::Quote(vec![p("said"), p("")])],
    });
    shown.at(&[0, 1], 0);
    shown.type_text("> deeper");
    let document = shown.surface.document();
    assert_eq!(
        document.blocks[0],
        Block::Quote(vec![p("said"), Block::Quote(vec![p("deeper")])])
    );
    assert!(
        document.to_flowed_text().contains(">> deeper"),
        "{:?}",
        document.to_flowed_text()
    );
    shown.assert_in_step();
}

pub fn enter_at_the_end_of_code_draws_the_new_line_at_once() {
    let shown = shown(Document {
        blocks: vec![
            Block::Code {
                language: None,
                text: "x".into(),
            },
            p("after"),
        ],
    });
    shown.at(&[0], 1);
    let view = shown.surface.view();
    let buffer = view.buffer();
    let caret_y = || {
        view.iter_location(&buffer.iter_at_mark(&buffer.get_insert()))
            .y()
    };
    let before = caret_y();
    shown.press(gdk::Key::Return, NONE);
    assert!(
        caret_y() > before,
        "the caret moved down onto the new, empty line (#2315)"
    );
    shown.assert_in_step();
}

pub fn every_line_of_a_code_block_sits_on_its_ground_while_typed() {
    let shown = shown(Document {
        blocks: vec![p(""), p("after")],
    });
    shown.at(&[0], 0);
    shown.type_text("```rust");
    shown.press(gdk::Key::Return, NONE);
    shown.caret_line_is_painted_like_code("an empty block");
    shown.type_text("**x**");
    shown.caret_line_is_painted_like_code("a line with text");
    shown.press(gdk::Key::Return, NONE);
    shown.caret_line_is_painted_like_code("a new line under **x**");
    shown.press(gdk::Key::Return, NONE);
    shown.caret_line_is_painted_like_code("a second empty line");
    let view = shown.surface.view();
    let pixels = painted(view);
    let buffer = view.buffer();
    let middle = |line: i32| {
        let (y, height) = view.line_yrange(&buffer.iter_at_line(line).expect("a line"));
        view.buffer_to_window_coords(gtk::TextWindowType::Widget, 0, y + height / 2)
            .1
    };
    let x = view.width() / 2;
    let first = pixels(x, middle(0));
    for line in 1..=2 {
        let here = pixels(x, middle(line));
        assert!(
            here.iter().zip(first).all(|(a, b)| a.abs_diff(b) <= 2),
            "line {line} is {here:?} and the first {first:?}: one ground, not layers (Cairo and GSK round a level apart)"
        );
    }
    shown.assert_in_step();
}

impl super::composer_native_input::Shown {
    fn caret_line_is_painted_like_code(&self, when: &str) {
        let view = self.surface.view();
        let buffer = view.buffer();
        let middle_of = |iter: &gtk::TextIter| {
            let (y, height) = view.line_yrange(iter);
            view.buffer_to_window_coords(gtk::TextWindowType::Widget, 0, y + height / 2)
                .1
        };
        let caret = buffer.iter_at_mark(&buffer.get_insert());
        let mut plain = buffer.end_iter();
        plain.set_line_offset(0);
        let x = view.width() / 2;
        let pixels = painted(view);
        assert_ne!(
            pixels(x, middle_of(&caret)),
            pixels(x, middle_of(&plain)),
            "{when}: the caret's line is painted like the plain line under it"
        );
    }
}

fn painted(view: &gtk::TextView) -> impl Fn(i32, i32) -> [u8; 4] {
    let paintable = gtk::WidgetPaintable::new(Some(view));
    let node = std::cell::RefCell::new(None);
    let drawn = super::storyboard_support::until(|| {
        let snapshot = gtk::Snapshot::new();
        paintable.snapshot(&snapshot, view.width() as f64, view.height() as f64);
        node.replace(snapshot.to_node());
        node.borrow().is_some()
    });
    assert!(drawn, "the view draws nothing");
    let node = node.take().expect("drawn");
    let renderer = view
        .native()
        .expect("shown")
        .renderer()
        .expect("a renderer");
    let texture = renderer.render_texture(&node, None);
    let stride = texture.width() as usize * 4;
    let mut bytes = vec![0; stride * texture.height() as usize];
    texture.download(&mut bytes, stride);
    move |x, y| {
        let at = y as usize * stride + x as usize * 4;
        bytes[at..at + 4].try_into().expect("four channels")
    }
}

pub fn a_divider_spans_the_body() {
    let shown = shown(empty());
    shown.window.set_default_size(900, 300);
    shown.at(&[0], 0);
    shown.type_text("---");
    shown.press(gdk::Key::Return, NONE);
    let view = shown.surface.view();
    let rule = std::iter::successors(view.first_child(), |w| w.next_sibling())
        .find(|w| w.is::<gtk::Separator>())
        .expect("a divider");
    let body = view.width() - view.left_margin() - view.right_margin();
    assert!(
        super::storyboard_support::until(|| rule.width() >= body * 9 / 10),
        "the divider is {} px of a {body} px body",
        rule.width()
    );
    assert!(
        rule.margin_top() >= postio_widgets::widgets::space::S3
            && rule.margin_bottom() >= postio_widgets::widgets::space::S3,
        "a divider keeps clear of the blocks around it, or it reads as their border"
    );
}
