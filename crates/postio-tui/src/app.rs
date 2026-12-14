//! The terminal frontend's state, and `update`, which turns an `Input` into the `Effect`s it asks
//! for and
//! does no I/O. After every input only the pages of rows in view that are not here or on their way
//! are asked for.

use crossterm::event::KeyEvent;
use postio_model::ListScope;
use postio_ui::keymap::{KeyContext, Outcome};
use postio_ui::list::ListWindow;

mod bar;
mod calendar;
mod capture;
mod commands;
mod compose;
mod compose_input;
mod confirm;
mod digest;
mod filtered;
mod find;
mod list;
mod open;
mod palette;
mod picker;
mod places;
mod pointer;
mod proposal;
mod rules;
mod settings;
mod sheet;
mod surface;
mod today;
mod update;
mod viewport;

pub(crate) use compose::Writing;
pub use find::Find;
pub use open::{Menu, MenuAction, MenuItem, Raw, Thread};
use palette::PaletteState;
pub use palette::{PaletteRow, PaletteView};
pub use update::update;

use crate::focus::Held;
use crate::input::Keys;
use crate::row::Row;
use crate::view::list::{Heading, Visible};
use postio_body::replying::ReplyKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pointer {
    Click {
        hit: crate::view::hit::Hit,
        ctrl: bool,
        shift: bool,
    },
    Wheel {
        hit: crate::view::hit::Hit,
        down: bool,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    Resize(u16, u16),
    SearchSaved(Result<postio_focus::SearchesSaved, String>),
    RemoteImage {
        generation: u64,
        href: String,
        outcome: Result<postio_model::Attachment, postio_ui::compose::RemoteRefusal>,
    },
    ConfigEdited(Result<(), String>),
    Edited {
        generation: u64,
        edited: Result<String, String>,
    },
    Consent(Result<postio_ui::onboarding::BrowserSignIn, String>),
    Discovered(Result<postio_ui::onboarding::Status, String>),
    AccountAdded(Result<(), String>),
    Pointer(Pointer),
    Paste(String),
    Attached {
        generation: u64,
        attached: Result<postio_model::Attachment, String>,
    },
    Key(KeyEvent),
    FocusReply(postio_focus::Ticket, postio_focus::Reply),
    FocusTimer(u64),
    ClockTick,
    HourCycle(postio_ui::times::HourCycle),
    Host(postio_core::Event),
    Addressed {
        message: postio_model::MessageId,
        row: Box<postio_model::Message>,
        warning: Option<String>,
        mark: Option<postio_ui::reader::authenticity::Mark>,
    },
    Watched {
        message: postio_model::MessageId,
        warning: Option<String>,
    },
    Body {
        message: postio_model::MessageId,
        answer: Result<postio_client::protocol::Body, String>,
    },
    Earlier {
        message: postio_model::MessageId,
        found: Vec<postio_model::listing::MessageSummary>,
    },
    Answer(crate::ask::Answer),
    Unsubscribed {
        message: postio_model::MessageId,
        answer: Result<String, String>,
    },
    ListMail {
        message: postio_model::MessageId,
        name: String,
        found: Result<postio_client::protocol::ListMailFound, String>,
    },
    Described {
        name: String,
        found: Result<Option<String>, String>,
    },
    Summarised {
        name: String,
        found: Result<Option<postio_model::summary::AttachmentSummary>, String>,
    },
    Source {
        message: postio_model::MessageId,
        view: Result<postio_ui::source::SourceView, String>,
    },
    Imported(Result<postio_ui::source::Imported, String>),
    Settled {
        generation: u64,
    },
    DwellDue {
        generation: u64,
        message: postio_model::MessageId,
    },
    NoticeDue {
        generation: u64,
    },
    SignatureSaved(Result<(), String>),
    Embedding(Option<(u64, u64)>),
    Privacy {
        log: postio_client::protocol::PrivacyLog,
        connections: Vec<postio_model::egress::EgressEvent>,
    },
    DraftSaved {
        generation: u64,
        composition: Option<u64>,
        saved: Result<postio_model::DraftId, String>,
    },
    Notified(postio_ui::notify::Notification),
    Recipients {
        prefix: String,
        found: Vec<postio_model::contact_group::RecipientCandidate>,
    },
    Queued {
        at: Option<jiff::Timestamp>,
        queued: Result<postio_model::DraftId, String>,
    },
    /// Taken back from the Outbox if queued; nothing when there is no local draft or its send has
    /// already started.
    Resumed {
        found: Option<Box<postio_model::Draft>>,
        failure: Option<String>,
    },
    ReplySource {
        kind: ReplyKind,
        found: Option<Box<(postio_model::Message, postio_model::Account)>>,
    },
    PartWritten {
        written: Result<std::path::PathBuf, String>,
        open: bool,
    },
    Places(crate::places::Places),
    Newer(Vec<postio_model::listing::MessageSummary>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    Redraw,
    Quit,
    Ask(crate::ask::Ask),
    ReadBody(postio_model::MessageId),
    RefreshPlaces,
    Unsubscribe(postio_model::MessageId),
    ReadListMail {
        message: postio_model::MessageId,
        name: String,
    },
    DesktopNotify {
        title: String,
        body: String,
    },
    Describe {
        attachment: postio_model::ids::AttachmentId,
        name: String,
    },
    Summarise {
        attachment: postio_model::ids::AttachmentId,
        name: String,
    },
    SavePart {
        message: postio_model::MessageId,
        attachment: postio_model::ids::AttachmentId,
        to: Option<std::path::PathBuf>,
    },
    Launch(std::path::PathBuf),
    SaveAllowlist(postio_ui::allowlist::RemoteImageAllowList),
    SetReading(postio_config::Reading),
    SetModelSwitch {
        feature: postio_config::ModelFeature,
        on: bool,
    },
    SaveSearch(postio_focus::SaveSearch),
    ReadSource(postio_model::MessageId),
    ImportKeys(postio_model::MessageId),
    Settle {
        generation: u64,
        after: std::time::Duration,
    },
    ArmDwell {
        generation: u64,
        message: postio_model::MessageId,
        after: std::time::Duration,
    },
    ExpireNotice {
        generation: u64,
        after: std::time::Duration,
    },
    SaveDraft {
        generation: u64,
        composition: Option<u64>,
        draft: Box<postio_model::Draft>,
    },
    DiscardDraft {
        generation: u64,
        known: Option<postio_model::DraftId>,
    },
    /// Through the same writer as its saves, so it goes after the last of them.
    QueueSend {
        generation: u64,
        draft: Box<postio_model::Draft>,
        at: Option<jiff::Timestamp>,
    },
    EditExternally {
        generation: u64,
        markdown: String,
    },
    ReadClipboardImage {
        generation: u64,
    },
    Attach {
        generation: u64,
        path: std::path::PathBuf,
    },
    AttachRemoteImage {
        generation: u64,
        draft: postio_model::DraftId,
        href: String,
    },
    Recipients {
        account: postio_model::AccountId,
        prefix: String,
    },
    Resume(postio_model::MessageId),
    ResumeDraft(postio_model::DraftId),
    ReadNewer(Vec<postio_model::MessageId>),
    EditConfig(Option<postio_ui::settings::Section>),
    Account(postio_client::protocol::AccountOp),
    BeginOAuth(Box<postio_ui::onboarding::Submission>),
    FinishOAuth(String),
    CancelOAuth(String),
    CopyText(String),
    Discover(String),
    AddAccount(Box<postio_ui::onboarding::Submission>),
    SaveSyncWindow(postio_ui::onboarding::SyncWindow),
    ReadPrivacy,
    ReadEmbedding,
    EditSignature {
        account: postio_model::AccountId,
        signature: Option<postio_model::SignatureId>,
        name: String,
        text: String,
    },
    SaveSignature {
        account: postio_model::AccountId,
        signature: Option<postio_model::SignatureId>,
        name: String,
        text: String,
    },
    DeleteSignature(postio_model::SignatureId),
    OpenLink(String),
    ReplySource {
        kind: ReplyKind,
        message: postio_model::MessageId,
    },
    Send(postio_core::Command),
    Focus {
        ticket: postio_focus::Ticket,
        request: postio_focus::Request,
    },
    FocusTimer {
        token: u64,
        after: std::time::Duration,
    },
}

pub const TOAST: std::time::Duration =
    std::time::Duration::from_secs(postio_ui::focus_target::TOAST_SECONDS as u64);

const WHEEL: isize = 3;

pub struct App {
    size: (u16, u16),
    keys: Keys,
    list: ListWindow<Held>,
    ctl: postio_focus::FocusController,
    selection_words: Option<String>,
    cursor: u32,
    top: u32,
    /// The client sends a snapshot of it with each command (ADR 0041).
    state: postio_core::SharedState,
    selection: postio_ui::selection::SelectionState,
    counts: Option<postio_client::protocol::FocusCounts>,
    embedding: Option<(u64, u64)>,
    calendar_trouble: Option<String>,
    calendars_settings: Option<postio_ui::calendar::settings::CalendarsSettings>,
    features: crate::places::Features,
    tracked: Vec<postio_model::AccountId>,
    last_synced: Option<jiff::Timestamp>,
    scope: Option<ListScope>,
    notice: Option<String>,
    notice_tone: Tone,
    notice_undo: Option<String>,
    notice_offer: Option<(String, postio_core::Command)>,
    notice_generation: u64,
    answering: bool,
    focus: Focus,
    places: crate::places::Places,
    privacy: Option<Privacy>,
    renaming: Option<Renaming>,
    trackers: postio_ui::status::Trackers,
    account: Option<postio_model::AccountId>,
    folders: Vec<postio_model::mailbox::Mailbox>,
    reading: Option<crate::conversation::Reading>,
    reader_top: usize,
    open: open::Open,
    downloads: std::path::PathBuf,
    allowlist: postio_ui::allowlist::RemoteImageAllowList,
    composer: Option<crate::composer::Composer>,
    compositions: u64,
    accounts: Vec<postio_model::Account>,
    scheduling: Option<[(&'static str, jiff::ZonedDateTime); 4]>,
    asked_at: Option<u64>,
    path_prompt: Option<tui_input::Input>,
    preview: postio_config::Preview,
    previewing: bool,
    saved_at: Option<jiff::Timestamp>,
    closed_composer: Option<crate::composer::Composer>,
    writing: compose::Writing,
    detached: bool,
    bar: Option<crate::bar::Bar>,
    results: Option<crate::results::Results>,
    places_box: Option<crate::folders::Folders>,
    picker: Option<crate::pickers::Picker>,
    palette: Option<PaletteState>,
    /// Otherwise only the chords a legacy terminal can send arrive.
    enhanced_keys: bool,
    sheet: Option<crate::sheet::Sheet>,
    armed_link: Option<String>,
    mouse: bool,
    first_run: Option<crate::first_run::FirstRun>,
    settings: Option<crate::settings::Settings>,
    surfaces: crate::surface::Surfaces,
    told_shown: Option<postio_model::MessageId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Strip {
    pub place: postio_ui::terminal::SafeText,
    pub counts: String,
    pub toggle: Option<Toggle>,
    pub showing: Option<String>,
    pub filtered: Option<String>,
    pub rules: Option<String>,
    pub proposals: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toggle {
    pub label: String,
    pub on: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Front {
    List,
    Reader,
    Composer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Worked,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Renaming {
    Signature {
        account: postio_model::AccountId,
        signature: Option<postio_model::SignatureId>,
        text: String,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Privacy {
    pub log: postio_client::protocol::PrivacyLog,
    pub connections: Vec<postio_model::egress::EgressEvent>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Finding {
    Roles(postio_model::AccountId),
    RoleFolder(postio_model::AccountId, postio_model::mailbox::MailboxRole),
    Rename,
}

fn role_name(role: postio_model::mailbox::MailboxRole) -> &'static str {
    use postio_model::mailbox::MailboxRole;
    match role {
        MailboxRole::Inbox => "Inbox",
        MailboxRole::Sent => "Sent",
        MailboxRole::Drafts => "Drafts",
        MailboxRole::Archive => "Archive",
        MailboxRole::Trash => "Trash",
        MailboxRole::Junk => "Junk",
        MailboxRole::Flagged => "Flagged",
        _ => "such",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Focus {
    #[default]
    List,
    Reader,
    Composer,
    Bar,
    Folders,
    Picker,
    Keys,
    FirstRun,
    Settings,
    Palette,
    Filtered,
    Digest,
    Rules,
    RuleDialog,
    Capture,
    Calendar,
    Today,
}

impl std::fmt::Debug for App {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("App")
            .field("size", &self.size)
            .field("cursor", &self.cursor)
            .field("total", &self.list.total())
            .finish_non_exhaustive()
    }
}

impl App {
    pub fn new(size: (u16, u16), keys: Keys) -> App {
        let mut ctl = postio_focus::FocusController::new(crate::focus::policy());
        ctl.handle(postio_focus::Input::Keymap(keys.keymap().clone()));
        App {
            size,
            keys,
            list: ListWindow::new(),
            ctl,
            selection_words: None,
            cursor: 0,
            top: 0,
            state: postio_core::SharedState::default(),
            selection: postio_ui::selection::SelectionState::new(),
            counts: None,
            embedding: None,
            calendar_trouble: None,
            calendars_settings: None,
            features: crate::places::Features::default(),
            tracked: Vec::new(),
            last_synced: None,
            scope: None,
            notice: None,
            notice_tone: Tone::Plain,
            notice_undo: None,
            notice_offer: None,
            notice_generation: 0,
            answering: false,
            focus: Focus::List,
            places: crate::places::Places::default(),
            privacy: None,
            renaming: None,
            trackers: postio_ui::status::Trackers::default(),
            account: None,
            folders: Vec::new(),
            reading: None,
            reader_top: 0,
            open: open::Open::default(),
            allowlist: postio_ui::allowlist::RemoteImageAllowList::default(),
            downloads: std::path::PathBuf::from("."),
            composer: None,
            compositions: 0,
            accounts: Vec::new(),
            scheduling: None,
            asked_at: None,
            path_prompt: None,
            preview: postio_config::Preview::default(),
            previewing: false,
            detached: false,
            saved_at: None,
            closed_composer: None,
            writing: compose::Writing::default(),
            bar: None,
            results: None,
            places_box: None,
            picker: None,
            palette: None,
            enhanced_keys: false,
            sheet: None,
            armed_link: None,
            mouse: true,
            first_run: None,
            settings: None,
            surfaces: crate::surface::Surfaces::default(),
            told_shown: None,
        }
    }

    pub fn with_downloads(mut self, downloads: std::path::PathBuf) -> App {
        self.downloads = downloads;
        self
    }

    pub fn with_allowlist(mut self, allowlist: postio_ui::allowlist::RemoteImageAllowList) -> App {
        self.allowlist = allowlist;
        self
    }

    pub fn top(&self) -> u32 {
        self.top
    }

    pub fn reader_top(&self) -> usize {
        self.reader_top
    }

    pub fn row(&self, message: postio_model::MessageId) -> Option<&Row> {
        self.list.row_of(message).map(|held| &held.row)
    }

    pub fn reading(&self) -> Option<&crate::conversation::Reading> {
        self.reading.as_ref()
    }

    fn account_of(&self, scope: ListScope) -> Option<postio_model::AccountId> {
        match scope {
            ListScope::Mailbox(mailbox) => self
                .folders
                .iter()
                .find(|folder| folder.id == mailbox)
                .map(|folder| folder.account_id),
            ListScope::Account(account)
            | ListScope::Flagged(account)
            | ListScope::Snoozed(account)
            | ListScope::Outbox(account) => Some(account),
            ListScope::Unified | ListScope::Thread(_) | ListScope::Focus(_) => None,
        }
    }

    pub fn focus(&self) -> Focus {
        self.focus
    }

    pub fn with_preview(mut self, preview: postio_config::Preview) -> App {
        self.preview = preview;
        self
    }

    pub fn preview_shown(&self) -> Option<postio_config::Preview> {
        self.previewing.then_some(self.preview)
    }

    pub fn composer_detached(&self) -> bool {
        self.detached
    }

    pub fn front(&self) -> Front {
        let at = self.palette.as_ref().map_or(self.focus, |open| open.from);
        match at {
            Focus::Composer if self.composer.is_some() => Front::Composer,
            Focus::Reader if self.reading.is_some() => Front::Reader,
            _ => Front::List,
        }
    }

    pub fn composer(&self) -> Option<&crate::composer::Composer> {
        self.composer.as_ref()
    }

    pub fn saved_note(&self) -> Option<String> {
        self.saved_at.map(postio_ui::compose::saved_at)
    }

    pub fn path_prompt(&self) -> Option<&str> {
        self.path_prompt.as_ref().map(tui_input::Input::value)
    }

    pub fn rekey(&mut self, keys: Keys) {
        self.keys = keys;
        self.tell(postio_focus::Input::Keymap(self.keys.keymap().clone()));
    }

    pub fn settings(&self) -> Option<&crate::settings::Settings> {
        self.settings.as_ref()
    }

    pub fn privacy(&self) -> Option<&Privacy> {
        self.privacy.as_ref()
    }

    pub fn allowlist(&self) -> &postio_ui::allowlist::RemoteImageAllowList {
        &self.allowlist
    }

    pub fn accounts(&self) -> &[postio_model::Account] {
        &self.accounts
    }

    pub fn first_run(&self) -> Option<&crate::first_run::FirstRun> {
        self.first_run.as_ref()
    }

    pub fn with_mouse(mut self, mouse: bool) -> App {
        self.mouse = mouse;
        self
    }

    #[cfg(test)]
    pub(crate) fn set_reading_for_tests(&mut self, reading: crate::conversation::Reading) {
        self.reading = Some(reading);
        self.focus = Focus::Reader;
    }

    #[cfg(test)]
    pub(crate) fn hold_attachment_for_tests(
        &mut self,
        part: postio_model::Attachment,
        describes: bool,
        summaries: bool,
    ) {
        self.features.describe_images = describes;
        self.features.attachment_summary = summaries;
        if let Some(reading) = self.reading.as_mut() {
            reading.shown.parts.push(part);
        }
    }

    pub fn selection(&self) -> &postio_ui::selection::SelectionState {
        &self.selection
    }

    pub fn selection_summary(&self) -> Option<String> {
        self.selection_words.clone()
    }

    pub fn with_enhanced_keys(mut self, enhanced: bool) -> App {
        self.enhanced_keys = enhanced;
        self
    }

    pub fn model_choice(&self) -> postio_config::ModelChoice {
        self.features
            .section
            .0
            .model
            .as_ref()
            .map_or(postio_config::ModelChoice::None, |model| model.choice())
    }

    /// `None` with no model chosen, where there is nothing to switch.
    pub fn model_filing(&self) -> Option<bool> {
        let model = self.features.section.0.model.as_ref()?;
        Some(model.switched_on(postio_config::ModelFeature::Filing))
    }

    fn toggle_filing(&mut self) -> Vec<Effect> {
        let Some(model) = self.features.section.0.model.as_mut() else {
            return Vec::new();
        };
        model.filing = !model.filing;
        let on = model.filing;
        if !on && let Some(counts) = self.counts.as_mut() {
            counts.model_filing_stopped = false;
        }
        vec![
            Effect::SetModelSwitch {
                feature: postio_config::ModelFeature::Filing,
                on,
            },
            Effect::Redraw,
        ]
    }

    pub fn embedding_progress_line(&self) -> Option<String> {
        let (embedded, total) = self.embedding?;
        let switch_on = self
            .features
            .section
            .0
            .model
            .as_ref()
            .is_some_and(|model| model.semantic_search);
        postio_ui::model_settings::embedding_progress_line(switch_on, embedded, total)
    }

    pub fn model_filing_notice(&self) -> Option<&'static str> {
        let switch_on = self
            .features
            .section
            .0
            .model
            .as_ref()
            .is_some_and(|model| model.switched_on(postio_config::ModelFeature::Filing));
        postio_ui::model_settings::filing_stopped_notice(
            switch_on,
            self.counts
                .is_some_and(|counts| counts.model_filing_stopped),
        )
    }

    pub fn filtering(&self) -> (bool, Option<u32>) {
        (
            self.features.filtering,
            self.counts.map(|counts| counts.filtered_today),
        )
    }

    pub fn key_map(&self) -> Option<(&crate::sheet::Sheet, Vec<Vec<crate::sheet::Line>>)> {
        let sheet = self.sheet.as_ref()?;
        let width = crate::view::sheet::body(self.screen()).width;
        Some((
            sheet,
            crate::sheet::columns(self.keys.keymap(), self.enhanced_keys, width),
        ))
    }

    fn screen(&self) -> ratatui::layout::Rect {
        ratatui::layout::Rect::new(0, 0, self.size.0, self.size.1)
    }

    fn sheet_limits(&self) -> (usize, usize) {
        let body = crate::view::sheet::body(self.screen());
        let columns = crate::sheet::columns(self.keys.keymap(), self.enhanced_keys, body.width);
        let page = usize::from(body.height);
        (crate::sheet::height(&columns).saturating_sub(page), page)
    }

    pub fn scheduling(&self) -> Option<&[(&'static str, jiff::ZonedDateTime)]> {
        self.scheduling.as_ref().map(|times| times.as_slice())
    }

    pub fn hint(&self, command: postio_core::CommandId) -> Option<String> {
        postio_ui::terminal::deliverable_binding(self.keys.keymap(), command, self.enhanced_keys)
    }

    fn key_context(&self) -> KeyContext {
        match self.focus {
            Focus::List => self.results_context().unwrap_or(KeyContext::List),
            Focus::Reader if self.open.raw.is_some() => KeyContext::Source,
            Focus::Reader => KeyContext::Reader,
            Focus::Composer => KeyContext::Composer,
            Focus::Bar | Focus::Folders => KeyContext::Search,
            Focus::Picker => KeyContext::Picker,
            Focus::Keys => KeyContext::List,
            Focus::Palette => KeyContext::Palette,
            Focus::FirstRun => KeyContext::Global,
            Focus::Settings => KeyContext::Accounts,
            Focus::Filtered => KeyContext::Filtered,
            Focus::Digest => KeyContext::Digest,
            Focus::Rules => KeyContext::Filtered,
            Focus::RuleDialog => KeyContext::Picker,
            Focus::Capture => KeyContext::Capture,
            Focus::Calendar => KeyContext::Calendar,
            Focus::Today => KeyContext::List,
        }
    }

    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    /// Through `SafeText`: an error can quote a folder name, which came from a server.
    fn say(&mut self, sentence: &str) -> Vec<Effect> {
        self.say_as(Tone::Plain, sentence, None)
    }

    fn say_as(&mut self, tone: Tone, sentence: &str, undo: Option<String>) -> Vec<Effect> {
        self.say_for(tone, sentence, undo, TOAST)
    }

    fn say_for(
        &mut self,
        tone: Tone,
        sentence: &str,
        undo: Option<String>,
        after: std::time::Duration,
    ) -> Vec<Effect> {
        self.notice = Some(postio_ui::terminal::SafeText::new(sentence).to_string());
        self.notice_tone = tone;
        self.notice_undo = undo;
        self.notice_offer = None;
        self.notice_generation += 1;
        vec![
            Effect::ExpireNotice {
                generation: self.notice_generation,
                after,
            },
            Effect::Redraw,
        ]
    }

    pub fn notice_tone(&self) -> Tone {
        self.notice_tone
    }

    pub fn notice_undo(&self) -> Option<&str> {
        self.notice_undo.as_deref()
    }

    pub fn notice_offer(&self) -> Option<&str> {
        self.notice_offer.as_ref().map(|(label, _)| label.as_str())
    }

    pub fn with_state(mut self, state: postio_core::SharedState) -> App {
        self.state = state;
        self
    }

    pub fn state(&self) -> postio_core::SharedState {
        self.state.clone()
    }

    pub fn has_action(&self) -> bool {
        self.scope == Some(ListScope::Focus(postio_model::FocusScope::HasAction))
    }

    fn quit(&mut self) -> Vec<Effect> {
        let mut effects = if self.composer.is_some() {
            self.tell(postio_focus::Input::SurfaceClosed(
                postio_focus::SurfaceKind::Composer,
            ))
        } else {
            Vec::new()
        };
        effects.push(Effect::Quit);
        effects
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::app;

    #[test]
    fn a_late_attachment_never_lands_on_the_next_draft() {
        let mut app = app((120, 40));
        composing(&mut app);
        let first = app.composer.as_ref().unwrap().generation();
        composing(&mut app);
        assert_ne!(app.composer.as_ref().unwrap().generation(), first);
        update(
            &mut app,
            Input::Attached {
                generation: first,
                attached: Ok(postio_model::Attachment::new(
                    postio_model::ids::MessageId::UNASSIGNED,
                    "text/plain",
                    10,
                )),
            },
        );
        assert!(app.composer.as_ref().unwrap().attachments().is_empty());
    }

    #[test]
    fn an_attachment_refusal_names_the_problem() {
        let mut app = app((120, 40));
        composing(&mut app);
        let generation = app.compositions;
        update(
            &mut app,
            Input::Attached {
                generation,
                attached: Err("That file is too large.".into()),
            },
        );
        assert_eq!(app.notice(), Some("That file is too large."));
    }

    #[test]
    fn download_and_attach_asks_once_a_press_and_puts_the_picture_in() {
        let mut app = app((120, 40));
        composing(&mut app);
        let composer = app.composer.as_mut().expect("composing");
        composer.focus_field(crate::composer::Field::Body);
        composer.replace_body("See ![chart](https://example.com/x.png).");
        let generation = composer.generation();
        let drawn = crate::test_support::screen(120, 40, &app);
        assert!(drawn.contains("Not attached yet"), "{drawn}");
        assert!(
            drawn.contains("chart  example.com  Download and attach alt+I"),
            "{drawn}"
        );
        let asked = app.composer_command("attach_remote_image");
        let requests: Vec<_> = asked
            .iter()
            .filter(|effect| matches!(effect, Effect::AttachRemoteImage { href, .. } if href == "https://example.com/x.png"))
            .collect();
        assert_eq!(requests.len(), 1, "{asked:?}");
        let mut part = postio_model::Attachment::new(
            postio_model::ids::MessageId::UNASSIGNED,
            "image/png",
            10,
        );
        part.content_id = Some("x1@postio.invalid".to_owned());
        update(
            &mut app,
            Input::RemoteImage {
                generation,
                href: "https://example.com/x.png".to_owned(),
                outcome: Ok(part),
            },
        );
        let composer = app.composer.as_ref().expect("composing");
        assert_eq!(composer.markdown(), "See ![chart](cid:x1@postio.invalid).");
        let drawn = crate::test_support::screen(120, 40, &app);
        assert!(!drawn.contains("Not attached yet"), "{drawn}");
        let again = app.composer_command("attach_remote_image");
        assert!(
            !again
                .iter()
                .any(|effect| matches!(effect, Effect::AttachRemoteImage { .. })),
            "nothing left to download, so nothing is asked"
        );
    }

    #[test]
    fn every_now_phase_formatting_command_edits_the_body_and_starts_the_autosave_clock() {
        for id in [
            "strikethrough",
            "inline_code",
            "heading_2",
            "heading_6",
            "normal_text",
            "code_block",
            "task_list",
            "toggle_task",
            "indent",
            "outdent",
            "divider",
            "table",
            "clear_formatting",
        ] {
            let changed = ["  - [ ] **two**", "## **Plan**"].iter().any(|body| {
                let mut app = app((120, 40));
                composing(&mut app);
                let composer = app.composer.as_mut().expect("composing");
                composer.focus_field(crate::composer::Field::Body);
                composer.replace_body(body);
                let before = composer.markdown();
                let effects = app.composer_command(id);
                let after = app.composer.as_ref().expect("composing").markdown();
                effects
                    .iter()
                    .any(|effect| matches!(effect, Effect::FocusTimer { .. }))
                    && after != before
            });
            assert!(changed, "`{id}` did not edit the body");
        }
    }

    fn composing(app: &mut App) {
        app.compose(postio_model::Draft::new(postio_model::AccountId::new(1)));
    }
}
