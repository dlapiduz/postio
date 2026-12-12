//! Focus's search at the boundary. The dropdown is the controller's (`postio_focus`, ADR 0045); the
//! Mac draws the `FocusDropdown` it is told. A highlight crosses as runs of words, so no offset is
//! counted in one encoding and drawn in another.

use crate::session::Session;
use crate::settings::KeyHintFfi;

ffi_enum! {
    pub enum DropdownStateFfi from postio_focus::DropdownState {
        Empty,
        Words,
        Prefix,
        Operator,
        PlainEnglish,
    } else Empty
}

ffi_enum! {
    pub enum RunStyleFfi from postio_focus::RunStyle {
        Plain,
        Strong,
        Mono,
    }
}

ffi_record! {
    pub struct RunFfi from postio_focus::Run {
        pub text: String,
        pub highlighted: bool,
        pub style: RunStyleFfi => into,
    }
}

ffi_enum! {
    pub enum DropdownRowKindFfi from postio_focus::DropdownRowKind {
        /// A search run lately: ↩ runs it again, ⌥⌫ forgets it.
        Recent,
        Hit,
        ShowAll,
        CheatSheet,
        Example,
        /// A completed word: Return or Tab puts it in the field.
        Word,
        /// A label: Return its chip, Option-Return its exclusion.
        Label,
        List,
        File,
        /// A person: the initials avatar, Return the chip, Option-Return the
        /// exclusion.
        Person,
        Folder,
    } else CheatSheet
}

ffi_record! {
    pub struct DropdownRowFfi from postio_focus::DropdownRow {
        pub token: u64,
        pub kind: DropdownRowKindFfi => into,
        /// Its title: a query, "Sender · Subject".
        pub title: Vec<RunFfi> => vec,
        /// After the title: a count, a passage.
        pub detail: Vec<RunFfi> => vec,
        /// The folder column: `in:Inbox`.
        pub folder: Option<String>,
        /// The right column: a date, "yesterday".
        pub right: Option<String>,
        pub key: Option<String>,
        pub selectable: bool,
        pub initials: Option<String>,
        /// On its right while the arrows rest on it: "↩ adds" (screen 04).
        #[uniffi(default = None)]
        pub highlighted: Option<KeyHintFfi> => opt,
    }
}

ffi_record! {
    pub struct UnderstoodTileFfi from postio_focus::UnderstoodTile {
        /// The operator with its colon, tertiary ("from:"); empty for a word.
        pub op: String,
        pub value: String,
        /// "from ‘last month’", 10.5 pt under the term.
        pub origin: String,
    }
}

ffi_record! {
    pub struct PillFfi from postio_focus::DropdownPill {
        pub token: u64,
        /// The operator, tertiary and monospaced: `from:`.
        pub op: Option<String>,
        pub label: String,
        pub count: Option<String>,
        /// A saved search that notifies: its quiet badge ("3 new"), never a banner.
        pub fresh: Option<String>,
        pub key: Option<String>,
    }
}

ffi_record! {
    pub struct DropdownSectionFfi from postio_focus::DropdownSection {
        /// Bold and secondary; empty for the Show all row's.
        pub title: String,
        pub note: Option<String>,
        pub note_key: Option<String>,
        pub rows: Vec<DropdownRowFfi> => vec,
        pub pills: Vec<PillFfi> => vec,
    }
}

ffi_record! {
    pub struct DropdownViewFfi from (view: postio_focus::DropdownView) {
        pub state: DropdownStateFfi => into,
        /// The rest of the best word, tertiary after the caret ("las").
        pub ghost: Option<String>,
        /// In the field before Escape's cap while there is a ghost: "Tab completes".
        #[uniffi(default = None)]
        pub ghost_hint: Option<KeyHintFfi> => opt,
        /// The operator being typed ("from:"), drawn tertiary in the field before its value.
        #[uniffi(default = None)]
        pub operator_prefix: Option<String> = view.operator,
        pub understood: Vec<UnderstoodTileFfi> => vec,
        pub sections: Vec<DropdownSectionFfi> => vec,
        /// The row focused by default: kept while the highlighted row is still
        /// drawn, taken when it is not.
        pub highlight: Option<u64>,
        /// A run moved the highlight here: taken whatever is highlighted.
        pub select: Option<u64>,
        pub footer_hints: Vec<KeyHintFfi> = view.hints.into_iter().map(Into::into).collect(),
        /// "48 matches · 38 ms".
        pub footer_count: Option<String> = view.count,
    }
}

ffi_enum! {
    pub enum ResultsTabFfi <-> postio_search::results::ResultsTab {
        Conversations,
        Files,
        People,
        Events,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ConversationOrderFfi {
    /// Ranked, with Top hits first.
    BestMatch,
    /// Newest first, in month groups only.
    Newest,
}

impl From<ConversationOrderFfi> for postio_search::results::ConversationOrder {
    fn from(order: ConversationOrderFfi) -> Self {
        match order {
            ConversationOrderFfi::BestMatch => Self::BestMatch,
            ConversationOrderFfi::Newest => Self::Newest,
        }
    }
}

impl From<postio_search::results::ConversationOrder> for ConversationOrderFfi {
    fn from(order: postio_search::results::ConversationOrder) -> Self {
        match order {
            postio_search::results::ConversationOrder::Newest => ConversationOrderFfi::Newest,
            _ => ConversationOrderFfi::BestMatch,
        }
    }
}

ffi_enum! {
    pub enum FilterKindFfi <-> postio_ui::search_view::FilterKind {
        From,
        To,
        Date,
        Anywhere,
        Label,
        Attachment,
        HasAction,
        Unread,
    }
}

/// A change to the query from a control: the operator's keyword and value, which Rust spells. Swift
/// never builds query text.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum TermEditFfi {
    /// Add `field:value` (`-field:value` when `negated`): "from",
    /// "ada@example.com".
    Add {
        field: String,
        value: String,
        negated: bool,
    },
    Remove {
        token: u32,
    },
    /// A toggle button: "has" "attachment", "is" "unread", "has" "action".
    Toggle {
        field: String,
        value: String,
    },
    /// A timeline drag over the months `first..=last`, 0 the oldest bar.
    SetMonths {
        first: i32,
        last: i32,
    },
    ClearFilters,
}

impl From<TermEditFfi> for postio_focus::TermEdit {
    fn from(edit: TermEditFfi) -> Self {
        let month = |n: i32| u32::try_from(n).unwrap_or(0);
        match edit {
            TermEditFfi::Add {
                field,
                value,
                negated,
            } => postio_focus::TermEdit::Add {
                field,
                value,
                negated,
            },
            TermEditFfi::Remove { token } => postio_focus::TermEdit::Remove { token },
            TermEditFfi::Toggle { field, value } => postio_focus::TermEdit::Toggle { field, value },
            TermEditFfi::SetMonths { first, last } => postio_focus::TermEdit::SetMonths {
                first: month(first),
                last: month(last),
            },
            TermEditFfi::ClearFilters => postio_focus::TermEdit::ClearFilters,
        }
    }
}

ffi_record! {
    pub struct QueryChipFfi from postio_focus::Chip {
        pub token: u32,
        /// The operator with its colon, tertiary: "from:".
        pub operator: String,
        pub value: String,
        pub excluded: bool,
        pub focused: bool,
    }
}

ffi_record! {
    pub struct FilterButtonFfi from postio_focus::FilterButton {
        pub kind: FilterKindFfi => into,
        /// "From", or "From: Ada Moreno" once applied.
        pub label: String,
        pub applied: bool,
        /// Its popover is open: the accent ring.
        pub open: bool,
        /// The key that opens its popover, as the registry spells it; `None`
        /// for a toggle.
        pub key: Option<String>,
    }
}

ffi_record! {
    pub struct QueryViewFfi from postio_focus::QueryView {
        pub chips: Vec<QueryChipFfi> => vec,
        pub words: String,
        /// "/ to edit", or "clears filters" after its key while nothing
        /// matches.
        pub hint: String,
        /// The hint's key as the registry spells it (`cmd+BackSpace`), drawn
        /// as a cap before it; `None` when the hint names its own.
        pub hint_key: Option<String>,
        /// The whole field carries the accent ring: nothing matches.
        pub ringed: bool,
        pub buttons: Vec<FilterButtonFfi> => vec,
    }
}

ffi_record! {
    pub struct TabFfi from postio_focus::ResultsTabView {
        pub tab: ResultsTabFfi => into,
        pub label: String,
        pub count: String,
        pub selected: bool,
        pub key: Option<String>,
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MonthBarFfi {
    pub label: String,
    pub conversations: u64,
    /// 0 to 1 of the tallest.
    pub height: f64,
    /// Inside the query's dates: the soft band, the bold label.
    pub selected: bool,
    /// `conversations` as said, for VoiceOver: "9", or "9+" when the search stopped at its walk's
    /// cap and every count is a floor.
    #[uniffi(default = "")]
    pub count: String,
}

// `height` is a share of the tallest bar, never NaN, so equality is total.
impl Eq for MonthBarFfi {}

impl From<postio_focus::MonthBar> for MonthBarFfi {
    fn from(month: postio_focus::MonthBar) -> Self {
        Self {
            label: month.label,
            conversations: month.conversations,
            height: month.height,
            selected: month.selected,
            count: month.count,
        }
    }
}

ffi_record! {
    pub struct ResultGroupFfi from postio_focus::ResultGroup {
        /// "Top hits", "September 2026".
        pub title: String,
        /// "9", tertiary after the title; empty for Top hits.
        pub count: String,
        /// "newest first", "why each one ranked is under the sender".
        pub note: Option<String>,
        pub first: u64,
        pub rows: u64,
        /// Top hits: rows 66 tall, not 58.
        pub top_hits: bool,
        /// What VoiceOver says for the header: "September 2026 · 9".
        pub accessible: String,
    }
}

ffi_record! {
    pub struct ResultsViewFfi from (view: postio_focus::ResultsView) {
        pub tabs: Vec<TabFfi> => vec,
        pub order: ConversationOrderFfi => into,
        /// Whether Sort offers a choice: not on the Files tab, whose cards are
        /// newest first.
        pub sortable: bool,
        /// "48 threads".
        pub count_line: String,
        /// "12 files · 6 people · last 12 months".
        pub sub_line: String,
        /// The twelve bars, oldest first.
        pub months: Vec<MonthBarFfi> => vec,
        /// The timeline's hint on its right: "Matches by month · drag across
        /// months to narrow", or "Jul – Sep selected · drag to change".
        pub timeline_hint: String,
        /// ⌥←/⌥→ "steps a month", after the hint while a range is selected.
        pub timeline_step: Option<KeyHintFfi> => opt,
        pub groups: Vec<ResultGroupFfi> => vec,
        pub rows: u64,
        pub cursor: Option<u64>,
        pub footer_hints: Vec<KeyHintFfi> = view.hints.into_iter().map(Into::into).collect(),
        /// "48 threads · local index · 41 ms".
        pub footer_right: String = view.footer,
        /// Conversations checked: the footer is the bulk bar while this is
        /// above zero.
        pub selected: u64,
        pub bulk: Vec<KeyHintFfi> => vec,
        /// The bulk bar's right, "⇧X select all 12", while some but not every
        /// conversation the query matches is checked.
        pub select_all: Option<KeyHintFfi> => opt,
        /// The Files tab's header, while it is the tab shown; its cards are
        /// `focus_search_file`'s, `rows` of them.
        pub files: Option<FilesHeaderFfi> => opt,
    }
}

ffi_record! {
    pub struct FilesHeaderFfi from postio_focus::FilesHeader {
        pub title: String,
        /// What is searched inside files, and whether it is done.
        pub note: String,
    }
}

ffi_enum! {
    pub enum FilePreviewFfi from postio_focus::FilePreview {
        Sheet,
        Page,
        Slides,
        Image,
        Text,
    }
}

ffi_record! {
    /// A row of the Events tab: an event the words found, opened in Calendar on its day.
    pub struct EventRowFfi from postio_focus::EventRow {
        pub when: String,
        pub title: String,
        pub location: String,
        pub calendar_name: String,
        pub colour: Option<String>,
        pub focused: bool,
        pub accessible: String,
    }
}

ffi_record! {
    pub struct PersonRowFfi from postio_focus::PersonRow {
        /// Their address: what ↩ searches `from:`.
        pub address: String,
        pub name: String,
        pub initials: String,
        /// "3 messages": the matched messages from and to them.
        pub messages: String,
        /// The newest of those: "26 Sep".
        pub last: String,
        pub focused: bool,
        pub accessible: String,
    }
}

ffi_record! {
    pub struct FileCardFfi from postio_focus::FileCard {
        pub attachment: i64 => id,
        pub message: i64 => id,
        pub kind: String,
        pub preview: FilePreviewFfi => into,
        /// Which of the preview's lines is marked, from the top; none when
        /// only the name matched.
        pub marked: Option<u32>,
        pub name: Vec<RunFfi> => vec,
        /// "Ada Moreno · 26 Sep · 48 KB".
        pub meta: String,
        /// "Sheet ‘Q3’, row 3: Total Atlas budget …", matched words in the
        /// find highlight; empty when only the name matched.
        pub line: Vec<RunFfi> => vec,
        /// "in ‘Re: Atlas Q3 budget’".
        pub subject: String,
        pub focused: bool,
        pub accessible: String,
    }
}

ffi_record! {
    /// A copy of a file for the system: Quick Look on it, or a save panel. The path is in the app's own
    /// temporary folder.
    pub struct FileCopyFfi from (copy: postio_focus::FileCopy) {
        pub path: String = copy.path.to_string_lossy().into_owned(),
        pub name: String,
        pub save: bool = copy.purpose == postio_focus::FilePurpose::Save,
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PopoverRowFfi {
    pub token: u64,
    pub title: String,
    pub detail: Option<String>,
    pub initials: Option<String>,
    /// A label's colour, `#rrggbb`.
    pub color: Option<String>,
    pub count: u64,
    /// Its bar, 0 to 1 of the largest.
    pub share: f64,
    pub checked: bool,
    pub excluded: bool,
    /// `count` as drawn on the row's right: "24", or "24+" when the results were capped and every
    /// count is a floor.
    #[uniffi(default = "")]
    pub count_label: String,
}

// `share` is a share of the largest count, never NaN.
impl Eq for PopoverRowFfi {}

impl From<postio_focus::PopoverRow> for PopoverRowFfi {
    fn from(row: postio_focus::PopoverRow) -> Self {
        Self {
            token: row.token,
            title: row.title,
            detail: row.detail,
            initials: row.initials,
            color: row.color,
            count: row.count,
            share: row.share,
            checked: row.checked,
            excluded: row.excluded,
            count_label: row.count_label,
        }
    }
}

ffi_record! {
    pub struct DatePresetFfi from postio_focus::DatePresetView {
        pub token: u64,
        pub label: String,
        /// Its count; none for Custom….
        pub count: Option<String>,
        pub selected: bool,
    }
}

ffi_record! {
    pub struct PopoverViewFfi from postio_focus::PopoverView {
        pub kind: FilterKindFfi => into,
        /// Its search field's placeholder; empty for Date, which has none.
        pub placeholder: String,
        pub filter: String,
        pub rows: Vec<PopoverRowFfi> => vec,
        /// Its footer's keys: Space toggle, ⌥ -click excludes, ↩ apply.
        pub hints: Vec<KeyHintFfi> => vec,
        pub presets: Vec<DatePresetFfi> => vec,
        pub words: String,
        /// What they became: "→ after:2026-07-01".
        pub parsed: Option<String>,
        pub words_hint: String,
        pub months: Vec<MonthBarFfi> => vec,
        pub result: Option<String>,
        pub range: Option<String>,
    }
}

ffi_record! {
    pub struct SaveViewFfi from postio_focus::SaveView {
        pub title: String,
        pub name_label: String,
        pub name: String,
        pub chips: Vec<String>,
        pub pin: bool,
        pub pin_label: String,
        pub pin_note: String,
        /// The key it will run on (`alt+3`); `None` past the fourth.
        pub pin_key: Option<String>,
        pub notify: bool,
        pub notify_label: String,
        pub notify_note: String,
        pub rolling: bool,
        pub rolling_label: String,
        /// What each way means; `None` when the query has no date and the
        /// switch is not drawn.
        pub rolling_note: Option<String>,
        pub cancel: String,
        pub save: String,
        pub save_key: Option<String>,
    }
}

ffi_record! {
    pub struct MatchCardFfi from postio_focus::MatchCard {
        /// The left column's first line: "Body", "Earlier reply", "Subject",
        /// a file's name.
        pub place: String,
        /// Its second line: "Ada · 26 Sep", where in a file; may be empty.
        pub when: String,
        pub passage: Vec<RunFfi> => vec,
        pub file: bool,
    }
}

ffi_record! {
    pub struct QuickLookViewFfi from postio_focus::QuickLookView {
        pub title: String,
        pub position: String,
        pub walk: Option<KeyHintFfi> => opt,
        pub actions: Vec<KeyHintFfi> => vec,
        pub subject: Vec<RunFfi> => vec,
        pub sender: Vec<RunFfi> => vec,
        pub matches_line: String,
        pub matches_hint: Option<KeyHintFfi> => opt,
        /// One card per match, oldest first, the subject last.
        pub cards: Vec<MatchCardFfi> => vec,
        pub current: Option<u32>,
    }
}

ffi_record! {
    pub struct RelaxationFfi from postio_focus::RelaxationView {
        pub number: u32,
        /// The key that runs it (`1`), for its cap; `None` when unbound.
        pub key: Option<String>,
        pub label: String,
        pub query: String,
        pub count: String,
        pub focused: bool,
    }
}

ffi_record! {
    pub struct NoResultsViewFfi from postio_focus::NoResultsView {
        pub title: String,
        pub body: String,
        /// The looser searches, most first, at most four; empty while counted.
        pub relaxations: Vec<RelaxationFfi> => vec,
        pub counting: Option<String>,
        pub searched: String,
    }
}

ffi_record! {
    pub struct ResultRowFfi from (row: postio_focus::ResultRow) {
        pub id: i64 = row.message.get(),
        pub thread: Option<i64> => opt_id,
        /// Its group, an index into `ResultsViewFfi::groups`.
        pub group: u32,
        /// A top hit: 66 tall, with its reason.
        pub top_hit: bool,
        pub sender: String,
        /// The sender's address: what a click on the name asks the popover
        /// about.
        pub from_address: Option<String>,
        pub unread: bool,
        /// Under the sender on a top hit: "you replied · 3 matches".
        pub reason: Option<String>,
        pub subject: Vec<RunFfi> => vec,
        pub pills: Vec<crate::focus_list::LabelPillFfi> = row.labels.into_iter().map(Into::into).collect(),
        pub attachments: bool,
        pub count_badge: Option<String>,
        /// "3 of 6 messages match", in the passage's place, when several of a
        /// thread's messages matched.
        pub summary: Option<String>,
        /// "body", "quoted text", "subject", a file's name.
        pub source_tag: String,
        pub source_is_file: bool,
        /// The passage, matched words in the find highlight; empty until read.
        pub passage: Vec<RunFfi> => vec,
        pub folder: String,
        pub date: String,
        pub checked: bool,
        pub accessible: String,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SearchWordsFfi {
    pub back: String,
    pub save: String,
    pub sort: String,
    pub best_match: String,
    pub newest: String,
    pub timeline_hint: String,
    pub understood_as: String,
    pub understood_note: String,
    pub query_label: String,
    pub suggestions_label: String,
    pub results_label: String,
    pub files_label: String,
    pub people_label: String,
}

#[uniffi::export]
pub fn focus_search_words() -> SearchWordsFfi {
    use postio_ui::search_view as words;
    SearchWordsFfi {
        back: words::BACK_TO_INBOX.to_owned(),
        save: words::SAVE_SEARCH.to_owned(),
        sort: words::SORT.to_owned(),
        best_match: words::BEST_MATCH.to_owned(),
        newest: words::NEWEST.to_owned(),
        timeline_hint: words::TIMELINE_HINT.to_owned(),
        understood_as: words::UNDERSTOOD_AS.to_owned(),
        understood_note: words::UNDERSTOOD_NOTE.to_owned(),
        query_label: words::A11Y_QUERY.to_owned(),
        suggestions_label: words::A11Y_SUGGESTIONS.to_owned(),
        results_label: words::A11Y_RESULTS.to_owned(),
        files_label: words::A11Y_FILES.to_owned(),
        people_label: words::A11Y_PEOPLE.to_owned(),
    }
}

#[uniffi::export]
pub fn focus_search_row_accessible(
    title: String,
    detail: String,
    folder: Option<String>,
    right: Option<String>,
) -> String {
    postio_ui::search_view::dropdown_row_accessible(
        &title,
        &detail,
        folder.as_deref(),
        right.as_deref(),
    )
}

#[uniffi::export]
pub fn focus_search_checked(n: u64) -> String {
    postio_ui::search_view::checked_line(n)
}

#[uniffi::export]
impl Session {
    /// The arrows rest on the dropdown's row `token` now: what ⌥⌫ from a menu forgets.
    pub fn focus_search_highlighted(&self, token: u64) {
        self.focus_driver()
            .input(postio_focus::Input::SearchHighlighted(token));
    }

    pub fn focus_search_forget(&self, token: u64) {
        self.focus_driver()
            .input(postio_focus::Input::SearchForget(token));
    }

    /// ⌥↩ on the person, label or folder `token`: its chip, excluded.
    pub fn focus_search_exclude(&self, token: u64) {
        self.focus_driver()
            .input(postio_focus::Input::SearchExclude(token));
    }

    /// ⌘↩, or a click on Show all: the main window turns into the results
    /// for what is typed (`FocusQuery`, then `FocusResults`).
    pub fn focus_search_show_all(&self) {
        let _ = self
            .focus_driver()
            .command(postio_core::CommandId::ShowAllResults);
    }

    /// A filter button, a chip's ✕, a popover's check or a timeline drag:
    /// the results' query changes, and `FocusQuery` then `FocusResults`
    /// say how.
    pub fn focus_search_edit(&self, edit: TermEditFfi) {
        self.focus_driver()
            .input(postio_focus::Input::SearchEdit(edit.into()));
    }

    /// A filter button with a popover was pressed: `FocusQuery` rings it
    /// and `FocusPopover` says what to hang from it. A toggle button's kind
    /// opens nothing.
    pub fn focus_search_popover(&self, kind: FilterKindFfi) {
        self.focus_driver()
            .input(postio_focus::Input::SearchPopover(kind.into()));
    }

    /// Space or a click on the open popover's row `token`; `exclude` when
    /// ⌥ was held. The controller decides what that writes.
    pub fn focus_search_popover_toggle(&self, token: u64, exclude: bool) {
        self.focus_driver()
            .input(postio_focus::Input::PopoverToggle { token, exclude });
    }

    pub fn focus_search_popover_filter(&self, text: String) {
        self.focus_driver()
            .input(postio_focus::Input::PopoverFilter(text));
    }

    /// ↩ (`apply`), or Esc and a click away: the popover closes, keeping
    /// its preview or putting back the query it opened on. Not an echo:
    /// the Mac reports the close the toolkit made, and a close the
    /// controller made (`FocusPopover` with none) needs no report.
    pub fn focus_search_popover_done(&self, apply: bool) {
        self.focus_driver()
            .input(postio_focus::Input::PopoverDone { apply });
    }

    pub fn focus_search_date_words(&self, text: String) {
        self.focus_driver()
            .input(postio_focus::Input::DateWords(text));
    }

    pub fn focus_search_date_preset(&self, token: u64) {
        self.focus_driver()
            .input(postio_focus::Input::DatePreset(token));
    }

    /// A drag across the timeline ended over bars `first..=last`, 0 the
    /// oldest (either order): the query's dates become those months.
    pub fn focus_search_months(&self, first: u32, last: u32) {
        self.focus_driver().input(postio_focus::Input::SearchEdit(
            postio_focus::TermEdit::SetMonths { first, last },
        ));
    }

    pub fn focus_search_tab(&self, tab: ResultsTabFfi) {
        self.focus_driver()
            .input(postio_focus::Input::ResultsTab(tab.into()));
    }

    pub fn focus_search_order(&self, order: ConversationOrderFfi) {
        self.focus_driver()
            .input(postio_focus::Input::ResultsOrder(order.into()));
    }

    pub fn focus_search_point(&self, position: u64) {
        self.focus_driver()
            .input(postio_focus::Input::ResultsPoint(position));
    }

    pub fn focus_search_open(&self, position: u64) {
        self.focus_driver()
            .input(postio_focus::Input::ResultsOpen(position));
    }

    /// Save ↩ in the Save popover: the results' query is kept in
    /// `config.toml` under `name`, pinned, notifying and with its dates
    /// rolling as the switches say; the popover goes.
    pub fn focus_search_save(&self, name: String, pin: bool, notify: bool, rolling: bool) {
        self.focus_driver()
            .input(postio_focus::Input::SaveSearchAs {
                name,
                pin,
                notify,
                rolling,
            });
    }

    /// The result at `position`, or `None` while its page is on its way: a miss asks for it, and
    /// `FocusResultsPage` says when. Synchronous.
    pub fn focus_search_row(&self, position: u64) -> Option<ResultRowFfi> {
        self.focus_driver().result_row(position).map(Into::into)
    }

    /// The Files tab's card at `position`, or `None` past the last. Synchronous.
    pub fn focus_search_file(&self, position: u64) -> Option<FileCardFfi> {
        self.focus_driver().result_file(position).map(Into::into)
    }

    /// The People tab's row at `position`, or `None` past the last. Synchronous.
    pub fn focus_search_person(&self, position: u64) -> Option<PersonRowFfi> {
        self.focus_driver().result_person(position).map(Into::into)
    }

    /// The Events tab's row at `position`, or `None` past the last. Synchronous.
    pub fn focus_search_event(&self, position: u64) -> Option<EventRowFfi> {
        self.focus_driver().result_event(position).map(Into::into)
    }

    /// The system's Quick Look on a file, or its save panel, is gone (closed, saved or cancelled):
    /// the copy it was handed is removed. A panel the controller closed (`FocusFileCopy` with none)
    /// needs no report.
    pub fn focus_search_file_done(&self) {
        self.focus_driver().input(postio_focus::Input::FileCopyDone);
    }

    pub fn focus_search_placeholder(&self) -> String {
        postio_ui::search_view::PLACEHOLDER.to_owned()
    }

    pub fn focus_search_resting_placeholder(&self) -> String {
        postio_ui::search_view::RESTING_PLACEHOLDER.to_owned()
    }
}

impl Session {
    pub fn focus_search_row_count(&self) -> u64 {
        self.focus_driver().result_count()
    }
}
