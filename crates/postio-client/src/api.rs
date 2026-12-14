//! Commands go down, events come up, and list reads are answered by the store's host in the same
//! process (ADR 0041). `Client` implements `MailStore`, so a frontend cannot tell the difference.

use postio_core::{Command, EventEnvelope, InvocationId, SharedState};
use postio_model::ListScope;
use postio_model::contact_group::RecipientCandidate;
use postio_model::ids::{AccountId, MailboxId, MessageId};
use postio_model::listing::{
    DraftCounts, ListPage, ListRows, MailStore, MessageSummary, PageRequest, Read, StoreError,
};
use postio_model::mailbox::Mailbox;
use postio_model::{Draft, DraftId};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use crate::counting::Counts;
use crate::protocol::{ListMailFound, Queued, Req, Resp};

macro_rules! only {
    ($variant:path) => {
        |answer| match answer {
            $variant(value) => Some(value),
            _ => None,
        }
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("Postio's store is not answering.")]
pub struct Disconnected;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SendError {
    #[error("Postio is shutting down and did not take that.")]
    Stopped,
    #[error(transparent)]
    Disconnected(#[from] Disconnected),
}

pub type Call<'a> = Pin<Box<dyn Future<Output = Result<Resp, Disconnected>> + Send + 'a>>;

pub trait Transport: Send + Sync + 'static {
    /// Handed over by this call, not when first polled: two calls in order reach the host in that
    /// order. Hence `'static`.
    fn call(&self, request: Req) -> Call<'static>;

    fn post(&self, request: Req);

    fn events(&self) -> async_channel::Receiver<EventEnvelope>;
}

impl Req {
    /// True for Focus's search reads, which a keystroke supersedes; a write stopped halfway is
    /// worse than a wasted answer.
    pub fn cancellable(&self) -> bool {
        matches!(
            self,
            Req::Conversations { .. }
                | Req::Passages { .. }
                | Req::ConversationMatches { .. }
                | Req::Files { .. }
                | Req::People { .. }
                | Req::Relaxations { .. }
                | Req::Suggest { .. }
                | Req::RecentSearches
                | Req::SavedCounts { .. }
        )
    }
}

#[derive(Clone)]
pub struct Client {
    transport: Arc<dyn Transport>,
    counts: Arc<Counts>,
    state: SharedState,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client").finish_non_exhaustive()
    }
}

macro_rules! rpc_read {
    ($(#[$meta:meta])* $name:ident($($arg:ident: $ty:ty),* $(,)?) -> $ret:ty => ($req:expr, $asked:expr, $resp:path)) => {
        $(#[$meta])*
        pub async fn $name(&self, $($arg: $ty),*) -> Result<$ret, StoreError> {
            self.read($req, $asked, only!($resp)).await
        }
    };
    ($(#[$meta:meta])* $name:ident($($arg:ident: $ty:ty),* $(,)?) -> $ret:ty => ($req:expr, $asked:expr, *$resp:path)) => {
        $(#[$meta])*
        pub async fn $name(&self, $($arg: $ty),*) -> Result<$ret, StoreError> {
            self.read($req, $asked, only!($resp)).await.map(|v| *v)
        }
    };
    ($(#[$meta:meta])* $name:ident($($arg:ident: $ty:ty),* $(,)?) -> $ret:ty => ($req:expr, $asked:expr, ?$resp:path)) => {
        $(#[$meta])*
        pub async fn $name(&self, $($arg: $ty),*) -> Result<$ret, StoreError> {
            self.read($req, $asked, only!($resp)).await.map(|v| v.map(|v| *v))
        }
    };
}

macro_rules! rpc_done {
    ($(#[$meta:meta])* $name:ident($($arg:ident: $ty:ty),* $(,)?) => ($req:expr, $asked:expr)) => {
        $(#[$meta])*
        pub async fn $name(&self, $($arg: $ty),*) -> Result<(), StoreError> {
            self.done($req, $asked).await
        }
    };
}

macro_rules! rpc_post {
    ($(#[$meta:meta])* $name:ident($($arg:ident: $ty:ty),* $(,)?) => $req:expr) => {
        $(#[$meta])*
        pub fn $name(&self, $($arg: $ty),*) {
            let request = $req;
            self.counts.record(request.family());
            self.transport.post(request);
        }
    };
}

impl Client {
    pub fn new(transport: Arc<dyn Transport>) -> Self {
        Client {
            transport,
            counts: Arc::new(Counts::default()),
            state: SharedState::default(),
        }
    }

    pub fn with_state(mut self, state: SharedState) -> Self {
        self.state = state;
        self
    }

    pub fn counts(&self) -> &Counts {
        &self.counts
    }

    pub fn events(&self) -> async_channel::Receiver<EventEnvelope> {
        self.transport.events()
    }

    rpc_post!(fetch_body(message: MessageId) => Req::FetchBody(message));

    /// Asks for the `parts` now rather than when the send drains (#1690).
    pub async fn fetch_carried(
        &self,
        message: MessageId,
        parts: Vec<String>,
    ) -> Result<postio_model::fetch::PayloadAsk, StoreError> {
        if parts.is_empty() {
            return Ok(postio_model::fetch::PayloadAsk::Local);
        }
        self.read(
            Req::FetchCarried { message, parts },
            "a forward's parts",
            only!(Resp::Carried),
        )
        .await
    }

    rpc_post!(storage_ceiling(max_bytes: Option<u64>) => Req::StorageCeiling(max_bytes));

    async fn call(&self, request: Req) -> Result<Resp, Disconnected> {
        self.counts.record(request.family());
        self.transport.call(request).await
    }

    async fn read<T>(
        &self,
        request: Req,
        asked: &str,
        take: impl FnOnce(Resp) -> Option<T>,
    ) -> Result<T, StoreError> {
        match self.call(request).await {
            Ok(Resp::Failed(error)) => Err(error),
            Ok(answer) => take(answer).ok_or_else(|| unexpected(asked)),
            Err(disconnected) => Err(StoreError::new(disconnected.to_string())),
        }
    }

    rpc_read!(accounts() -> Vec<postio_model::Account> => (Req::Accounts, "the accounts", Resp::Accounts));

    rpc_read!(body(message: MessageId) -> crate::protocol::Body => (Req::Body(message), "a body", Resp::Body));

    rpc_read!(conversation(thread: postio_model::ThreadId) -> Vec<MessageSummary> => (Req::Conversation(thread), "a thread", Resp::Rows));

    rpc_read!(thread(thread: postio_model::ThreadId) -> Option<postio_model::ThreadView> => (Req::Thread(thread), "a thread", ?Resp::Thread));

    rpc_done!(
        /// New replies are archived on arrival, except one addressed to the person alone.
        mute(thread: postio_model::ThreadId) => (Req::Mute(thread), "a mute")
    );

    rpc_done!(unmute(thread: postio_model::ThreadId) => (Req::Unmute(thread), "an unmute"));

    rpc_read!(split(message: MessageId) -> postio_model::ThreadId => (Req::Split(message), "a split", Resp::Split));

    rpc_read!(muted_of(threads: Vec<postio_model::ThreadId>) -> Vec<(postio_model::ThreadId, u32)> => (Req::MutedOf(threads), "the muted threads", Resp::Muted));

    rpc_read!(forward_thread(thread: postio_model::ThreadId, form: postio_model::ForwardForm) -> postio_model::Forwarded => (Req::ForwardThread { thread, form }, "a thread forward", Resp::Forwarded));

    rpc_read!(set_forward_form(draft: Draft, form: postio_model::ForwardForm) -> postio_model::Forwarded => (Req::SetForwardForm { draft: Box::new(draft), form, }, "a forward form", Resp::Forwarded));

    pub async fn reply_to_latest(&self, draft: Draft) -> Result<Draft, StoreError> {
        self.read(
            Req::ReplyToLatest {
                draft: Box::new(draft),
            },
            "a reply to the latest",
            |answer| match answer {
                Resp::Draft(Some(draft)) => Some(*draft),
                _ => None,
            },
        )
        .await
    }

    rpc_read!(unsubscribe(message: MessageId) -> String => (Req::Unsubscribe(message), "an unsubscribe", Resp::Unsubscribed));

    rpc_read!(list_mail(message: MessageId) -> ListMailFound => (Req::ListMail(message), "a list's mail", Resp::ListMail));

    rpc_read!(parts(message: MessageId) -> Vec<postio_model::Attachment> => (Req::Parts(message), "the parts", Resp::Parts));

    rpc_read!(save_part(message: MessageId, attachment: postio_model::ids::AttachmentId, to: std::path::PathBuf) -> std::path::PathBuf => (Req::SavePart { message, attachment, to }, "a saved part", Resp::Saved));

    rpc_read!(open_part(message: MessageId, attachment: postio_model::ids::AttachmentId) -> std::path::PathBuf => (Req::OpenPart { message, attachment }, "a part to open", Resp::Saved));

    rpc_read!(readings(messages: Vec<MessageId>, offline: bool) -> Vec<crate::protocol::Reading> => (Req::Readings { messages, offline }, "a reading", Resp::Readings));

    rpc_read!(thread_readings(thread: postio_model::ThreadId, limit: u32, offline: bool) -> Vec<crate::protocol::Reading> => (Req::ThreadReadings { thread, limit, offline }, "a thread's reading", Resp::Readings));

    rpc_read!(inline_part(message: MessageId, content_id: String) -> Option<(Vec<u8>, String)> => (Req::InlinePart { message, content_id }, "an inline part", Resp::InlinePart));

    pub async fn save_parts(
        &self,
        message: MessageId,
        parts: Vec<(postio_model::ids::AttachmentId, std::path::PathBuf)>,
    ) -> Result<usize, StoreError> {
        let request = Req::SaveParts { message, parts };
        self.read(request, "saved parts", |answer| match answer {
            Resp::SavedParts(failed) => Some(failed as usize),
            _ => None,
        })
        .await
    }

    /// For writes that must land in the order they were made however their answers are awaited.
    fn hand_over<T: Send + 'static>(
        &self,
        request: Req,
        asked: &'static str,
        take: fn(Resp) -> Option<T>,
    ) -> impl Future<Output = Result<T, StoreError>> + Send + 'static {
        self.counts.record(request.family());
        let answer = self.transport.call(request);
        async move {
            match answer.await {
                Ok(Resp::Failed(error)) => Err(error),
                Ok(answer) => take(answer).ok_or_else(|| unexpected(asked)),
                Err(disconnected) => Err(StoreError::new(disconnected.to_string())),
            }
        }
    }

    pub fn save_draft(
        &self,
        generation: u64,
        draft: Draft,
    ) -> impl Future<Output = Result<DraftId, StoreError>> + Send + 'static {
        let request = Req::SaveDraft {
            generation,
            draft: Box::new(draft),
        };
        self.hand_over(request, "a saved draft", only!(Resp::DraftSaved))
    }

    pub fn queue_send(
        &self,
        generation: u64,
        draft: Draft,
        at: Option<jiff::Timestamp>,
    ) -> impl Future<Output = Result<Queued, StoreError>> + Send + 'static {
        let request = Req::QueueSend {
            generation,
            draft: Box::new(draft),
            at,
        };
        self.hand_over(request, "a queued send", only!(Resp::Queued))
    }

    pub fn discard_draft(
        &self,
        generation: u64,
        known: Option<DraftId>,
    ) -> impl Future<Output = Result<(), StoreError>> + Send + 'static {
        let request = Req::DiscardDraft { generation, known };
        self.hand_over(request, "a discard", |answer| match answer {
            Resp::Done => Some(()),
            _ => None,
        })
    }

    rpc_read!(recipients(account: AccountId, prefix: String) -> Vec<RecipientCandidate> => (Req::Recipients { account, prefix }, "recipients", Resp::Recipients));

    rpc_done!(take_back_filter(entry: &str, kind: Option<&str>) => (Req::TakeBackFilter { entry: entry.to_owned(), kind: kind.map(str::to_owned) }, "taking back a filter entry"));

    rpc_read!(treatments() -> Vec<(String, String)> => (Req::Treatments, "the senders' treatments", Resp::Treatments));

    rpc_done!(set_treatment(address: &str, treatment: Option<&str>) => (Req::SetTreatment { address: address.to_owned(), treatment: treatment.map(str::to_owned) }, "a sender's treatment"));

    rpc_read!(
        /// `None` for an address the store never saw.
        contact_for_address(address: &str) -> Option<postio_model::Contact> => (Req::ContactForAddress(address.to_owned()), "the person at an address", ?Resp::ContactFor)
    );

    rpc_read!(contact_glance(address: &str) -> Option<postio_model::ContactGlance> => (Req::ContactGlance(address.to_owned()), "the person at an address, at a glance", ?Resp::ContactGlance));

    rpc_read!(contacts_page(tab: postio_model::ContactTab, after: Option<(String, postio_model::ContactId)>, skip: u32, limit: u32) -> postio_model::ContactsPageRead => (Req::ContactsPage { tab, after, skip, limit, }, "a page of contacts", Resp::ContactsPage));

    rpc_read!(agenda_page(anchor: postio_model::calendar::AgendaAnchor, limit: u32) -> Vec<postio_model::calendar::AgendaEntry> => (Req::AgendaPage { anchor, limit }, "a page of the agenda", Resp::AgendaPage));

    rpc_read!(calendars() -> Vec<postio_model::calendar::Calendar> => (Req::Calendars, "the calendars", Resp::Calendars));

    rpc_read!(calendar_sync() -> Vec<postio_model::calendar::CalendarSync> => (Req::CalendarSync, "the calendars' sync", Resp::CalendarSync));

    rpc_read!(sync_calendars_now() -> Vec<postio_model::calendar::CalendarSync> => (Req::SyncCalendarsNow, "syncing the calendars", Resp::CalendarSync));

    rpc_read!(set_calendar_shown(calendar: postio_model::ids::CalendarId, shown: bool) -> Vec<postio_model::calendar::Calendar> => (Req::SetCalendarShown { calendar, shown }, "showing a calendar", Resp::Calendars));

    rpc_read!(set_calendar_reminder(calendar: postio_model::ids::CalendarId, minutes: Option<u32>) -> Vec<postio_model::calendar::Calendar> => (Req::SetCalendarReminder { calendar, minutes }, "a calendar's default reminder", Resp::Calendars));

    rpc_done!(snooze_reminder(event: postio_model::ids::EventId, starts: jiff::Timestamp, due: jiff::Timestamp) => (Req::SnoozeReminder { event, starts, due }, "snoozing a reminder"));

    rpc_done!(turn_off_calendars(account: postio_model::ids::AccountId) => (Req::TurnOffCalendars(account), "turning an account's calendars off"));

    rpc_read!(calendar_offers() -> Vec<postio_model::calendar::CalendarOffer> => (Req::CalendarOffers, "the accounts' calendars", Resp::CalendarOffers));

    rpc_read!(turn_on_calendars(asked: postio_model::calendar::TurnOn) -> Result<usize, postio_model::calendar::TurnOnRefusal> => (Req::TurnOnCalendars(asked), "turning on an account's calendars", Resp::TurnedOn));

    rpc_read!(work_hours() -> (i8, i8) => (Req::WorkHours, "the work hours", Resp::WorkHours));

    rpc_read!(set_work_hours(from: i8, to: i8) -> (i8, i8) => (Req::SetWorkHours { from, to }, "setting the work hours", Resp::WorkHours));

    rpc_read!(set_calendar_default(calendar: postio_model::ids::CalendarId, default_for: Option<postio_model::calendar::CalendarDefault>) -> Vec<postio_model::calendar::Calendar> => (Req::SetCalendarDefault { calendar, default_for, }, "choosing a default calendar", Resp::Calendars));

    rpc_read!(occurrences_in(from: jiff::Timestamp, to: jiff::Timestamp) -> Vec<postio_model::calendar::RangeOccurrence> => (Req::OccurrencesIn { from, to }, "what falls in a range", Resp::OccurrencesIn));

    rpc_read!(event_conflict(event: postio_model::ids::EventId) -> Option<Box<postio_model::calendar::EventConflict>> => (Req::EventConflict(event), "an event's conflict", Resp::EventConflict));

    rpc_done!(resolve_conflict(event: postio_model::ids::EventId, resolution: postio_model::calendar::ConflictResolution) => (Req::ResolveConflict { event, resolution }, "settling an event's conflict"));

    rpc_read!(clashes(query: postio_model::calendar::ClashQuery) -> Vec<postio_model::calendar::RangeOccurrence> => (Req::Clashes(query), "what a time clashes with", Resp::Clashes));

    rpc_read!(event_detail(cursor: postio_model::calendar::AgendaCursor) -> Option<Box<postio_model::calendar::EventDetail>> => (Req::EventDetail(cursor), "an event", Resp::EventDetail));

    pub async fn event_search(
        &self,
        text: &str,
        limit: u32,
    ) -> Result<(Vec<postio_model::calendar::AgendaEntry>, Vec<String>), StoreError> {
        self.read(
            Req::EventSearch {
                text: text.to_owned(),
                limit,
            },
            "a calendar search",
            |resp| match resp {
                Resp::EventSearch { entries, ignored } => Some((entries, ignored)),
                _ => None,
            },
        )
        .await
    }

    rpc_read!(calendar_window() -> postio_model::calendar::CalendarWindowState => (Req::CalendarWindow, "the calendar window", Resp::CalendarWindow));

    rpc_done!(set_calendar_window(state: postio_model::calendar::CalendarWindowState) => (Req::SetCalendarWindow(state), "the calendar window"));

    rpc_read!(last_place() -> Option<postio_model::Resumed> => (Req::LastPlace, "the last place", Resp::LastPlace));

    rpc_post!(keep_last_place(place: postio_model::LastPlace) => Req::SetLastPlace(place));

    rpc_read!(contacts_filtered(tab: postio_model::ContactTab, text: &str, cap: u32) -> Vec<postio_model::ContactListRow> => (Req::ContactsFiltered { tab, text: text.to_owned(), cap }, "the contacts matching a filter", Resp::ContactsFiltered));

    rpc_read!(contacts_overview() -> postio_model::ContactsOverview => (Req::ContactsOverview, "the contacts overview", Resp::ContactsOverview));

    rpc_read!(contact_card(person: postio_model::ContactId) -> Option<postio_model::ContactCardRead> => (Req::ContactCard(person), "a contact's card", ?Resp::ContactCard));

    rpc_read!(contacts_sync_plan(records: Vec<postio_contact_sync::ExternalRecord>, scope: postio_contact_sync::Scope, mode: postio_contact_sync::Mode) -> postio_contact_sync::Plan => (Req::ContactsSyncPlan { records, scope, mode }, "the sync plan", *Resp::ContactsSyncPlan));

    rpc_read!(
        /// Only if `shown` is still the plan's fingerprint.
        contacts_sync_bring_in(records: Vec<postio_contact_sync::ExternalRecord>, scope: postio_contact_sync::Scope, mode: postio_contact_sync::Mode, shown: u64) -> postio_contact_sync::BroughtIn => (Req::ContactsSyncBringIn { records, scope, mode, shown }, "bringing contacts in", *Resp::ContactsBroughtIn)
    );

    rpc_read!(import_contacts(bytes: Vec<u8>) -> postio_model::card::ImportSummary => (Req::ContactsImport(bytes), "an import", *Resp::ContactsImported));

    pub async fn export_contacts(&self) -> Result<(String, usize), StoreError> {
        self.read(Req::ContactsExport, "an export", |answer| match answer {
            Resp::ContactsExported(text, count) => Some((text, count)),
            _ => None,
        })
        .await
    }

    rpc_read!(contact_review(first: Vec<postio_model::ContactId>) -> Vec<postio_model::MergeGroup> => (Req::ContactReview(first), "the review", Resp::ContactReview));

    rpc_read!(contact_position(person: postio_model::ContactId, tab: postio_model::ContactTab) -> Option<u32> => (Req::ContactPosition(person, tab), "a person's place in the list", Resp::ContactPosition));

    rpc_read!(contact_merge_of(ids: Vec<postio_model::ContactId>) -> Option<postio_model::MergeGroup> => (Req::ContactMergeOf(ids), "the records to merge", ?Resp::ContactMergeOf));

    rpc_read!(contact_suggestions() -> postio_model::ContactSuggestions => (Req::ContactSuggestions, "the Suggestions switches", Resp::ContactSuggestions));

    rpc_read!(set_contact_suggestion(which: postio_model::Suggestion, on: bool) -> postio_model::ContactSuggestions => (Req::ContactSuggestionSet(which, on), "a Suggestions switch", Resp::ContactSuggestions));

    rpc_read!(contact_seen(person: postio_model::ContactId) -> Vec<postio_model::SeenItem> => (Req::ContactSeen(person), "what the mail says", Resp::ContactSeen));

    rpc_read!(contact_groups() -> Vec<String> => (Req::ContactGroups, "the contact groups", Resp::ContactGroups));

    rpc_read!(recipient_directory(account: AccountId) -> crate::protocol::RecipientDirectory => (Req::RecipientDirectory(account), "the recipient directory", Resp::RecipientDirectory));

    rpc_read!(correspondents(account: AccountId) -> Vec<postio_model::Contact> => (Req::Correspondents(account), "correspondents", Resp::Correspondents));

    rpc_read!(labels(account: AccountId) -> Vec<postio_model::Label> => (Req::Labels(account), "labels", Resp::Labels));

    rpc_read!(label_counts(account: AccountId) -> Vec<(postio_model::LabelId, u32)> => (Req::LabelCounts(account), "label counts", Resp::LabelCounts));

    rpc_read!(create_label(account: AccountId, name: String) -> Option<postio_model::Label> => (Req::CreateLabel { account, name }, "a new label", Resp::Label));

    rpc_read!(thread_labels(threads: Vec<postio_model::ThreadId>) -> Vec<(postio_model::ThreadId, postio_model::Label)> => (Req::ThreadLabels(threads), "labels", Resp::ThreadLabels));

    rpc_read!(needs_you(now: jiff::Timestamp) -> Vec<postio_model::today::NeedsYou> => (Req::NeedsYou { now }, "what needs you", Resp::NeedsYou));

    rpc_read!(on_the_way(now: jiff::Timestamp) -> Vec<postio_model::Order> => (Req::OnTheWay { now }, "what is on the way", Resp::OnTheWay));

    rpc_read!(follow_ups_waiting() -> Vec<postio_model::today::FollowUp> => (Req::FollowUpsWaiting, "the replies awaited", Resp::FollowUpsWaiting));

    rpc_read!(bills_due() -> Vec<postio_model::Bill> => (Req::BillsDue, "the bills due", Resp::BillsDue));

    rpc_read!(
        /// Asks the model for any message without a cached line; empty with the switch off.
        today_why(messages: Vec<MessageId>) -> Vec<(MessageId, postio_model::today::WhyLine)> => (Req::TodayWhy(messages), "why these need you", Resp::TodayWhy)
    );

    rpc_read!(
        /// The model's order of these messages, most pressing first; empty until it has one, or with
        /// the switch off.
        today_order(messages: Vec<MessageId>) -> Vec<MessageId> => (Req::TodayOrder(messages), "the order of what needs you", Resp::TodayOrder)
    );

    rpc_read!(
        /// What the model reads in each order's latest mail; reads what is not yet kept.
        order_reading(orders: Vec<(postio_model::OrderId, MessageId)>) -> Vec<(postio_model::OrderId, postio_model::OrderWords)> => (Req::OrderReading(orders), "what the orders say", Resp::OrderReading)
    );

    rpc_read!(focus_counts() -> crate::protocol::FocusCounts => (Req::FocusCounts, "Focus's counts", Resp::FocusCounts));

    rpc_read!(undo_top() -> Option<String> => (Req::UndoTop, "the undo top", Resp::UndoTop));

    rpc_read!(reply_source(message: MessageId) -> Option<(postio_model::Message, postio_model::Account)> => (Req::ReplySource(message), "a reply source", ?Resp::ReplySource));

    rpc_read!(draft_behind(message: MessageId) -> Option<Draft> => (Req::DraftBehind(message), "a draft", ?Resp::Draft));

    rpc_read!(draft_by_id(draft: DraftId) -> Option<Draft> => (Req::DraftById(draft), "a draft", ?Resp::Draft));

    rpc_read!(cancel_send(draft: DraftId) -> Option<Draft> => (Req::CancelSend(draft), "a cancelled send", ?Resp::Draft));

    rpc_read!(send_failure(draft: DraftId) -> Option<String> => (Req::SendFailure(draft), "a send failure", Resp::SendFailure));

    rpc_read!(default_signature(account: AccountId, selected: Option<MailboxId>) -> Option<postio_model::SignatureId> => (Req::DefaultSignature { account, selected }, "a signature", Resp::Signature));

    pub async fn attach(
        &self,
        path: std::path::PathBuf,
    ) -> Result<Option<postio_model::Attachment>, StoreError> {
        self.attach_as(path, None).await
    }

    rpc_read!(attach_as(path: std::path::PathBuf, mime_type: Option<String>) -> Option<postio_model::Attachment> => (Req::Attach { path, mime_type }, "an attachment", Resp::Attached));

    rpc_read!(attachment_bytes(blob: postio_model::ids::BlobId) -> Option<Vec<u8>> => (Req::AttachmentBytes(blob), "an attachment's bytes", Resp::Bytes));

    rpc_read!(recover_draft(account: AccountId) -> Option<Draft> => (Req::RecoverDraft(account), "a recovered draft", ?Resp::Draft));

    rpc_read!(attach_remote_image(draft: postio_model::DraftId, href: String) -> Result<postio_model::Attachment, postio_ui::compose::RemoteRefusal> => (Req::AttachRemoteImage { draft, href }, "a remote image", Resp::RemoteImage));

    rpc_read!(inline_image(bytes: Vec<u8>, mime_type: String) -> Option<postio_model::Attachment> => (Req::InlineImage { bytes, mime_type }, "an inline image", Resp::Attached));

    rpc_done!(account(op: crate::protocol::AccountOp) => (Req::Account(op), "an account change"));

    pub async fn discover(
        &self,
        address: String,
    ) -> Result<postio_ui::onboarding::Status, StoreError> {
        self.discover_until(address, crate::protocol::Stop::new())
            .await
    }

    rpc_read!(
        /// A stopped probe answers as one that found nothing.
        discover_until(address: String, stop: crate::protocol::Stop) -> postio_ui::onboarding::Status => (Req::Discover { address, stop }, "discovery", *Resp::Onboarding)
    );

    pub async fn begin_oauth(
        &self,
        submission: postio_ui::onboarding::Submission,
    ) -> Result<postio_ui::onboarding::BrowserSignIn, StoreError> {
        self.begin_oauth_then(submission, crate::protocol::AfterSave::Sync)
            .await
    }

    rpc_read!(begin_oauth_then(submission: postio_ui::onboarding::Submission, then: crate::protocol::AfterSave) -> postio_ui::onboarding::BrowserSignIn => (Req::BeginOAuth { submission: Box::new(submission), then }, "a sign-in", *Resp::Consent));

    rpc_done!(finish_oauth(address: String) => (Req::FinishOAuth(address), "a finished sign-in"));

    rpc_done!(cancel_oauth(address: String) => (Req::CancelOAuth(address), "a cancelled sign-in"));

    pub async fn add_account(
        &self,
        submission: postio_ui::onboarding::Submission,
    ) -> Result<(), StoreError> {
        self.add_account_then(submission, crate::protocol::AfterSave::Sync)
            .await
    }

    rpc_done!(add_account_then(submission: postio_ui::onboarding::Submission, then: crate::protocol::AfterSave) => (Req::AddAccount { submission: Box::new(submission), then, }, "a new account"));

    rpc_read!(search(search: crate::protocol::Search) -> Option<crate::protocol::Found> => (Req::Search(search), "a search", Resp::Found));

    rpc_read!(search_page(account: postio_model::AccountScope, query: String, mailboxes: Vec<postio_model::MailboxId>, newest_first: bool, offset: u32, limit: u32) -> Option<postio_search::results::SearchPage> => (Req::SearchPage { account, query, mailboxes, newest_first, offset, limit, }, "a page of a search", Resp::SearchPage));

    rpc_read!(mail_stats(account: postio_model::AccountScope, query: String, mailboxes: Vec<postio_model::MailboxId>, group_by: postio_search::results::GroupBy, groups: u32) -> Option<postio_search::results::MailStats> => (Req::MailStats { account, query, mailboxes, group_by, groups, }, "counts of a search", Resp::Stats));

    #[doc(hidden)]
    pub async fn search_hits(
        &self,
        account: postio_model::AccountScope,
        query: postio_search::ParsedQuery,
        scope: postio_search::facets::Scope,
        order: postio_search::ResultOrder,
        snippets: u32,
    ) -> Result<Option<postio_search::SearchResults>, StoreError> {
        let request = Req::SearchHits {
            account,
            query,
            scope,
            order,
            snippets,
        };
        self.read(request, "a search", |answer| match answer {
            Resp::Hits(found) => Some(found.map(|hits| hits.0)),
            _ => None,
        })
        .await
    }

    rpc_read!(facets(account: postio_model::AccountScope, query: postio_search::ParsedQuery, scope: postio_search::facets::Scope) -> Option<postio_search::facets::Facets> => (Req::Facets { account, query, scope }, "the facet counts", Resp::Facets));

    pub async fn conversations(
        &self,
        account: postio_model::AccountScope,
        query: postio_search::ParsedQuery,
        order: postio_search::results::ConversationOrder,
        offset: u32,
        limit: u32,
    ) -> Result<Option<postio_search::results::ConversationResults>, StoreError> {
        let request = Req::Conversations {
            account,
            query,
            order,
            offset,
            limit,
        };
        self.read(request, "a search", |answer| match answer {
            Resp::Conversations(found) => Some(found.map(|found| found.0)),
            _ => None,
        })
        .await
    }

    rpc_read!(passages(query: postio_search::ParsedQuery, hits: Vec<(MessageId, Vec<postio_search::results::Source>)>, first_line: postio_search::passage::FirstLine) -> Vec<(MessageId, Vec<postio_search::results::Match>)> => (Req::Passages { query, hits, first_line, }, "the passages", Resp::Passages));

    rpc_read!(conversation_matches(query: postio_search::ParsedQuery, key: postio_search::results::ConversationKey) -> Vec<postio_search::results::ConversationMatch> => (Req::ConversationMatches { query, key }, "a thread's matches", Resp::Matches));

    rpc_read!(files(account: postio_model::AccountScope, query: postio_search::ParsedQuery, offset: u32, limit: u32) -> Vec<postio_search::results::FileHit> => (Req::Files { account, query, offset, limit }, "the files", Resp::Files));

    rpc_read!(people(account: postio_model::AccountScope, query: postio_search::ParsedQuery, offset: u32, limit: u32) -> Vec<postio_search::suggest::Person> => (Req::People { account, query, offset, limit }, "the people", Resp::People));

    rpc_read!(attachment_copy(attachment: postio_model::ids::AttachmentId, dir: std::path::PathBuf) -> Option<std::path::PathBuf> => (Req::AttachmentCopy { attachment, dir }, "a copy of a file", Resp::Path));

    rpc_read!(relaxations(account: postio_model::AccountScope, query: postio_search::ParsedQuery, today: jiff::civil::Date) -> Vec<(postio_search::relax::Relaxation, postio_search::results::Counted)> => (Req::Relaxations { account, query, today }, "the ways out", Resp::Relaxed));

    rpc_read!(suggest(account: postio_model::AccountScope, prefix: String, field: Option<postio_search::query::Field>) -> postio_search::suggest::Suggestions => (Req::Suggest { account, prefix, field }, "the suggestions", *Resp::Suggestions));

    rpc_read!(recent_searches() -> Vec<crate::protocol::RecentSearch> => (Req::RecentSearches, "the recent searches", Resp::Recent));

    rpc_done!(remember_search(query: String, hits: u64, capped: bool) => (Req::RememberSearch { query, hits, capped, }, "a remembered search"));

    rpc_done!(mark_seen(key: String) => (Req::MarkSeen(key), "a saved search seen"));

    rpc_done!(forget_search(query: String) => (Req::ForgetSearch(query), "a forgotten search"));

    rpc_read!(saved_counts(account: postio_model::AccountScope, today: jiff::civil::Date, searches: Vec<(String, String)>) -> Vec<crate::protocol::SavedCount> => (Req::SavedCounts { account, today, searches }, "the saved searches' counts", Resp::SavedCounts));

    rpc_read!(stored_body(message: MessageId) -> postio_model::MessageBody => (Req::StoredBody(message), "a body", Resp::StoredBody));

    rpc_read!(print_messages(message: MessageId) -> crate::protocol::PrintMessages => (Req::PrintMessages(message), "a conversation to print", *Resp::PrintMessages));

    rpc_read!(export_messages(messages: Vec<(MessageId, std::path::PathBuf)>) -> Vec<std::path::PathBuf> => (Req::ExportMessages(messages), "an export", Resp::Exported));

    rpc_read!(account_settings(weights: bool) -> Vec<crate::protocol::AccountSettings> => (Req::AccountSettings { weights }, "the account settings", Resp::AccountSettings));

    rpc_done!(edit_account(account: AccountId, field: crate::protocol::AccountField) => (Req::EditAccount(account, field), "an account edit"));

    rpc_done!(save_signature(account: AccountId, signature: Option<postio_model::SignatureId>, name: String, text: String) => (Req::SaveSignature { account, signature, name, text }, "a saved signature"));

    rpc_done!(delete_signature(signature: postio_model::SignatureId) => (Req::DeleteSignature(signature), "a removed signature"));

    rpc_done!(rebuild_index(account: AccountId) => (Req::RebuildIndex(account), "a rebuilt index"));

    rpc_read!(egress_log(limit: u32) -> Vec<postio_model::egress::EgressEvent> => (Req::EgressLog(limit), "the egress log", Resp::Egress));

    rpc_read!(privacy_log() -> crate::protocol::PrivacyLog => (Req::PrivacyLog, "the privacy log", Resp::Privacy));

    rpc_read!(set_backfill_excluded(mailbox: MailboxId, excluded: bool) -> Vec<Mailbox> => (Req::SetBackfillExcluded { mailbox, excluded }, "a folder's backfill", Resp::Mailboxes));

    rpc_read!(orientation_seen() -> bool => (Req::OrientationSeen, "the orientation", Resp::Seen));

    rpc_done!(retire_orientation() => (Req::RetireOrientation, "the orientation"));

    rpc_read!(move_recent() -> Vec<MailboxId> => (Req::MoveRecent, "recent moves", Resp::MoveRecent));

    rpc_read!(account_of(message: MessageId) -> Option<AccountId> => (Req::AccountOf(message), "a message's account", Resp::AccountOf));

    rpc_read!(held(messages: Vec<MessageId>) -> Vec<(MessageId, String, bool)> => (Req::Held(messages), "held mail", Resp::Held));

    rpc_read!(digest_waiting(rules: Vec<String>) -> Vec<u32> => (Req::DigestWaiting(rules), "what the rules hold", Resp::Counts));

    rpc_read!(delivery_messages(delivery: postio_model::DeliveryId) -> Vec<postio_model::listing::MessageSummary> => (Req::DeliveryMessages(delivery), "a digest's messages", Resp::Rows));

    rpc_read!(filtered_tabs() -> Vec<(String, u32)> => (Req::FilteredTabs, "the filtered tabs", Resp::FilteredTabs));

    rpc_read!(filtered(reason: Option<String>, offset: u32, limit: u32) -> Vec<crate::protocol::FilteredRow> => (Req::Filtered { reason, offset, limit, }, "filtered mail", Resp::Filtered));

    rpc_done!(note_move(mailbox: MailboxId) => (Req::NoteMove(mailbox), "a recent move"));

    rpc_done!(
        #[doc(hidden)]
        save_account(submission: postio_ui::onboarding::Submission, backend: postio_model::account::Backend) => (Req::SaveAccount { submission: Box::new(submission), backend }, "a saved account")
    );

    rpc_read!(propose(account: AccountId, query: String) -> Result<postio_model::proposal::Proposal, postio_model::proposal::ProposalRefusal> => (Req::Propose { account, query }, "a proposal", Resp::Proposed));

    rpc_read!(proposals() -> Vec<postio_model::proposal::Proposal> => (Req::Proposals, "the proposals", Resp::Proposals));

    pub async fn review_proposal(
        &self,
        id: postio_model::ProposalId,
    ) -> Result<
        Result<postio_model::proposal::ProposalReview, postio_model::proposal::ProposalRefusal>,
        StoreError,
    > {
        self.read(
            Req::ReviewProposal(id),
            "a proposal's review",
            only!(Resp::ProposalReview),
        )
        .await
        .map(|review| review.map(|review| *review))
    }

    rpc_read!(accept_proposal(id: postio_model::ProposalId, expect: u64) -> Result<InvocationId, postio_model::proposal::ProposalRefusal> => (Req::AcceptProposal { id, expect }, "an accepted proposal", Resp::ProposalAccepted));

    rpc_read!(dismiss_proposal(id: postio_model::ProposalId) -> Result<(), postio_model::proposal::ProposalRefusal> => (Req::DismissProposal(id), "a dismissed proposal", Resp::ProposalDismissed));

    rpc_read!(sweep_preview() -> u32 => (Req::SweepPreview, "a sweep's count", Resp::Count));

    rpc_read!(
        /// Fetched on this call and no other when not here: the person asked for these bytes by name.
        raw_source(message: MessageId) -> Vec<u8> => (Req::RawSource(message), "the message's source", Resp::RawSource)
    );

    rpc_read!(source_view(message: MessageId, offline: bool) -> postio_ui::source::SourceView => (Req::SourceView { message, offline }, "the message's source", *Resp::SourceView));

    rpc_read!(gnupg_keyring(on: bool) -> postio_ui::settings::GnupgKeyring => (Req::GnupgKeyring { on }, "the GnuPG keyring", Resp::GnupgKeyring));

    rpc_read!(import_keys(from: crate::protocol::ImportFrom) -> postio_ui::source::Imported => (Req::ImportKeys(from), "the key import", Resp::Imported));

    rpc_read!(surfaced() -> Vec<postio_model::listing::Surfaced> => (Req::Surfaced, "the surfaced rows", Resp::Surfaced));

    rpc_read!(vault(subject: &str) -> crate::protocol::VaultPicture => (Req::Vault { subject: subject.to_owned() }, "the vault", Resp::Vault));

    rpc_read!(
        /// Appends exactly one line, the note's own bytes untouched.
        capture_task(project: Option<postio_vault::Project>, task: postio_vault::Task) -> postio_vault::Captured => (Req::CaptureTask { project, task }, "the task written to the vault", Resp::Captured)
    );

    rpc_read!(capture_note(note: std::path::PathBuf, entry: postio_vault::NoteEntry) -> postio_vault::Captured => (Req::CaptureNote { note, entry }, "the note written to the vault", Resp::Captured));

    rpc_read!(digest_like_this(message: MessageId) -> Option<crate::protocol::LikeThisRule> => (Req::DigestLikeThis(message), "a rule for mail like this", Resp::DigestLikeThis));

    rpc_read!(describe_image(attachment: postio_model::ids::AttachmentId) -> Option<String> => (Req::DescribeImage(attachment), "a description of an image", Resp::ImageDescription));

    rpc_read!(rules_from_words(sentence: &str) -> Option<crate::protocol::RulesProposal> => (Req::RulesFromWords(sentence.to_owned()), "rules from a sentence", Resp::RulesFromWords));

    rpc_read!(suggest_reply(message: MessageId, draft: String) -> Option<Vec<Vec<String>>> => (Req::SuggestReply { message, draft }, "a suggested reply", Resp::SuggestReply));

    rpc_read!(rewrite(style: postio_ui::compose::RewriteStyle, text: String) -> Option<String> => (Req::Rewrite { style, text }, "a rewrite", Resp::Rewrite));

    rpc_read!(
        /// A subject for what was written, `None` when no model answers or the switch is off.
        compose_subject(account: postio_model::AccountId, text: String) -> Option<String> => (Req::ComposeSubject { account, text }, "a subject", Resp::ComposeSubject)
    );

    rpc_read!(attachment_summary(attachment: postio_model::ids::AttachmentId) -> Option<postio_model::summary::AttachmentSummary> => (Req::AttachmentSummary(attachment), "what is in an attachment", Resp::AttachmentSummary));

    rpc_read!(event_from_prose(message: MessageId) -> Option<crate::protocol::EventProposal> => (Req::EventFromProse(message), "an event from a message", Resp::EventFromProse));

    rpc_read!(coming_up(now: jiff::Timestamp) -> Vec<postio_model::today::ComingUp> => (Req::ComingUp(now), "what is coming up", Resp::ComingUp));

    rpc_read!(contact_from_signature(message: MessageId) -> Option<crate::protocol::ContactProposal> => (Req::ContactFromSignature(message), "contact details from a signature", Resp::ContactFromSignature));

    rpc_done!(save_filter_rules(rules: Vec<crate::protocol::ProposedRule>) => (Req::SaveFilterRules(rules), "saved filter rules"));

    rpc_done!(unsave_filter_rules(rules: Vec<crate::protocol::ProposedRule>) => (Req::UnsaveFilterRules(rules), "taken back filter rules"));

    rpc_read!(
        /// `None` when nothing is wrong, no model answers, or the switch is off.
        compose_check(account: postio_model::AccountId, text: String, answering: Option<MessageId>, attached: bool) -> Option<crate::protocol::ComposeNote> => (Req::ComposeCheck { account, text, answering, attached, }, "a check of the draft", Resp::ComposeCheck)
    );

    rpc_read!(digest_summary(delivery: postio_model::DeliveryId) -> Option<postio_model::summary::DigestSummary> => (Req::DigestSummary(delivery), "a digest's summary", Resp::DigestSummary));

    rpc_read!(thread_summary(message: MessageId) -> crate::protocol::ThreadSummaryReply => (Req::ThreadSummary(message), "a thread's summary", Resp::ThreadSummary));

    rpc_read!(catch_up(away: bool) -> crate::protocol::CatchUpReply => (Req::CatchUp { away }, "a catch-up", Resp::CaughtUp));

    rpc_read!(ask_mail(question: String, query: postio_search::ParsedQuery) -> crate::protocol::AskedMail => (Req::AskMail { question, query }, "an answer from mail", Resp::AskedMail));

    rpc_read!(suggest_query(words: String, saved: Vec<String>, stamp: u64) -> Option<postio_ui::search_view::SuggestedQuery> => (Req::SuggestQuery { words, saved, stamp, }, "a suggested query", Resp::SuggestedQuery));

    rpc_read!(model_input() -> Option<String> => (Req::ModelInput, "what the model was sent", Resp::ModelInput));

    rpc_read!(watched(message: MessageId) -> crate::protocol::Watched => (Req::Watched(message), "what the model noticed about a message", Resp::Watched));

    rpc_done!(dismiss_warning(message: MessageId) => (Req::DismissWarning(message), "a dismissed warning"));

    rpc_read!(earlier_about(message: MessageId) -> Vec<MessageSummary> => (Req::EarlierAbout(message), "the threads nearest a message", Resp::Rows));

    rpc_read!(can_translate() -> bool => (Req::CanTranslate, "whether a translator was given", Resp::Translates));

    rpc_read!(translate_message(message: MessageId, target: String) -> Option<Result<postio_ai::Translation, postio_ai::Untranslated>> => (Req::TranslateMessage { message, target }, "a message's translation", Resp::Translation));

    rpc_read!(translate_reply(answering: MessageId, draft: String) -> Option<Result<postio_ai::Translation, postio_ai::Untranslated>> => (Req::TranslateReply { answering, draft }, "a reply's translation", Resp::Translation));

    rpc_read!(embedding_progress() -> postio_model::embedding::EmbeddingProgress => (Req::EmbeddingProgress, "the embedding progress", Resp::EmbeddingProgress));

    rpc_read!(
        /// Counted through the executor, so it means what the same queries mean in search.
        digest_preview(queries: Vec<String>, since: jiff::Timestamp) -> crate::protocol::DigestPreview => (Req::DigestPreview { queries, since }, "a digest's preview", Resp::DigestPreview)
    );

    rpc_done!(save_digest_rule(replacing: Option<String>, rule: crate::protocol::DigestRuleDraft) => (Req::SaveDigestRule { replacing, rule }, "a saved digest rule"));

    rpc_read!(delete_digest_rule(name: String) -> u32 => (Req::DeleteDigestRule(name), "a removed digest rule", Resp::Count));

    async fn done(&self, request: Req, asked: &str) -> Result<(), StoreError> {
        self.read(request, asked, |answer| match answer {
            Resp::Done => Some(()),
            _ => None,
        })
        .await
    }

    pub async fn send(&self, command: Command) -> Result<(), SendError> {
        let aim = self.state.read(|state| state.snapshot());
        match self.call(Req::Send(command, aim)).await? {
            Resp::Stopped => Err(SendError::Stopped),
            _ => Ok(()),
        }
    }

    pub async fn send_matching(
        &self,
        command: Command,
        account: postio_model::AccountScope,
        query: postio_search::ParsedQuery,
        except: Vec<MessageId>,
    ) -> Result<(), SendError> {
        match self
            .call(Req::SendMatching {
                command,
                account,
                query,
                except,
            })
            .await?
        {
            Resp::Stopped => Err(SendError::Stopped),
            _ => Ok(()),
        }
    }

    pub async fn send_tracked(&self, command: Command) -> Result<InvocationId, SendError> {
        let aim = self.state.read(|state| state.snapshot());
        match self.call(Req::SendTracked(command, aim)).await? {
            Resp::Tracked(id) => Ok(id),
            _ => Err(SendError::Stopped),
        }
    }
}

fn unexpected(asked: &str) -> StoreError {
    StoreError::new(format!(
        "Postio's store gave an unexpected answer to {asked}."
    ))
}

impl MailStore for Client {
    fn list_page(&self, request: PageRequest) -> Read<'_, ListPage> {
        Box::pin(self.read(Req::Page(request), "a page", only!(Resp::Page)))
    }

    fn list_count(&self, scope: ListScope) -> Read<'_, u32> {
        Box::pin(self.read(Req::Count(scope), "a count", only!(Resp::Count)))
    }

    fn list_counts(&self, scopes: Vec<ListScope>) -> Read<'_, Vec<Option<u32>>> {
        Box::pin(self.read(Req::Counts(scopes), "counts", only!(Resp::Counted)))
    }

    fn message_rows(&self, ids: Vec<MessageId>) -> Read<'_, Vec<MessageSummary>> {
        Box::pin(self.read(Req::Rows(ids), "rows", only!(Resp::Rows)))
    }

    fn rows_in(&self, scope: ListScope, ids: Vec<MessageId>) -> Read<'_, ListRows> {
        Box::pin(self.read(Req::RowsIn(scope, ids), "rows", only!(Resp::ListRows)))
    }

    fn note_removed(&self, mailbox: MailboxId, messages: Vec<MessageId>) {
        let request = Req::NoteRemoved(mailbox, messages);
        self.counts.record(request.family());
        self.transport.post(request);
    }

    fn mailboxes(&self, account: AccountId) -> Read<'_, Vec<Mailbox>> {
        Box::pin(self.read(Req::Mailboxes(account), "folders", only!(Resp::Mailboxes)))
    }

    fn draft_counts(&self, account: AccountId) -> Read<'_, DraftCounts> {
        Box::pin(self.read(
            Req::DraftCounts(account),
            "draft counts",
            only!(Resp::DraftCounts),
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use postio_model::listing::MessagePage;

    use super::*;

    struct Fake {
        asked: Mutex<Vec<Req>>,
        posted: Mutex<Vec<Req>>,
        answers: Mutex<Vec<Result<Resp, Disconnected>>>,
        events: async_channel::Receiver<EventEnvelope>,
    }

    fn client(answers: Vec<Result<Resp, Disconnected>>) -> (Client, Arc<Fake>) {
        let (_tx, events) = async_channel::unbounded();
        let fake = Arc::new(Fake {
            asked: Mutex::new(Vec::new()),
            posted: Mutex::new(Vec::new()),
            answers: Mutex::new(answers),
            events,
        });
        (Client::new(fake.clone()), fake)
    }

    impl Transport for Fake {
        fn call(&self, request: Req) -> Call<'static> {
            self.asked.lock().unwrap().push(request);
            let answer = self.answers.lock().unwrap().remove(0);
            Box::pin(async move { answer })
        }
        fn post(&self, request: Req) {
            self.posted.lock().unwrap().push(request);
        }
        fn events(&self) -> async_channel::Receiver<EventEnvelope> {
            self.events.clone()
        }
    }

    fn scope() -> ListScope {
        ListScope::Mailbox(MailboxId::new(2))
    }

    #[tokio::test]
    async fn a_page_is_asked_for_and_handed_back() {
        let page = ListPage::Messages(MessagePage {
            total: 0,
            rows: vec![],
        });
        let (client, fake) = client(vec![Ok(Resp::Page(page.clone()))]);
        let request = PageRequest {
            scope: scope(),
            offset: 20,
            limit: 20,
        };
        assert_eq!(client.list_page(request).await, Ok(page));
        assert_eq!(*fake.asked.lock().unwrap(), vec![Req::Page(request)]);
    }

    #[tokio::test]
    async fn a_refused_read_keeps_the_hosts_sentence() {
        let (client, _) = client(vec![Ok(Resp::Failed(StoreError::new(
            "The store is closed.",
        )))]);
        let error = client.list_count(scope()).await.unwrap_err();
        assert_eq!(error.message(), "The store is closed.");
    }

    #[tokio::test]
    async fn a_silent_host_is_said_as_a_sentence_not_a_panic() {
        let (client, _) = client(vec![Err(Disconnected)]);
        let error = client.mailboxes(AccountId::new(1)).await.unwrap_err();
        assert_eq!(error.message(), "Postio's store is not answering.");
    }

    #[tokio::test]
    async fn a_command_is_sent_and_a_stopped_runtime_is_reported() {
        let (client, fake) = client(vec![Ok(Resp::Done), Ok(Resp::Stopped)]);
        assert_eq!(client.send(Command::Undo).await, Ok(()));
        assert_eq!(client.send(Command::Undo).await, Err(SendError::Stopped));
        assert_eq!(fake.asked.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn a_command_carries_the_frontends_selection() {
        let state = SharedState::default();
        state.update(&postio_core::bridge::event_channel().0, |app| {
            app.select(vec![MessageId::new(5)], Some(MessageId::new(5)))
        });
        let (client, fake) = client(vec![Ok(Resp::Done)]);
        let client = client.with_state(state.clone());
        client.send(Command::Undo).await.unwrap();
        let Req::Send(_, aim) = &fake.asked.lock().unwrap()[0] else {
            panic!("a send was asked for");
        };
        assert_eq!(*aim, state.read(|app| app.snapshot()));
        assert_ne!(*aim, postio_core::StateSnapshot::default());
    }

    #[tokio::test]
    async fn a_tracked_send_hands_back_the_hosts_id() {
        let id = InvocationId::next();
        let (client, _) = client(vec![Ok(Resp::Tracked(id))]);
        assert_eq!(client.send_tracked(Command::Undo).await, Ok(id));
    }

    #[tokio::test]
    async fn a_removal_is_posted_without_waiting() {
        let (client, fake) = client(vec![]);
        client.note_removed(MailboxId::new(2), vec![MessageId::new(3)]);
        assert_eq!(
            *fake.posted.lock().unwrap(),
            vec![Req::NoteRemoved(MailboxId::new(2), vec![MessageId::new(3)])]
        );
    }

    #[tokio::test]
    async fn the_accounts_are_asked_for_and_handed_back() {
        let (client, fake) = client(vec![Ok(Resp::Accounts(Vec::new()))]);
        assert_eq!(client.accounts().await, Ok(Vec::new()));
        assert_eq!(*fake.asked.lock().unwrap(), vec![Req::Accounts]);
    }

    #[tokio::test]
    async fn a_body_is_asked_for_by_message() {
        let (client, fake) = client(vec![Ok(Resp::Body(crate::protocol::Body::Partial))]);
        assert_eq!(
            client.body(MessageId::new(9)).await,
            Ok(crate::protocol::Body::Partial)
        );
        assert_eq!(
            *fake.asked.lock().unwrap(),
            vec![Req::Body(MessageId::new(9))]
        );
        assert_eq!(client.counts().of("Body"), 1);
    }

    #[tokio::test]
    async fn a_page_s_labels_are_asked_for_by_conversation() {
        let label = postio_model::Label::new(AccountId::new(1), "Atlas");
        let thread = postio_model::ThreadId::new(4);
        let (client, fake) = client(vec![Ok(Resp::ThreadLabels(vec![(thread, label.clone())]))]);
        assert_eq!(
            client.thread_labels(vec![thread]).await,
            Ok(vec![(thread, label)])
        );
        assert_eq!(
            *fake.asked.lock().unwrap(),
            vec![Req::ThreadLabels(vec![thread])]
        );
        assert_eq!(client.counts().of("ThreadLabels"), 1);
    }

    #[tokio::test]
    async fn what_needs_the_person_is_one_request_carrying_the_callers_clock() {
        let now = jiff::Timestamp::from_second(1_780_000_000).unwrap();
        let (client, fake) = client(vec![Ok(Resp::NeedsYou(Vec::new()))]);
        assert_eq!(client.needs_you(now).await, Ok(Vec::new()));
        assert_eq!(*fake.asked.lock().unwrap(), vec![Req::NeedsYou { now }]);
        assert_eq!(client.counts().of("NeedsYou"), 1);
    }

    #[tokio::test]
    async fn what_is_on_the_way_is_one_request_carrying_the_callers_clock() {
        let now = jiff::Timestamp::from_second(1_780_000_000).unwrap();
        let (client, fake) = client(vec![Ok(Resp::OnTheWay(Vec::new()))]);
        assert_eq!(client.on_the_way(now).await, Ok(Vec::new()));
        assert_eq!(*fake.asked.lock().unwrap(), vec![Req::OnTheWay { now }]);
        assert_eq!(client.counts().of("OnTheWay"), 1);
    }

    #[tokio::test]
    async fn focus_s_counts_are_one_request() {
        let counts = crate::protocol::FocusCounts {
            conversations: 312,
            unread: 41,
            has_action: 7,
            filtered_today: 186,
            ..Default::default()
        };
        let (client, fake) = client(vec![Ok(Resp::FocusCounts(counts))]);
        assert_eq!(client.focus_counts().await, Ok(counts));
        assert_eq!(*fake.asked.lock().unwrap(), vec![Req::FocusCounts]);
        assert_eq!(client.counts().of("FocusCounts"), 1);
    }

    #[tokio::test]
    async fn the_undo_top_is_one_request() {
        let (client, fake) = client(vec![Ok(Resp::UndoTop(Some("Archived 3 messages".into())))]);
        assert_eq!(
            client.undo_top().await,
            Ok(Some("Archived 3 messages".to_owned()))
        );
        assert_eq!(*fake.asked.lock().unwrap(), vec![Req::UndoTop]);
        assert_eq!(client.counts().of("UndoTop"), 1);
    }

    #[tokio::test]
    async fn an_unsubscribe_answers_the_lists_name() {
        let (client, fake) = client(vec![Ok(Resp::Unsubscribed("news.example.com".into()))]);
        assert_eq!(
            client.unsubscribe(MessageId::new(4)).await,
            Ok("news.example.com".to_owned())
        );
        assert_eq!(
            *fake.asked.lock().unwrap(),
            vec![Req::Unsubscribe(MessageId::new(4))]
        );
    }

    #[tokio::test]
    async fn round_trips_are_counted_by_family() {
        let page = ListPage::Messages(MessagePage {
            total: 0,
            rows: vec![],
        });
        let (client, _) = client(vec![
            Ok(Resp::Page(page.clone())),
            Ok(Resp::Page(page)),
            Ok(Resp::Count(4)),
        ]);
        let request = PageRequest {
            scope: scope(),
            offset: 0,
            limit: 20,
        };
        client.list_page(request).await.unwrap();
        client.list_page(request).await.unwrap();
        client.list_count(scope()).await.unwrap();
        assert_eq!(client.counts().of("Page"), 2);
        assert_eq!(client.counts().of("Count"), 1);
        assert_eq!(client.counts().of("Body"), 0);
    }

    #[tokio::test]
    async fn a_draft_write_is_handed_over_when_asked_not_when_awaited() {
        // The autosave, send and discard must reach the host in the order they were made, so each
        // is handed over at the call.
        let (client, fake) = client(vec![
            Ok(Resp::DraftSaved(DraftId::new(9))),
            Ok(Resp::Queued(Queued {
                drafts: None,
                draft: DraftId::new(9),
            })),
            Ok(Resp::Done),
        ]);
        let draft = Draft::new(AccountId::new(1));
        let saved = client.save_draft(1, draft.clone());
        let queued = client.queue_send(1, draft, None);
        let discarded = client.discard_draft(1, None);
        let families: Vec<&str> = fake.asked.lock().unwrap().iter().map(Req::family).collect();
        assert_eq!(families, ["SaveDraft", "QueueSend", "DiscardDraft"]);
        drop(client);
        assert_eq!(saved.await, Ok(DraftId::new(9)));
        assert_eq!(queued.await.map(|queued| queued.draft), Ok(DraftId::new(9)));
        assert_eq!(discarded.await, Ok(()));
    }
}
