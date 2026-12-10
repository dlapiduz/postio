use std::rc::Rc;

use postio_body::markdown::DocPosition;
use postio_body::{ContentId, Document};

use crate::reader::BlobSource;

pub(super) fn build(source: Rc<dyn BlobSource>) -> Rc<dyn ComposerSurface> {
    Rc::new(super::native::NativeSurface::new(source))
}

pub use postio_ui::editor::format::FormatState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Bold,
    Italic,
    Heading1,
    BulletList,
    NumberedList,
    QuoteBlock,
}

pub trait ComposerSurface {
    fn widget(&self) -> gtk::Widget;
    fn load(&self, document: Document);
    fn document(&self) -> Document;
    fn connect_changed(&self, handler: Box<dyn Fn(&Document)>);
    fn connect_format_state(&self, handler: Box<dyn Fn(FormatState)>);
    fn undo(&self);
    fn redo(&self);
    fn can_undo(&self) -> bool;
    fn format(&self, format: Format);
    fn command(&self, _id: postio_core::CommandId) -> bool {
        false
    }
    fn set_quote_folded(&self, _folded: bool) {}
    fn set_quote_fold_key(&self, _key: Option<&str>) {}
    fn remote_image_at_caret(&self) -> Option<postio_body::WebHref>;
    fn set_remote_press(&self, key: Option<String>, pressed: Box<dyn Fn(postio_body::WebHref)>);
    fn apply(&self, intent: postio_body::EditIntent) -> bool;
    fn selected_text(&self) -> Option<String>;
    fn select_own_text(&self);
    fn code_language_at_caret(&self) -> Option<Option<postio_body::Language>>;
    /// Row and column of the cell holding the caret; row 0 is the header.
    fn cell_at_caret(&self) -> Option<(u32, u32)>;
    fn alignment_at_caret(&self) -> Option<postio_body::Alignment>;
    fn caret_rect(&self) -> gtk::gdk::Rectangle;
    fn format_picker(&self) -> postio_ui::format_picker::FormatPicker;
    fn create_link(&self, href: &str) -> bool;
    fn insert_image(&self, content_id: &ContentId, alt: &str);
    fn remove_image(&self, content_id: &ContentId);
    fn place_caret_start(&self);
    fn place_caret_resumed(&self);
    fn caret(&self, done: Box<dyn FnOnce(Option<DocPosition>)>);
    fn show_at(&self, document: Document, at: Option<&DocPosition>);
    fn test_type(&self, text: &str);
    fn test_caret(&self) -> Option<DocPosition>;
    fn test_select(&self, nth: u32, from: u32, to: u32);
}
