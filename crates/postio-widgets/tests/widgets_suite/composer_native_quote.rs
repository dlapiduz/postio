use gtk::gdk;
use gtk::prelude::*;
use postio_body::{Block, DocPosition, Document, Inline};
use postio_widgets::composer::surface::ComposerSurface;

use super::composer_native_input::shown;
use super::composer_native_render::tags_at;
use super::storyboard_support::until;

fn reply() -> Document {
    Document {
        blocks: vec![
            Block::Paragraph(vec![Inline::Text("Thanks".into())]),
            Block::Quoted(postio_body::quote_of(
                None,
                "first line\nsecond line\nthird line\nfourth line\nfifth line",
                "quote",
            )),
            Block::Paragraph(vec![Inline::Text("after".into())]),
        ],
    }
}

pub fn the_quote_is_read_only_and_typing_into_it_changes_nothing() {
    let shown = shown(reply());
    let buffer = shown.surface.view().buffer();
    let text = shown.text();
    let inside = text[..text.find("second").unwrap()].chars().count() as i32;
    let mut at = buffer.iter_at_offset(inside);
    assert!(
        !buffer.insert_interactive(&mut at, "x", true),
        "the view refuses it"
    );
    postio_widgets::storyboard::deliver::drain();
    assert_eq!(shown.surface.document(), reply());
    shown.assert_in_step();
}

pub fn backspace_after_the_quote_removes_it_whole_and_undo_gives_it_back() {
    let shown = shown(reply());
    shown.at(&[2], 0);
    shown.press(gdk::Key::BackSpace, gdk::ModifierType::empty());
    let mut without = reply();
    without.blocks.remove(1);
    assert_eq!(shown.surface.document(), without);
    assert_eq!(shown.surface.selection().head, DocPosition::new([1], 0));
    shown.surface.undo();
    assert_eq!(shown.surface.document(), reply());
    shown.assert_in_step();
}

pub fn the_quote_opens_folded_to_its_first_lines() {
    let shown = shown(reply());
    assert!(shown.surface.quote_folded());
    assert_eq!(tags_at(&shown.surface, "first line"), ["quoted"]);
    assert_eq!(
        tags_at(&shown.surface, "fourth"),
        ["quote-folded", "quoted"],
        "folded away"
    );
    shown.surface.set_quote_folded(false);
    assert_eq!(tags_at(&shown.surface, "fourth"), ["quoted"], "and open");
}

fn notice(shown: &super::composer_native_input::Shown) -> Option<gtk::Button> {
    postio_widgets::composer::native::fold_notice(shown.surface.view().upcast_ref())
}

pub fn a_folded_quote_says_how_many_lines_it_holds_back_and_its_notice_opens_it() {
    let shown = shown(reply());
    assert!(
        until(|| notice(&shown).is_some()),
        "the quote hides two lines and says nothing"
    );
    let button = notice(&shown).expect("checked");
    assert_eq!(button.label().as_deref(), Some("2 more quoted lines"));
    button.emit_clicked();
    assert!(!shown.surface.quote_folded(), "the notice did not open it");
    assert!(
        until(|| notice(&shown).is_none()),
        "the notice stayed after the quote opened"
    );
}

pub fn the_notice_never_covers_the_text_below_the_quote() {
    let shown = shown(reply());
    assert!(until(|| notice(&shown).is_some()), "no notice");
    let button = notice(&shown).expect("checked");
    assert!(until(|| button.height() > 0), "the notice was never drawn");
    let view = shown.surface.view();
    let text = shown.text();
    let after = text[..text.find("after").unwrap()].chars().count() as i32;
    let (below, _) = view.line_yrange(&view.buffer().iter_at_offset(after));
    let bounds = button.compute_bounds(view).expect("placed");
    assert!(
        bounds.y() + bounds.height() <= below as f32,
        "the notice ({:?}) overlaps the line below the quote at {below}",
        bounds
    );
}
