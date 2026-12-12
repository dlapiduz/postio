//! Requests the controller asks of the host and the replies that answer them.

use crate::*;

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Request {
    FocusCounts,
    OpenScope {
        scope: ListScope,
        splices: bool,
    },
    Page {
        page: u32,
        stamp: u64,
        start: u32,
        count: u32,
        wanted: PageRequest,
    },
    Surfaced,
    Send {
        command: Command,
        aims: Vec<MessageTarget>,
        everything: Option<Everything>,
    },
    Post(Command),
    /// Aimed at a view, not mail: which mailboxes to sync is the host's to work out, and with none
    /// the host has nothing to refresh.
    Refresh {
        viewing: Option<postio_core::state::ViewScope>,
    },
    NoteRemoved {
        mailbox: MailboxId,
        messages: Vec<MessageId>,
    },
    Places,
    BarEvents {
        text: String,
        stamp: u64,
    },
    Conversations {
        query: postio_search::ParsedQuery,
        order: postio_search::results::ConversationOrder,
        limit: u32,
        stamp: u64,
    },
    Passages {
        query: postio_search::ParsedQuery,
        hits: Vec<(MessageId, Vec<postio_search::results::Source>)>,
        stamp: u64,
    },
    ResultsPage {
        query: postio_search::ParsedQuery,
        order: postio_search::results::ConversationOrder,
        offset: u32,
        limit: u32,
        stamp: u64,
    },
    ResultsPassages {
        query: postio_search::ParsedQuery,
        hits: Vec<(MessageId, Vec<postio_search::results::Source>)>,
        stamp: u64,
    },
    Files {
        query: postio_search::ParsedQuery,
        stamp: u64,
    },
    People {
        query: postio_search::ParsedQuery,
        stamp: u64,
    },
    AttachmentCopy {
        attachment: postio_model::AttachmentId,
        purpose: FilePurpose,
        stamp: u64,
    },
    RemoveCopy(std::path::PathBuf),
    QuickLookMatches {
        query: postio_search::ParsedQuery,
        key: postio_search::results::ConversationKey,
        stamp: u64,
    },
    Relaxations {
        query: postio_search::ParsedQuery,
        today: jiff::civil::Date,
        stamp: u64,
    },
    Facets {
        query: postio_search::ParsedQuery,
        stamp: u64,
    },
    Suggest {
        prefix: String,
        field: Option<postio_search::query::Field>,
        stamp: u64,
    },
    SuggestQuery {
        words: String,
        saved: Vec<String>,
        stamp: u64,
    },
    AskMail {
        question: String,
        query: postio_search::ParsedQuery,
        stamp: u64,
    },
    LatestFrom {
        address: String,
        stamp: u64,
    },
    ReadThread(ThreadId),
    SetForwardForm {
        draft: Box<postio_model::Draft>,
        form: postio_model::ForwardForm,
    },
    ForwardThread {
        thread: ThreadId,
        form: postio_model::ForwardForm,
    },
    ReplyToLatest {
        draft: Box<postio_model::Draft>,
    },
    RecentSearches,
    RememberSearch {
        query: String,
        /// The search stopped at its walk's cap: `hits` is a floor.
        hits: u64,
        capped: bool,
    },
    ForgetSearch {
        query: String,
    },
    MarkSeen {
        key: String,
    },
    SavedCounts {
        searches: Vec<(String, String)>,
        today: jiff::civil::Date,
    },
    RoleFolder(MailboxRole),
    LastPlace,
    RememberPlace(postio_model::LastPlace),
    Labels {
        message: Option<MessageId>,
        account: Option<AccountId>,
        threads: Vec<postio_model::ThreadId>,
        stamp: u64,
    },
    CreateLabel {
        account: AccountId,
        name: String,
        stamp: u64,
    },
    CreateFolder {
        message: Option<MessageId>,
        account: Option<AccountId>,
        name: String,
        stamp: u64,
    },
    FolderNamed {
        account: AccountId,
        path: String,
        stamp: u64,
    },
    Folders {
        stamp: u64,
    },
    NoteMove(MailboxId),
    Accounts,
    FilteredTabs,
    Filtered {
        reason: Option<String>,
        offset: u32,
        stamp: u64,
    },
    SweepPreview,
    DigestRead {
        delivery: postio_model::DeliveryId,
        summary: bool,
        stamp: u64,
    },
    ThreadSummary {
        message: MessageId,
        stamp: u64,
    },
    CatchUp {
        stamp: u64,
        away: bool,
    },
    ModelInput {
        stamp: u64,
    },
    Unsubscribe(MessageId),
    DigestPreview {
        queries: Vec<String>,
        since: jiff::Timestamp,
        stamp: u64,
    },
    DigestLikeThis {
        message: MessageId,
        stamp: u64,
    },
    EventFromProse {
        message: MessageId,
        stamp: u64,
    },
    ContactFromSignature {
        message: MessageId,
        stamp: u64,
    },
    SuggestReply {
        message: MessageId,
        draft: String,
        stamp: u64,
    },
    TranslateReply {
        answering: MessageId,
        draft: String,
        stamp: u64,
    },
    Rewrite {
        style: postio_ui::compose::RewriteStyle,
        text: String,
        selection: bool,
        stamp: u64,
    },
    DigestWaiting {
        names: Vec<String>,
        stamp: u64,
    },
    DeleteDigestRule {
        name: String,
        stamp: u64,
    },
    SaveDigestRule {
        replacing: Option<String>,
        draft: postio_client::protocol::DigestRuleDraft,
        stamp: u64,
    },
    Vault {
        subject: String,
        stamp: u64,
    },
    CaptureTask {
        /// Its project; `None` for the tasks note.
        project: Option<postio_vault::Project>,
        task: postio_vault::Task,
        stamp: u64,
    },
    CaptureNote {
        note: std::path::PathBuf,
        entry: postio_vault::NoteEntry,
        stamp: u64,
    },
    ContactsOverview,
    Today {
        now: jiff::Timestamp,
        stamp: u64,
    },
    TodayWhy {
        stamp: u64,
        messages: Vec<postio_model::MessageId>,
    },
    ComingUp {
        now: jiff::Timestamp,
        stamp: u64,
    },
    TodayOrder {
        stamp: u64,
        messages: Vec<postio_model::MessageId>,
    },
    OrderReading {
        stamp: u64,
        orders: Vec<(postio_model::OrderId, postio_model::MessageId)>,
    },
    AgendaPage {
        anchor: postio_model::calendar::AgendaAnchor,
        limit: u32,
        stamp: u64,
        placement: Placement,
    },
    EventDetail {
        cursor: postio_model::calendar::AgendaCursor,
        stamp: u64,
    },
    ComposeSubject {
        composition: u64,
        account: postio_model::AccountId,
        text: String,
    },
    ComposeCheck {
        composition: u64,
        token: u64,
        account: postio_model::AccountId,
        text: String,
        answering: Option<postio_model::MessageId>,
        attached: bool,
    },
    CalendarRange {
        from: jiff::Timestamp,
        to: jiff::Timestamp,
        stamp: u64,
    },
    Calendars {
        stamp: u64,
    },
    /// The names typed after "with" in quick add, lowercased, for Contacts to answer.
    Invitees {
        names: Vec<String>,
        stamp: u64,
    },
    SetCalendarShown {
        calendar: postio_model::ids::CalendarId,
        shown: bool,
    },
    SetCalendarDefault {
        calendar: postio_model::ids::CalendarId,
        default_for: Option<postio_model::calendar::CalendarDefault>,
    },
    SetCalendarReminder {
        calendar: postio_model::ids::CalendarId,
        minutes: Option<u32>,
    },
    WorkHours,
    SetWorkHours {
        from: i8,
        to: i8,
    },
    SnoozeReminder {
        event: postio_model::ids::EventId,
        starts: jiff::Timestamp,
        due: jiff::Timestamp,
    },
    CalendarSync {
        stamp: u64,
    },
    SyncCalendarsNow {
        stamp: u64,
    },
    CalendarOffers,
    TurnOnCalendars(postio_model::calendar::TurnOn),
    TurnOffCalendars(postio_model::ids::AccountId),
    EventConflict(postio_model::ids::EventId),
    ResolveConflict {
        event: postio_model::ids::EventId,
        resolution: postio_model::calendar::ConflictResolution,
    },
    EventSearch {
        text: String,
        limit: u32,
        stamp: u64,
    },
    ContactsPage {
        tab: postio_model::ContactTab,
        after: Option<(String, postio_model::ContactId)>,
        skip: u32,
        limit: u32,
        stamp: u64,
        page: u32,
    },
    ContactsFiltered {
        tab: postio_model::ContactTab,
        text: String,
        cap: u32,
        stamp: u64,
    },
    ContactReview {
        first: Vec<postio_model::ContactId>,
    },
    ContactPosition {
        person: postio_model::ContactId,
        tab: postio_model::ContactTab,
    },
    ContactMergeOf(Vec<postio_model::ContactId>),
    ContactGroups,
    ContactSeen(postio_model::ContactId),
    ContactSuggestions,
    ContactSuggestionSet {
        which: postio_model::Suggestion,
        on: bool,
    },
    ContactCard {
        person: postio_model::ContactId,
        stamp: u64,
    },
    ContactGlance {
        address: String,
        stamp: u64,
    },
    FindMessage(MessageId),
    ThreadOf(MessageId),
    DraftBehind {
        message: MessageId,
        command: CommandId,
    },
    Proposals,
    ReviewProposal(postio_model::ProposalId),
    AcceptProposal {
        id: postio_model::ProposalId,
        expect: u64,
    },
    DismissProposal(postio_model::ProposalId),
}

impl Request {
    pub fn first_line(&self) -> Option<postio_search::passage::FirstLine> {
        match self {
            // Neither the dropdown's hits nor the results' rows show a preview: a match after the
            // first line, or the first line's own when it holds the only one.
            Request::Passages { .. } | Request::ResultsPassages { .. } => {
                Some(postio_search::passage::FirstLine::Avoided)
            }
            _ => None,
        }
    }

    /// A newer request of the same lane makes the one before it waste.
    pub fn lane(&self) -> Option<Lane> {
        match self {
            Request::Conversations { .. } => Some(Lane::Conversations),
            Request::BarEvents { .. } => Some(Lane::BarEvents),
            Request::Passages { .. } => Some(Lane::Passages),
            Request::QuickLookMatches { .. } => Some(Lane::Matches),
            Request::Files { .. } => Some(Lane::Files),
            Request::People { .. } => Some(Lane::People),
            Request::EventSearch { .. } => Some(Lane::Events),
            Request::Relaxations { .. } => Some(Lane::Relaxations),
            Request::Facets { .. } => Some(Lane::Facets),
            Request::Suggest { .. } => Some(Lane::Suggest),
            Request::SuggestQuery { .. } => Some(Lane::Suggested),
            Request::AskMail { .. } => Some(Lane::Ask),
            Request::LatestFrom { .. } => Some(Lane::Latest),
            _ => None,
        }
    }
}

/// A failure is carried as its sentence: the controller decides what to show, not how to
/// recover.
/// The host's answer to a reply's translation: `Ok(None)` where nothing could translate.
pub type TranslatedReply = Result<
    Option<Result<postio_client::protocol::Translation, postio_client::protocol::Untranslated>>,
    String,
>;

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Reply {
    FocusCounts(Result<FocusCounts, String>),
    Opened(Opened),
    Page {
        page: u32,
        stamp: u64,
        start: u32,
        count: u32,
        answer: Result<PageAnswer, String>,
    },
    Surfaced(Result<Vec<Surfaced>, String>),
    Noted,
    Sent(Result<(), String>),
    Places(Result<PlacesRead, String>),
    BarEvents {
        stamp: u64,
        answer: Result<u64, String>,
    },
    Conversations {
        stamp: u64,
        answer: Result<Box<postio_search::results::ConversationResults>, String>,
    },
    Passages {
        stamp: u64,
        answer: Result<Vec<(MessageId, Vec<postio_search::results::Match>)>, String>,
    },
    ResultsPage {
        stamp: u64,
        order: postio_search::results::ConversationOrder,
        offset: u32,
        answer: Result<Box<postio_search::results::ConversationResults>, String>,
    },
    ResultsPassages {
        stamp: u64,
        answer: Result<Vec<(MessageId, Vec<postio_search::results::Match>)>, String>,
    },
    Files {
        stamp: u64,
        answer: Result<Vec<postio_search::results::FileHit>, String>,
    },
    People {
        stamp: u64,
        answer: Result<Vec<postio_search::suggest::Person>, String>,
    },
    AttachmentCopy {
        stamp: u64,
        purpose: FilePurpose,
        answer: Result<Option<std::path::PathBuf>, String>,
    },
    QuickLookMatches {
        stamp: u64,
        answer: Result<Vec<postio_search::results::ConversationMatch>, String>,
    },
    Relaxations {
        stamp: u64,
        answer: Result<
            Vec<(
                postio_search::relax::Relaxation,
                postio_search::results::Counted,
            )>,
            String,
        >,
    },
    Facets {
        stamp: u64,
        answer: Result<Box<postio_search::results::ConversationResults>, String>,
    },
    Suggest {
        stamp: u64,
        answer: Result<Box<postio_search::suggest::Suggestions>, String>,
    },
    SuggestedQuery {
        stamp: u64,
        query: Option<postio_ui::search_view::SuggestedQuery>,
    },
    AskedMail {
        stamp: u64,
        answer: postio_client::protocol::AskedMail,
    },
    LatestFrom {
        stamp: u64,
        address: String,
        answer: Result<Box<postio_search::results::ConversationResults>, String>,
    },
    ThreadRead {
        thread: ThreadId,
        view: Result<Option<ThreadView>, String>,
    },
    Forwarded {
        form: postio_model::ForwardForm,
        answer: Result<postio_model::Forwarded, String>,
    },
    RepliedToLatest(Result<Box<postio_model::Draft>, String>),
    RecentSearches(Result<Vec<postio_client::protocol::RecentSearch>, String>),
    SavedCounts(Result<Vec<postio_client::protocol::SavedCount>, String>),
    RoleFolder(Option<(MailboxId, String)>),
    LastPlace(Option<postio_model::Resumed>),
    Labels {
        stamp: u64,
        answer: Result<LabelsRead, String>,
    },
    LabelCreated {
        stamp: u64,
        answer: Result<postio_model::Label, String>,
    },
    FolderAsked {
        stamp: u64,
        answer: Result<(postio_core::InvocationId, AccountId, String), String>,
    },
    FolderCreated {
        stamp: u64,
        answer: Result<postio_model::Mailbox, String>,
    },
    Folders {
        stamp: u64,
        answer: Result<FoldersRead, String>,
    },
    Accounts(Result<AccountsRead, String>),
    FilteredTabs(Result<Vec<(String, u32)>, String>),
    Filtered {
        stamp: u64,
        offset: u32,
        answer: Result<Vec<postio_client::protocol::FilteredRow>, String>,
    },
    SweepPreview(Result<u32, String>),
    DigestRead {
        stamp: u64,
        rows: Result<Vec<postio_model::listing::MessageSummary>, String>,
        summary: Option<postio_model::summary::DigestSummary>,
    },
    ThreadSummary {
        stamp: u64,
        answer: Result<postio_client::protocol::ThreadSummaryReply, String>,
    },
    CaughtUp {
        stamp: u64,
        answer: Result<postio_client::protocol::CatchUpReply, String>,
    },
    ModelInput {
        stamp: u64,
        text: Option<String>,
    },
    Unsubscribed(Result<String, String>),
    DigestPreview {
        stamp: u64,
        answer: Result<postio_client::protocol::DigestPreview, String>,
    },
    LikeThis {
        stamp: u64,
        answer: Result<Option<Vec<String>>, String>,
    },
    EventOffer {
        stamp: u64,
        answer: Result<Option<postio_client::protocol::EventProposal>, String>,
    },
    ContactOffer {
        stamp: u64,
        answer: Result<Option<postio_client::protocol::ContactProposal>, String>,
    },
    ReplySuggested {
        stamp: u64,
        answer: Result<Option<Vec<Vec<String>>>, String>,
    },
    ReplyTranslated {
        stamp: u64,
        answer: TranslatedReply,
    },
    Rewritten {
        stamp: u64,
        answer: Result<Option<String>, String>,
    },
    DigestWaiting {
        stamp: u64,
        answer: Result<Vec<u32>, String>,
    },
    DigestRuleDeleted {
        stamp: u64,
        name: String,
        answer: Result<u32, String>,
    },
    RuleSaved {
        stamp: u64,
        answer: Result<(), String>,
    },
    Vault {
        stamp: u64,
        answer: Result<postio_client::protocol::VaultPicture, String>,
    },
    Captured {
        stamp: u64,
        answer: Result<(), String>,
    },
    ContactsOverview(Result<postio_model::ContactsOverview, String>),
    Coming {
        stamp: u64,
        answer: Result<Vec<postio_model::today::ComingUp>, String>,
    },
    TodayWhy {
        stamp: u64,
        lines: Result<Vec<(postio_model::MessageId, postio_model::today::WhyLine)>, String>,
    },
    TodayOrder {
        stamp: u64,
        order: Result<Vec<postio_model::MessageId>, String>,
    },
    OrderReading {
        stamp: u64,
        lines: Result<Vec<(postio_model::OrderId, postio_model::OrderWords)>, String>,
    },
    Today {
        stamp: u64,
        needs: Result<Vec<postio_model::today::NeedsYou>, String>,
        events: Result<Vec<postio_model::calendar::AgendaEntry>, String>,
        orders: Result<Vec<postio_model::Order>, String>,
        bills: Result<Vec<postio_model::Bill>, String>,
        follow_ups: Result<Vec<postio_model::today::FollowUp>, String>,
    },
    AgendaPage {
        stamp: u64,
        placement: Placement,
        answer: Result<Vec<postio_model::calendar::AgendaEntry>, String>,
    },
    EventDetail {
        stamp: u64,
        answer: Result<Option<Box<postio_model::calendar::EventDetail>>, String>,
    },
    CalendarRange {
        stamp: u64,
        answer: Result<Vec<postio_model::calendar::RangeOccurrence>, String>,
    },
    ComposeSubject {
        composition: u64,
        subject: Result<Option<String>, String>,
    },
    ComposeCheck {
        composition: u64,
        token: u64,
        note: Result<Option<postio_client::protocol::ComposeNote>, String>,
    },
    EventConflict(Result<Option<Box<postio_model::calendar::EventConflict>>, String>),
    ConflictResolved(Result<(), String>),
    Invitees {
        stamp: u64,
        answer: Result<Vec<postio_ui::calendar::quick_add::Invited>, String>,
    },
    WorkHours(Result<(i8, i8), String>),
    Calendars {
        stamp: u64,
        answer: Result<
            (
                Vec<postio_model::calendar::Calendar>,
                Vec<postio_model::Account>,
            ),
            String,
        >,
    },
    CalendarSync {
        stamp: u64,
        answer: Result<Vec<postio_model::calendar::CalendarSync>, String>,
    },
    CalendarOffers(Result<Vec<postio_model::calendar::CalendarOffer>, String>),
    TurnedOn(Result<Result<usize, postio_model::calendar::TurnOnRefusal>, String>),
    TurnedOff(Result<(), String>),
    EventSearch {
        stamp: u64,
        answer: Result<(Vec<postio_model::calendar::AgendaEntry>, Vec<String>), String>,
    },
    ContactsPage {
        stamp: u64,
        page: u32,
        answer: Result<postio_model::ContactsPageRead, String>,
    },
    ContactsFiltered {
        stamp: u64,
        answer: Result<Vec<postio_model::ContactListRow>, String>,
    },
    ContactPosition {
        person: postio_model::ContactId,
        at: Option<u32>,
    },
    ContactReview(Vec<postio_model::MergeGroup>),
    ContactMergeOf(Option<Box<postio_model::MergeGroup>>),
    ContactGroups(Result<Vec<String>, String>),
    ContactSeen(Vec<postio_model::SeenItem>),
    ContactSuggestions(Result<postio_model::ContactSuggestions, String>),
    ContactCard {
        stamp: u64,
        answer: Result<Option<Box<postio_model::ContactCardRead>>, String>,
    },
    /// The person, or `None` for an address the store never saw.
    ContactGlance {
        stamp: u64,
        glance: Result<Option<Box<postio_model::ContactGlance>>, String>,
    },
    FoundMessage {
        message: MessageId,
        row: Option<postio_model::listing::MessageSummary>,
    },
    ThreadOf {
        message: MessageId,
        thread: Option<ThreadId>,
    },
    DraftBehind {
        message: MessageId,
        command: CommandId,
        draft: Option<postio_model::DraftId>,
    },
    Proposals(Result<Vec<postio_model::proposal::Proposal>, String>),
    ProposalReview {
        id: postio_model::ProposalId,
        answer: Result<
            Box<postio_model::proposal::ProposalReview>,
            postio_model::proposal::ProposalRefusal,
        >,
    },
    ProposalAccepted {
        id: postio_model::ProposalId,
        answer: Result<(), postio_model::proposal::ProposalRefusal>,
    },
    ProposalDismissed {
        id: postio_model::ProposalId,
        answer: Result<(), postio_model::proposal::ProposalRefusal>,
    },
}
