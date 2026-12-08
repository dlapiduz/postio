//! A `GtkTextView` drawing `EditorSession`: nothing writes its buffer but the session's patches.

pub(super) mod a11y;
mod clipboard;
mod image;
mod input;
mod overlays;
mod patch;
mod preedit;
mod quoted;
mod render;
mod selection;
mod table;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::prelude::*;
use postio_body::markdown::DocPosition as SourcePosition;
use postio_body::{ContentId, DocPosition, Document, EditIntent, Selection};
use postio_core::CommandId;
use postio_ui::editor::session::{COALESCE_MS, EditorSession, start_of};

use super::surface::{ComposerSurface, Format, FormatState};
use crate::reader::BlobSource;

pub use patch::PatchStats;
pub use quoted::fold_notice;

type ChangedHandler = Box<dyn Fn(&Document)>;

type FormatWatcher = Box<dyn Fn(FormatState)>;

pub struct NativeSurface {
    inner: Rc<Inner>,
}

pub(crate) struct Inner {
    view: gtk::TextView,
    buffer: gtk::TextBuffer,
    session: RefCell<EditorSession>,
    made: Instant,
    patching: Cell<bool>,
    stats: Cell<PatchStats>,
    changed: RefCell<Vec<ChangedHandler>>,
    format: Cell<FormatState>,
    format_watchers: RefCell<Vec<FormatWatcher>>,
    source: Rc<dyn BlobSource>,
    pending: RefCell<Vec<input::Pending>>,
    quote_folded: Cell<bool>,
    quote_fold_key: RefCell<Option<String>>,
    overlays: RefCell<Vec<gtk::Widget>>,
    overlays_queued: Cell<bool>,
    table_tags: RefCell<Vec<gtk::TextTag>>,
    tables: RefCell<Vec<table::Grid>>,
    remote_press: RefCell<Option<(Option<String>, RemotePress)>>,
    me: std::rc::Weak<Inner>,
}

type RemotePress = Rc<dyn Fn(postio_body::WebHref)>;

impl NativeSurface {
    pub fn new(source: Rc<dyn BlobSource>) -> Self {
        Self::with_coalesce(source, Duration::from_millis(COALESCE_MS))
    }

    pub fn with_coalesce(source: Rc<dyn BlobSource>, coalesce: Duration) -> Self {
        let buffer = gtk::TextBuffer::new(Some(&render::tags()));
        // The document's history is the only undo (ADR 0004 Q5): the buffer's would undo a patch.
        buffer.set_enable_undo(false);
        let view = gtk::TextView::with_buffer(&buffer);
        view.set_wrap_mode(gtk::WrapMode::WordChar);
        view.set_accepts_tab(false);
        view.set_hexpand(true);
        view.set_vexpand(true);
        view.add_css_class("postio-editor-view");
        a11y::name_view(&view);
        let coalesce = u64::try_from(coalesce.as_millis()).unwrap_or(u64::MAX);
        let inner = Rc::new_cyclic(|me| Inner {
            view,
            buffer,
            session: RefCell::new(EditorSession::with_coalesce(coalesce)),
            made: Instant::now(),
            patching: Cell::new(false),
            stats: Cell::new(PatchStats::default()),
            changed: RefCell::new(Vec::new()),
            format: Cell::new(FormatState::default()),
            format_watchers: RefCell::new(Vec::new()),
            source,
            pending: RefCell::new(Vec::new()),
            quote_folded: Cell::new(true),
            quote_fold_key: RefCell::new(None),
            overlays: RefCell::default(),
            overlays_queued: Cell::new(false),
            table_tags: RefCell::default(),
            tables: RefCell::default(),
            remote_press: RefCell::default(),
            me: me.clone(),
        });
        input::wire(&inner);
        selection::wire(&inner);
        clipboard::wire(&inner);
        quoted::wire(&inner);
        overlays::wire(&inner);
        NativeSurface { inner }
    }

    pub fn view(&self) -> &gtk::TextView {
        &self.inner.view
    }

    pub fn last_patch(&self) -> PatchStats {
        self.inner.stats.get()
    }

    pub fn selection(&self) -> Selection {
        self.inner.session.borrow().selection().clone()
    }

    pub fn dispatch(&self, intent: EditIntent) -> bool {
        self.inner.edit(|session, now| session.edit(intent, now))
    }
}

impl Inner {
    fn now(&self) -> u64 {
        u64::try_from(self.made.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn edit<R>(&self, call: impl FnOnce(&mut EditorSession, u64) -> R) -> R {
        let now = self.now();
        let result = call(&mut self.session.borrow_mut(), now);
        if self.sync() {
            self.notify();
        } else {
            self.reflect();
        }
        result
    }

    fn select_at(&self, at: &DocPosition) {
        let mut session = self.session.borrow_mut();
        let offset = session.projection().offset_of(at);
        session.select(offset, offset);
    }

    fn sync(&self) -> bool {
        let patches = self.session.borrow_mut().take_patches();
        if !patches.is_empty() {
            self.stats.set(patch::apply(self, &patches));
        }
        self.place();
        !patches.is_empty()
    }

    fn place(&self) {
        let (anchor, head) = self.session.borrow().selection_offsets();
        self.patching.set(true);
        self.buffer.select_range(
            &self.buffer.iter_at_offset(head as i32),
            &self.buffer.iter_at_offset(anchor as i32),
        );
        self.patching.set(false);
    }

    fn select_buffer(&self) {
        let offset = |mark: &gtk::TextMark| self.buffer.iter_at_mark(mark).offset() as u32;
        let head = offset(&self.buffer.get_insert());
        let anchor = offset(&self.buffer.selection_bound());
        self.session.borrow_mut().select(anchor, head);
    }

    fn notify(&self) {
        let document = self.session.borrow().document().clone();
        for handler in self.changed.borrow().iter() {
            handler(&document);
        }
        self.reflect();
    }

    pub(super) fn reflect(&self) {
        let state = self.session.borrow().format_state();
        if self.format.replace(state) != state {
            for watcher in self.format_watchers.borrow().iter() {
                watcher(state);
            }
        }
    }
}

fn format_command(format: Format) -> CommandId {
    match format {
        Format::Bold => CommandId::Bold,
        Format::Italic => CommandId::Italic,
        Format::Heading1 => CommandId::Heading1,
        Format::BulletList => CommandId::BulletList,
        Format::NumberedList => CommandId::NumberedList,
        Format::QuoteBlock => CommandId::QuoteBlock,
    }
}

impl ComposerSurface for NativeSurface {
    fn widget(&self) -> gtk::Widget {
        self.inner.view.clone().upcast()
    }

    fn load(&self, document: Document) {
        self.inner.session.borrow_mut().load(document);
        self.inner.sync();
    }

    fn document(&self) -> Document {
        self.inner.session.borrow().document().clone()
    }

    fn connect_changed(&self, handler: Box<dyn Fn(&Document)>) {
        self.inner.changed.borrow_mut().push(handler);
    }

    fn connect_format_state(&self, handler: Box<dyn Fn(FormatState)>) {
        self.inner.format_watchers.borrow_mut().push(handler);
    }

    fn undo(&self) {
        self.inner.edit(|session, _| session.undo());
    }

    fn redo(&self) {
        self.inner.edit(|session, _| session.redo());
    }

    fn can_undo(&self) -> bool {
        self.inner.session.borrow().can_undo()
    }

    fn format(&self, format: Format) {
        self.inner
            .edit(|session, now| session.command(format_command(format), now));
    }

    fn set_quote_folded(&self, folded: bool) {
        if self.inner.quote_folded.get() != folded {
            self.inner.fold(folded);
        }
    }

    fn set_quote_fold_key(&self, key: Option<&str>) {
        self.inner.quote_fold_key.replace(key.map(str::to_owned));
        overlays::queue(&self.inner);
    }

    fn command(&self, id: CommandId) -> bool {
        if id == CommandId::PasteMarkdown {
            clipboard::paste_markdown(&self.inner);
            return true;
        }
        self.inner.edit(|session, now| session.command(id, now))
    }

    fn remote_image_at_caret(&self) -> Option<postio_body::WebHref> {
        self.inner.session.borrow().remote_image_at_caret()
    }

    fn set_remote_press(&self, key: Option<String>, pressed: Box<dyn Fn(postio_body::WebHref)>) {
        self.inner
            .remote_press
            .replace(Some((key, Rc::from(pressed))));
    }

    fn apply(&self, intent: EditIntent) -> bool {
        self.dispatch(intent)
    }

    fn selected_text(&self) -> Option<String> {
        self.inner
            .session
            .borrow()
            .copy()
            .map(|(_, text)| text)
            .filter(|text| !text.trim().is_empty())
    }

    fn select_own_text(&self) {
        let buffer = &self.inner.buffer;
        let end = self.inner.session.borrow().own_text_end();
        buffer.select_range(&buffer.start_iter(), &buffer.iter_at_offset(end as i32));
    }

    fn code_language_at_caret(&self) -> Option<Option<postio_body::Language>> {
        self.inner.session.borrow().code_language_at_caret()
    }

    fn cell_at_caret(&self) -> Option<(u32, u32)> {
        self.inner.session.borrow().cell_at_caret()
    }

    fn alignment_at_caret(&self) -> Option<postio_body::Alignment> {
        self.inner.session.borrow().alignment_at_caret()
    }

    fn format_picker(&self) -> postio_ui::format_picker::FormatPicker {
        use postio_ui::format_picker::{FormatPicker, caret_of, in_force};
        let session = self.inner.session.borrow();
        let (document, selection) = (session.document(), session.selection());
        FormatPicker::new(
            caret_of(document, selection),
            &in_force(document, selection),
        )
    }

    fn caret_rect(&self) -> gtk::gdk::Rectangle {
        let view = &self.inner.view;
        let insert = self
            .inner
            .buffer
            .iter_at_mark(&self.inner.buffer.get_insert());
        let at = view.iter_location(&insert);
        let (x, y) = view.buffer_to_window_coords(gtk::TextWindowType::Widget, at.x(), at.y());
        gtk::gdk::Rectangle::new(x, y, at.width().max(1), at.height())
    }

    fn create_link(&self, href: &str) -> bool {
        self.inner.edit(|session, now| session.set_link(href, now))
    }

    fn insert_image(&self, content_id: &ContentId, alt: &str) {
        self.inner
            .edit(|session, now| session.insert_image(content_id.clone(), alt, now));
    }

    fn remove_image(&self, content_id: &ContentId) {
        self.inner
            .edit(|session, now| session.remove_image(content_id, now));
    }

    fn place_caret_start(&self) {
        let at = start_of(self.inner.session.borrow().document()).head;
        self.inner.select_at(&at);
        self.inner.place();
    }

    fn place_caret_resumed(&self) {
        let at = postio_body::resume_at(self.inner.session.borrow().document());
        self.inner.select_at(&at);
        self.inner.place();
    }

    fn caret(&self, done: Box<dyn FnOnce(Option<SourcePosition>)>) {
        done(self.test_caret());
    }

    fn show_at(&self, document: Document, at: Option<&SourcePosition>) {
        let at = at.map(|at| {
            DocPosition::new(
                at.path.iter().map(|&i| i as u32).collect::<Vec<_>>(),
                at.offset as u32,
            )
        });
        self.inner.edit(|session, _| session.show_at(document, at));
    }

    fn test_type(&self, text: &str) {
        let buffer = &self.inner.buffer;
        buffer.select_range(&buffer.start_iter(), &buffer.end_iter());
        buffer.delete_selection(true, true);
        buffer.insert_interactive_at_cursor(text, true);
        self.inner.flush();
    }

    fn test_caret(&self) -> Option<SourcePosition> {
        let head = self.inner.session.borrow().selection().head.clone();
        Some(SourcePosition {
            path: head.path.iter().map(|&i| i as usize).collect(),
            offset: head.offset as usize,
        })
    }

    fn test_select(&self, nth: u32, from: u32, to: u32) {
        let start = self
            .inner
            .session
            .borrow()
            .projection()
            .runs()
            .filter(|(_, run)| matches!(run, postio_body::Run::Text { .. }))
            .nth(nth as usize)
            .map(|(at, _)| at);
        if let Some(start) = start {
            let buffer = &self.inner.buffer;
            buffer.select_range(
                &buffer.iter_at_offset((start + to) as i32),
                &buffer.iter_at_offset((start + from) as i32),
            );
        }
    }
}
