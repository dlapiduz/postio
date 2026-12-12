//! Focus's behaviour, decided once (ADR 0045). A frontend turns what happens to it into an
//! `Input`, hands it to the `FocusController`, and does what the returned `Effect`s say. The
//! controller does no I/O and never awaits, so GTK and the FFI can both drive it.

use std::time::Duration;

use postio_client::protocol::FocusCounts;
use postio_config::paths::Platform;
use postio_core::state::Selection;
use postio_core::{Command, CommandId, Event, MessageTarget};
use postio_model::listing::{PageRequest, Surfaced};
use postio_model::{AccountId, ListScope, MailboxId, MailboxRole, MessageId, ThreadId, ThreadView};
use postio_ui::focus_list::FocusRow;

mod bar;
mod calendar;
mod calendar_accounts;
mod calendar_grid;
mod capture;
mod catch_up;
mod commands;
mod compose;
mod confirm;
mod contact_edit;
mod contact_merge;
mod contact_popover;
mod contacts;
mod contacts_settings;
mod cursor;
mod digest;
mod dispatch;
mod dropdown;
mod event_editor;
mod feed;
mod filtered;
mod folder_verbs;
mod footer;
mod history;
mod keys;
mod last_place;
mod offer;
mod perform;
mod pickers;
mod proposals;
mod quick_add;
mod results;
mod rpc;
mod rules;
mod source;
mod states;
mod surface_host;
mod surfaces;
mod thread_expand;
mod thread_menu;
mod thread_summary;
mod today;
mod verbs;
mod walk;

pub use bar::{BarLine, BarLineKind, BarMode, BarView, PlacesRead};
pub use calendar::{AGENDA_PAGE, CalendarView, Placement};
pub use calendar_grid::Section;
pub use capture::{CaptureProject, CaptureView};
pub use compose::{AUTOSAVE, CHECK_AFTER, ComposerKind};
pub use confirm::Confirm;
pub use contact_edit::EditChange;
pub use contacts::{ContactsView, FILTER_CAP};
pub use cursor::{NoRows, RowFacts, Rows};
pub use digest::{
    DigestCard, DigestEmail, DigestLine, DigestStatement, DigestTopic, DigestView, RulePreviewLine,
    RuleView,
};
pub use dropdown::{
    DropdownPill, DropdownRow, DropdownRowKind, DropdownSection, DropdownState, DropdownView, Lane,
    Run, RunStyle, UnderstoodTile,
};
pub use feed::{Opened, PageAnswer};
pub use filtered::{
    FilteredBar, FilteredBarAction, FilteredLine, FilteredSplice, FilteredTab, FilteredView,
};
pub use perform::{perform, perform_now};
pub use pickers::{
    Anchor, FoldersRead, LabelsRead, PickerField, PickerKind, PickerRow, PickerView,
};
pub use postio_ui::capture::{Mode as CaptureMode, Pick as CapturePick};
pub use postio_ui::digest::{Page as DigestPage, Schedule as RuleSchedule};
pub use postio_ui::search_view::FilePreview;
pub use results::{
    Chip, DatePresetView, EventRow, FileCard, FileCopy, FilePurpose, FilesHeader, FilterButton,
    LabelPill, MatchCard, MonthBar, NoResultsView, PersonRow, PopoverRow, PopoverView, QueryView,
    QuickLookView, RelaxationView, ResultGroup, ResultRow, ResultSplice, ResultsTabView,
    ResultsView, SaveView, TermEdit, file_copies,
};
pub use rpc::{Reply, Request, TranslatedReply};
pub use rules::{RuleButton, RulesListView};
pub use source::{Over, SourceVerb};
pub use states::{AccountsRead, BannerButton, BannerView};
pub use surface_host::Window;
pub use surfaces::{Host, ReaderVerb, Route, SurfaceKind};
pub use thread_menu::OutlineInput;
pub use thread_summary::{ThreadSummaryBody, ThreadSummaryView};
pub use verbs::{Aimed, Everything, ToastKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    pub platform: Platform,
    pub caps: Capabilities,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    pub reading_pane: bool,
    pub stacking: bool,
    pub contacts_view: bool,
    pub calendar: bool,
    pub calendar_grids: bool,
    pub today: bool,
    pub rules_list: bool,
    /// Which occurrences of a series a change is for is asked as a step of its own, after the
    /// change is known, instead of inside the card the change is typed in.
    pub scope_step: bool,
    pub translate: bool,
}

impl Policy {
    pub const fn for_platform(platform: Platform) -> Self {
        let linux = matches!(platform, Platform::Freedesktop);
        Policy {
            platform,
            caps: Capabilities {
                reading_pane: linux,
                stacking: linux,
                contacts_view: true,
                calendar: true,
                calendar_grids: true,
                today: true,
                rules_list: !linux,
                scope_step: !linux,
                translate: false,
            },
        }
    }
}

/// A reply carrying an older generation than the controller's changes nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Ticket {
    pub id: u64,
    pub generation: u64,
}

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Input {
    Command(CommandId),
    Reply(Ticket, Reply),
    Event(Event),
    Accounts(Vec<AccountId>),
    /// Where the list goes back to after an undo brings rows in above.
    AtTop(bool),
    Point(u32),
    TodayPoint(u32),
    Pick {
        position: u32,
        range: bool,
    },
    SurfaceOpened(SurfaceKind),
    SurfaceClosed(SurfaceKind),
    /// The open message's More menu and find: what Back closes first.
    ReaderState {
        more_open: bool,
        finding: bool,
    },
    /// The cursor is on another row than the open message shows: the message follows it. Nothing
    /// happens with no message open, or when it shows the cursor's row.
    Follow,
    BarRoom(u32),
    /// The message window opened from a search has no more find matches this way: the controller
    /// goes on to the next matched message, or says it is the last.
    MatchEdge {
        forward: bool,
    },
    ThreadMenuPick(CommandId),
    ForwardFormClicked(postio_model::ForwardForm),
    /// A copy button put a one-time code on the clipboard.
    CodeCopied,
    ComposerDraft(DraftEdit, Box<postio_model::Draft>),
    SuggestReply {
        draft: String,
    },
    TranslateReply {
        draft: String,
    },
    Rewrite {
        style: postio_ui::compose::RewriteStyle,
        text: String,
        selection: bool,
    },
    UseChoice(usize),
    Outline(thread_menu::OutlineInput),
    ThreadBarChipClicked(u32),
    ThreadBarMoreClicked {
        from: u32,
    },
    Typed {
        text: String,
    },
    BarRun(u64),
    BarTab,
    SearchHighlighted(u64),
    SearchForget(u64),
    SearchExclude(u64),
    SearchEdit(TermEdit),
    SearchPopover(postio_ui::search_view::FilterKind),
    PopoverToggle {
        token: u64,
        exclude: bool,
    },
    PopoverFilter(String),
    DateWords(String),
    DatePreset(u64),
    PopoverDone {
        apply: bool,
    },
    ResultsTab(postio_search::results::ResultsTab),
    ResultsOrder(postio_search::results::ConversationOrder),
    ResultsPoint(u64),
    ResultsOpen(u64),
    FileCopyDone,
    OpenPlace(u64),
    PlaceVerb {
        token: u64,
        verb: CommandId,
    },
    RenameFolderTo {
        token: u64,
        name: String,
    },
    PickerVerb {
        token: u64,
        verb: CommandId,
    },
    PickerRenameTo {
        token: u64,
        name: String,
    },
    /// While it is up, changing mail has its places read again so the counts follow (#2153).
    PlacesShown(bool),
    SavedSearches(Vec<postio_ui::saved_search::SavedSearch>),
    SearchSaved(Result<SearchesSaved, String>),
    SaveSearchAs {
        name: String,
        pin: bool,
        notify: bool,
        rolling: bool,
    },
    Keymap(postio_core::Keymap),
    Filtering(bool),
    /// Unset, it is `postio_ui::clock::now()`.
    Clock(Option<jiff::ZonedDateTime>),
    ClockTick(jiff::ZonedDateTime),
    HourCycle(postio_ui::times::HourCycle),
    PickerTyped {
        text: String,
    },
    PickerChoose(u64),
    PickerToggle(u64),
    SendQueued {
        draft: postio_model::DraftId,
        at: Option<jiff::Timestamp>,
    },
    Config(postio_config::FocusConfig),
    /// A message opened from a search hit or a digest is on no cursor row, and a verb in it is
    /// about it alone.
    Shown(Option<MessageId>),
    FilteredPoint(u32),
    FilteredPick {
        position: u32,
        range: bool,
    },
    FilteredMore,
    DigestPoint(u32),
    DigestReference(u32),
    /// A no is nothing: the question is forgotten when the next is asked.
    Confirmed(u64),
    RulesPoint(usize),
    EditRule {
        name: String,
    },
    RuleQuery {
        text: String,
    },
    RuleMatchInstead,
    RuleLikeThis,
    RuleSchedule(postio_ui::digest::Schedule),
    RuleCreate,
    CaptureTyped {
        text: String,
    },
    CaptureDue(Option<jiff::civil::Date>),
    CaptureFilter {
        text: String,
    },
    CaptureProject(u64),
    OpenLink(String),
    ContactPopoverAt(String),
    ContactArrival(postio_model::ContactArrival),
    ContactsTab(postio_model::ContactTab),
    ContactsFilterTyped(String),
    ContactsPoint(u32),
    CalendarPoint(usize),
    CalendarWidth(f32),
    CalendarPick(String),
    CalendarPickDay(i32),
    /// A timed event let go of over another slot, named as its card is.
    CalendarEventDropped {
        event: String,
        day: i32,
        minute: u16,
    },
    /// A timed event whose lower edge was dragged to a new length.
    CalendarEventStretched {
        event: String,
        minutes: u16,
    },
    /// A related-mail row of Day's panel was chosen.
    CalendarOpenMail(postio_model::ids::MessageId),
    ConflictPick(usize, postio_model::calendar::ConflictSide),
    WindowFocused(Window),
    QuickAddTyped(String),
    /// A double click on empty time: quick add, starting at that day and minute of the day.
    QuickAddAt {
        day: i32,
        minute: u16,
    },
    QuickAddNextCalendar,
    EventEditorTyped {
        field: postio_ui::calendar::editor::EditorField,
        text: String,
    },
    EventEditorScope(postio_model::calendar::EditScope),
    EventEditorTellGuests(bool),
    EventEditorNextOffer,
    ContactSplit(String),
    ContactMergeKeep(u32),
    ContactEditChange(contact_edit::EditChange),
    ContactCardSwitch(u32),
    ContactsSettingsOpened,
    ContactsSuggestion(u32),
    CalendarsSettingsOpened,
    CalendarsSettingsClosed,
    /// The work hours as typed in Settings, handed over when the field is left or confirmed.
    CalendarWorkHoursSet(String),
    CalendarsSyncNow,
    CalendarShownSet {
        calendar: postio_model::ids::CalendarId,
        shown: bool,
    },
    CalendarDefaultSet {
        calendar: postio_model::ids::CalendarId,
        default_for: Option<postio_model::calendar::CalendarDefault>,
    },
    CalendarReminderSet {
        calendar: postio_model::ids::CalendarId,
        minutes: Option<u32>,
    },
    ReminderOpened {
        event: postio_model::ids::EventId,
        starts: jiff::Timestamp,
    },
    ReminderSnoozed {
        event: postio_model::ids::EventId,
        starts: jiff::Timestamp,
        due: jiff::Timestamp,
    },
    CalendarAccountsOpened(Option<postio_model::ids::AccountId>),
    CalendarsTurnOff(postio_model::ids::AccountId),
    CalendarAccountsClosed,
    CalendarAccountPicked(usize),
    CalendarAccountTyped {
        field: postio_ui::calendar::accounts::OfferField,
        text: String,
    },
    CalendarAccountConnect,
    CalendarAccountAction(postio_ui::calendar::accounts::RowAction),
    ContactsImported {
        made: Vec<postio_model::ContactId>,
        touched: Vec<postio_model::ContactId>,
    },
    ComposerEdited,
    /// `Ok(false)`: there was nothing in it worth keeping.
    DraftSaved {
        composition: u64,
        saved: Result<bool, String>,
    },
    Timer(u64),
    Verb(Command),
    Post(Command),
    ArchiveDigest(postio_model::DeliveryId),
}

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Effect {
    Show(Intent),
    Ask(Ticket, Request),
    Timer { token: u64, after: Duration },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveSearch {
    pub query: String,
    pub name: Option<String>,
    pub pin: bool,
    pub notify: bool,
    pub dates: postio_ui::saved_search::Dates,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchesSaved {
    pub searches: Vec<postio_ui::saved_search::SavedSearch>,
    pub key: Option<String>,
}

/// Rewrites `[saved_searches]` alone, the rest of the file as it was. `None` is a window with no
/// file to write to.
pub fn save_search(
    path: Option<&std::path::Path>,
    save: &SaveSearch,
) -> Result<SearchesSaved, String> {
    let Some(path) = path else {
        return Err(postio_ui::focus_target::NO_CONFIG_TO_SAVE.to_owned());
    };
    let verb = postio_ui::saved_search::Verb::Save {
        query: &save.query,
        name: save.name.as_deref(),
        pin: save.pin,
        notify: save.notify,
        dates: save.dates,
    };
    postio_ui::saved_search::apply(path, verb)
        .and_then(|edit| {
            postio_config::Config::load_from_path(path).map(|config| SearchesSaved {
                searches: postio_ui::saved_search::pinned(&config),
                key: edit.changed,
            })
        })
        .map_err(|error| {
            tracing::warn!(%error, "Focus could not save the search");
            postio_ui::focus_target::SEARCH_NOT_WRITTEN.to_owned()
        })
}

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Intent {
    Counts(FocusCounts),
    TimesChanged,
    /// `anchor` is a row position, not a display position. Existing children are replaced. No
    /// animation under reduced motion.
    Splice {
        anchor: u32,
        children: Vec<postio_ui::thread_list::ChildRowView>,
    },
    Footer(postio_ui::scope::FooterView),
    Unsplice {
        anchor: u32,
    },
    Cursor {
        position: u32,
        to_top: bool,
    },
    Selection {
        selection: Selection,
        summary: Option<String>,
    },
    SingleHeading(Option<String>),
    ListToTop,
    Toast {
        text: String,
        kind: ToastKind,
    },
    ReplaceSource {
        total: u32,
    },
    PagePending {
        stamp: u64,
        page: u32,
    },
    DeliverPage {
        stamp: u64,
        page: u32,
        total: u32,
        rows: Vec<FocusRow>,
    },
    AbandonPage {
        stamp: u64,
        page: u32,
    },
    GiveUp {
        stamp: u64,
        page: u32,
    },
    RefreshList,
    Filled,
    OpenMessage {
        message: MessageId,
        index: u32,
        total: u32,
        host: Host,
    },
    Passage {
        message: MessageId,
        quote: String,
    },
    OpenDigest {
        row: MessageId,
    },
    Composer {
        kind: ComposerKind,
        message: Option<MessageId>,
    },
    SaveDraft {
        composition: u64,
    },
    CloseSurface(SurfaceKind),
    Reader(ReaderVerb),
    OpenSource {
        message: MessageId,
        tab: postio_ui::source::Tab,
        over: Over,
    },
    Source(SourceVerb),
    /// Said on every message the window shows, with no chips for a thread of one.
    ThreadBar(postio_ui::thread_bar::ThreadBarView),
    Kicker(String),
    OlderBanner(Option<postio_ui::thread_bar::BannerView>),
    Offer(Option<postio_ui::thread_bar::BannerView>),
    /// A reply arrived while the window was on another message, which stays on screen.
    NewReply(Option<postio_ui::thread_bar::BannerView>),
    ReplyTo(Option<String>),
    KeyboardHome,
    Quit,
    /// Said again while it is up, it is only new words for the field.
    OpenBar {
        mode: BarMode,
        text: String,
        select: Option<(u32, u32)>,
    },
    BarLines(BarView),
    Dropdown(DropdownView),
    ShowResults(Box<ResultsView>),
    ResultsPage {
        first: u64,
        count: u64,
    },
    ResultsCursor(u64),
    ResultSplice(Option<Box<ResultSplice>>),
    ResultChildFocus(Option<u32>),
    MatchBanner(Option<postio_ui::thread_bar::MatchBannerView>),
    Query(QueryView),
    Popover(Option<Box<PopoverView>>),
    QuickLook(Option<Box<QuickLookView>>),
    Relaxations(Option<Box<NoResultsView>>),
    /// `None` closes the Quick Look panel. The frontend says `Input::FileCopyDone` when the panel
    /// is gone.
    FileCopy(Option<FileCopy>),
    LeaveResults,
    Place {
        name: String,
    },
    OpenPlaces,
    PlacesChanged,
    RenameFolder {
        token: u64,
        name: String,
    },
    RenamePickerRow {
        token: u64,
        name: String,
    },
    ShowFiltered,
    SaveSearch(SaveSearch),
    SavePopover(Option<Box<SaveView>>),
    Run(CommandId),
    OpenPicker(PickerView),
    PickerRows(PickerView),
    PickerField,
    /// The remind picker opened for the draft chose this time; nothing was sent.
    DraftReminder {
        at: jiff::Timestamp,
    },
    Banner(Option<BannerView>),
    SyncLabel(postio_ui::focus_state::SyncLabel),
    Empty(Option<postio_ui::focus_state::EmptyInbox>),
    Skeleton(bool),
    /// Closes with `Intent::CloseSurface(KeyMap)`, which takes it off again (no
    /// `Input::SurfaceClosed` follows).
    OpenKeyMap,
    Filtered(Box<FilteredView>),
    FilteredFocus(Option<u32>),
    FilteredSplice {
        anchor: u32,
        children: Vec<postio_ui::thread_list::ChildRowView>,
    },
    FilteredUnsplice {
        anchor: u32,
    },
    FilteredSelection {
        selected: Vec<MessageId>,
        bar: Option<FilteredBar>,
    },
    Digest(Box<DigestView>),
    ThreadSummary(Option<Box<ThreadSummaryView>>),
    CatchUp(Option<Box<ThreadSummaryView>>),
    Confirm(Confirm),
    OpenRule(Box<RuleView>),
    RulesList(Option<Box<RulesListView>>),
    Rule(Box<RuleView>),
    OpenCapture(Box<CaptureView>),
    Capture(Box<CaptureView>),
    ContactPopover(Box<postio_ui::contact_popover::PopoverView>),
    Print {
        message: MessageId,
    },
    Translate {
        message: MessageId,
    },
    TranslationCleared {
        message: MessageId,
    },
    WarningDismissed {
        message: MessageId,
    },
    ThreadMenu(Box<postio_ui::thread_outline::ThreadMenuView>),
    Outline(Box<postio_ui::thread_outline::OutlineView>),
    OutlineFocusFilter,
    WriteTo(String),
    Mailto(Box<postio_model::mailto::Mailto>),
    Contacts(Box<contacts::ContactsView>),
    Calendar(Box<calendar::CalendarView>),
    CalendarScreen(Box<postio_ui::calendar::screen::CalendarScreen>),
    Today(Box<postio_ui::today::TodayScreen>),
    Section(Section),
    CalendarWindow(bool),
    ComposerWindow(bool),
    PresentWindow(Window),
    ContactsRows {
        first: u32,
        count: u32,
    },
    ContactsCursor(Option<u32>),
    ContactsCard(Option<Box<postio_ui::contacts_view::CardView>>),
    ContactMerge(Option<Box<postio_ui::contact_merge::MergeSheetView>>),
    ContactEdit(Option<Box<postio_ui::contact_edit::EditView>>),
    ContactsSettings(Box<postio_ui::contacts_settings::SuggestionsView>),
    CalendarsSettings(Box<postio_ui::calendar::settings::CalendarsSettings>),
    CalendarTrouble(Option<String>),
    OpenInBrowser(String),
    CalendarAccounts(Option<Box<postio_ui::calendar::accounts::AddAccountView>>),
    AddMailAccount,
    OpenSettings(postio_ui::settings::Section),
    ContactsFocusFilter,
    ForwardChooser(Box<postio_ui::compose::ChooserView>),
    OlderReply(Option<Box<postio_ui::compose::OlderReplyView>>),
    NewerMessages(Option<Vec<MessageId>>),
    QuotedExpanded(bool),
    ComposerDraftWanted(DraftEdit),
    SuggestReplyWanted,
    TranslateReplyWanted,
    RewriteWanted(postio_ui::compose::RewriteStyle),
    Suggestion(Option<postio_ui::compose::Suggested>),
    InsertSuggestion(Vec<String>, postio_ui::compose::Replacing),
    DraftNote(Option<String>),
    SubjectSuggested {
        text: String,
        source: String,
    },
    ComposerDraft(Box<postio_model::Draft>),
    ProposalsWaiting(Option<String>),
    ProposalReview(Option<Box<postio_ui::proposal::ReviewView>>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DraftEdit {
    ForwardForm(postio_model::ForwardForm),
    ReplyToLatest,
    SuggestSubject,
    CheckDraft,
}

/// `Send`, and plain data: no toolkit object, no executor, no client.
#[derive(Debug)]
pub struct FocusController {
    policy: Policy,
    generation: u64,
    next_ticket: u64,
    feed: feed::Feed,
    cursor: cursor::Cursor,
    verbs: verbs::Verbs,
    surfaces: surfaces::Surfaces,
    bar: bar::Bar,
    pickers: pickers::Pickers,
    folder_verbs: folder_verbs::FolderVerbs,
    /// A queued send's own Undo, which Undo runs before the stack's, until a newer toast replaces
    /// it.
    toast_undo: Option<postio_model::DraftId>,
    shown: Option<MessageId>,
    time_basis: Option<postio_ui::row::TimeBasis>,
    counts: Option<FocusCounts>,
    states: states::States,
    keys: keys::Keys,
    filtered: Option<filtered::Filtered>,
    digest: Option<digest::DigestWindow>,
    thread_summary: Option<thread_summary::Window>,
    brief: Option<catch_up::Brief>,
    away: today::Away,
    rule: Option<digest::RuleDialog>,
    offers: offer::Offers,
    rules_list: Option<rules::RulesList>,
    proposals: proposals::Proposals,
    capture: Option<capture::Capture>,
    contact_popover: Option<contact_popover::ContactPopover>,
    contacts: Option<contacts::Contacts>,
    source: Option<source::Source>,
    calendar: Option<calendar::Calendar>,
    today: Option<today::Today>,
    grids: calendar_grid::Grids,
    focused: Window,
    awaiting_activation: Vec<Window>,
    contacts_settings: Option<contacts_settings::Settings>,
    import_found: Vec<postio_model::ContactId>,
    import_cursor: Option<postio_model::ContactId>,
    confirm: Option<confirm::Asked>,
    compose: compose::Compose,
    stamps: u64,
    results: Option<results::Results>,
    history: history::History,
    expansion: Option<thread_expand::Expansion>,
    folded: Option<thread_expand::Folded>,
    pending: Option<thread_expand::Pending>,
    /// The row is not opened again for showing a message other than its own.
    opened_from: Option<(MessageId, MessageId)>,
    walk: Option<walk::Walk>,
    footer: footer::Footer,
    walk_asked: Option<walk::Opening>,
    walk_seed: Option<ThreadView>,
    linked: Option<RowFacts>,
    /// Something must take the thread bar away when no walk is left to own it.
    bar_up: bool,
    bar_room: u32,
    thread_ui: thread_menu::ThreadUi,
    last_place: Option<postio_model::LastPlace>,
}

impl FocusController {
    pub fn new(policy: Policy) -> Self {
        FocusController {
            policy,
            generation: 0,
            next_ticket: 0,
            feed: feed::Feed::default(),
            cursor: cursor::Cursor::default(),
            verbs: verbs::Verbs::default(),
            surfaces: surfaces::Surfaces::default(),
            bar: bar::Bar::new(policy.platform, policy.caps.calendar),
            pickers: pickers::Pickers::default(),
            folder_verbs: folder_verbs::FolderVerbs::default(),
            toast_undo: None,
            shown: None,
            time_basis: None,
            counts: None,
            states: states::States::default(),
            keys: keys::Keys::default(),
            filtered: None,
            digest: None,
            thread_summary: None,
            brief: None,
            away: today::Away::default(),
            rule: None,
            offers: offer::Offers::default(),
            rules_list: None,
            proposals: proposals::Proposals::default(),
            capture: None,
            contact_popover: None,
            contacts: None,
            source: None,
            calendar: None,
            today: None,
            grids: calendar_grid::Grids::default(),
            focused: Window::Main,
            awaiting_activation: Vec::new(),
            contacts_settings: None,
            import_found: Vec::new(),
            import_cursor: None,
            confirm: None,
            compose: compose::Compose::default(),
            stamps: 0,
            results: None,
            history: history::History::default(),
            expansion: None,
            folded: None,
            pending: None,
            opened_from: None,
            walk: None,
            footer: footer::Footer::default(),
            walk_asked: None,
            walk_seed: None,
            linked: None,
            bar_up: false,
            bar_room: walk::DEFAULT_ROOM,
            thread_ui: thread_menu::ThreadUi::default(),
            last_place: None,
        }
    }

    pub fn policy(&self) -> Policy {
        self.policy
    }
}

pub(crate) fn said_of(message: &postio_model::listing::MessageSummary) -> (String, String) {
    (
        message
            .from
            .as_ref()
            .map(|from| from.display().to_owned())
            .unwrap_or_default(),
        message.subject.clone().unwrap_or_default(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_search_requests_name_their_lanes_and_nothing_else_does() {
        let query = postio_search::ParsedQuery::default();
        let conversations = Request::Conversations {
            query: query.clone(),
            order: postio_search::results::ConversationOrder::BestMatch,
            limit: 4,
            stamp: 1,
        };
        assert_eq!(conversations.lane(), Some(Lane::Conversations));
        let passages = Request::Passages {
            query: query.clone(),
            hits: Vec::new(),
            stamp: 1,
        };
        assert_eq!(passages.lane(), Some(Lane::Passages));
        let matches = Request::QuickLookMatches {
            query: query.clone(),
            key: postio_search::results::ConversationKey::Lone(MessageId::new(1)),
            stamp: 1,
        };
        assert_eq!(matches.lane(), Some(Lane::Matches));
        for request in [
            Request::RecentSearches,
            Request::RememberSearch {
                query: "atlas".to_owned(),
                hits: 3,
                capped: false,
            },
            Request::ForgetSearch {
                query: "atlas".to_owned(),
            },
            Request::MarkSeen {
                key: "atlas".to_owned(),
            },
            Request::Places,
        ] {
            assert_eq!(request.lane(), None, "{request:?}");
        }
    }

    fn counts(has_action: u32) -> FocusCounts {
        FocusCounts {
            conversations: 10,
            has_action,
            ..FocusCounts::default()
        }
    }

    #[test]
    fn the_controller_can_cross_threads() {
        fn send<T: Send>() {}
        send::<FocusController>();
    }

    #[test]
    fn linux_stacks_and_reads_beside_and_the_mac_does_neither() {
        let linux = Policy::for_platform(Platform::Freedesktop);
        let mac = Policy::for_platform(Platform::Apple);
        assert!(linux.caps.stacking && linux.caps.reading_pane);
        assert!(!mac.caps.stacking && !mac.caps.reading_pane);
    }

    #[test]
    fn counts_asked_for_are_drawn_when_they_come() {
        for platform in [Platform::Freedesktop, Platform::Apple] {
            let mut focus = FocusController::new(Policy::for_platform(platform));
            let Effect::Ask(ticket, Request::FocusCounts) = focus.refresh_counts() else {
                panic!("refreshing asks for the counts");
            };
            let counted = focus.handle(Input::Reply(ticket, Reply::FocusCounts(Ok(counts(7)))));
            assert_eq!(counted[0], Effect::Show(Intent::Counts(counts(7))));
            assert!(
                matches!(counted[1..], [Effect::Ask(_, Request::Proposals)]),
                "the first count reads what waits: {counted:?}"
            );
        }
    }

    #[test]
    fn a_reply_asked_before_an_invalidation_changes_nothing() {
        let mut focus = FocusController::new(Policy::for_platform(Platform::Apple));
        let Effect::Ask(stale, _) = focus.refresh_counts() else {
            panic!("refreshing asks");
        };
        focus.invalidate();
        assert!(
            focus
                .handle(Input::Reply(stale, Reply::FocusCounts(Ok(counts(3)))))
                .is_empty()
        );
    }

    #[test]
    fn tickets_are_never_reused() {
        let mut focus = FocusController::new(Policy::for_platform(Platform::Apple));
        let Effect::Ask(first, _) = focus.refresh_counts() else {
            panic!()
        };
        let Effect::Ask(second, _) = focus.refresh_counts() else {
            panic!()
        };
        assert_ne!(first.id, second.id);
    }

    #[test]
    fn quit_is_drawn_as_quit() {
        let mut focus = FocusController::new(Policy::for_platform(Platform::Freedesktop));
        assert_eq!(
            focus.handle(Input::Command(CommandId::Quit)),
            vec![Effect::Show(Intent::Quit)],
        );
    }
}
