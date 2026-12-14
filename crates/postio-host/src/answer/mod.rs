//! Request dispatch for [`Inner::answer`], split by domain family.

mod accounts;
mod admin;
mod calendar;
mod compose;
mod contacts;
mod focus;
mod mail;
mod search;

use postio_client::protocol::{ClientId, Req, Resp};

#[cfg(feature = "test-support")]
use crate::SearchProbe;
use crate::{InOrder, Inner};

impl Inner {
    /// Nothing here waits on the network: a remote effect is a command, queued.
    pub(crate) async fn answer(&self, client: ClientId, request: Req) -> Resp {
        #[cfg(feature = "test-support")]
        let _search = matches!(&request, Req::Conversations { .. })
            .then(|| SearchProbe::start(&self.searches_in_flight));
        let request = match self.answer_in_order(client, request) {
            InOrder::Answered(answered) => return answered,
            InOrder::Pending(landing) => return landing.await,
            InOrder::Later(request) => request,
        };
        match request {
            Req::Send(..)
            | Req::SendTracked(..)
            | Req::SendMatching { .. }
            | Req::NoteRemoved(..)
            | Req::SetLastPlace(..)
            | Req::SaveDraft { .. }
            | Req::QueueSend { .. }
            | Req::DiscardDraft { .. } => {
                unreachable!("answered in order above")
            }

            req @ (Req::AgendaPage { .. }
            | Req::Calendars
            | Req::SetCalendarShown { .. }
            | Req::SetCalendarReminder { .. }
            | Req::CalendarOffers
            | Req::TurnOnCalendars(..)
            | Req::TurnOffCalendars(..)
            | Req::CalendarSync
            | Req::SnoozeReminder { .. }
            | Req::SyncCalendarsNow
            | Req::WorkHours
            | Req::SetWorkHours { .. }
            | Req::SetCalendarDefault { .. }
            | Req::OccurrencesIn { .. }
            | Req::EventConflict(..)
            | Req::ResolveConflict { .. }
            | Req::Clashes(..)
            | Req::EventSearch { .. }
            | Req::CalendarWindow
            | Req::SetCalendarWindow(..)
            | Req::EventDetail(..)) => self.answer_calendar(req).await,

            req @ (Req::ContactForAddress(..)
            | Req::ContactGlance(..)
            | Req::ContactsPage { .. }
            | Req::ContactsFiltered { .. }
            | Req::ContactsOverview
            | Req::ContactCard(..)
            | Req::ContactsSyncPlan { .. }
            | Req::ContactsSyncBringIn { .. }
            | Req::ContactsImport(..)
            | Req::ContactsExport
            | Req::ContactReview(..)
            | Req::ContactPosition(..)
            | Req::ContactMergeOf(..)
            | Req::ContactSuggestions
            | Req::ContactSuggestionSet(..)
            | Req::ContactSeen(..)
            | Req::ContactGroups
            | Req::Treatments
            | Req::SetTreatment { .. }) => self.answer_contacts(req).await,

            req @ (Req::Recipients { .. }
            | Req::RecipientDirectory(..)
            | Req::Correspondents(..)
            | Req::Labels(..)
            | Req::LabelCounts(..)
            | Req::CreateLabel { .. }
            | Req::ThreadLabels(..)
            | Req::ReplySource(..)
            | Req::DraftBehind(..)
            | Req::DraftById(..)
            | Req::CancelSend(..)
            | Req::SendFailure(..)
            | Req::DefaultSignature { .. }
            | Req::AttachmentBytes(..)
            | Req::RecoverDraft(..)
            | Req::Attach { .. }
            | Req::AttachRemoteImage { .. }
            | Req::InlineImage { .. }
            | Req::DraftCounts(..)
            | Req::ForwardThread { .. }
            | Req::SetForwardForm { .. }
            | Req::ReplyToLatest { .. }
            | Req::ComposeCheck { .. }
            | Req::ComposeSubject { .. }) => self.answer_compose(req).await,

            req @ (Req::Search(..)
            | Req::SearchPage { .. }
            | Req::MailStats { .. }
            | Req::SearchHits { .. }
            | Req::Facets { .. }
            | Req::Conversations { .. }
            | Req::Passages { .. }
            | Req::ConversationMatches { .. }
            | Req::Files { .. }
            | Req::People { .. }
            | Req::Relaxations { .. }
            | Req::Suggest { .. }
            | Req::RecentSearches
            | Req::RememberSearch { .. }
            | Req::ForgetSearch(..)
            | Req::MarkSeen(..)
            | Req::SavedCounts { .. }
            | Req::StoredBody(..)) => self.answer_search(req).await,

            req @ (Req::Page(..)
            | Req::Count(..)
            | Req::Counts(..)
            | Req::Rows(..)
            | Req::RowsIn(..)
            | Req::Mailboxes(..)
            | Req::Body(..)
            | Req::PrintMessages(..)
            | Req::Conversation(..)
            | Req::Thread(..)
            | Req::Mute(..)
            | Req::Unmute(..)
            | Req::Split(..)
            | Req::MutedOf(..)
            | Req::Unsubscribe(..)
            | Req::ListMail(..)
            | Req::Parts(..)
            | Req::AttachmentCopy { .. }
            | Req::SavePart { .. }
            | Req::OpenPart { .. }
            | Req::Readings { .. }
            | Req::ThreadReadings { .. }
            | Req::InlinePart { .. }
            | Req::SaveParts { .. }
            | Req::FetchBody(..)
            | Req::FetchCarried { .. }
            | Req::RawSource(..)
            | Req::SourceView { .. }
            | Req::ExportMessages(..)
            | Req::AccountOf(..)
            | Req::EarlierAbout(..)) => self.answer_mail(client, req).await,

            req @ (Req::NeedsYou { .. }
            | Req::FocusCounts
            | Req::FollowUpsWaiting
            | Req::BillsDue
            | Req::OnTheWay { .. }
            | Req::TodayWhy(..)
            | Req::TodayOrder(..)
            | Req::OrderReading(..)
            | Req::DigestPreview { .. }
            | Req::SaveDigestRule { .. }
            | Req::TakeBackFilter { .. }
            | Req::DeleteDigestRule(..)
            | Req::DigestLikeThis(..)
            | Req::DescribeImage(..)
            | Req::RulesFromWords(..)
            | Req::ComingUp(..)
            | Req::EventFromProse(..)
            | Req::ContactFromSignature(..)
            | Req::SaveFilterRules(..)
            | Req::UnsaveFilterRules(..)
            | Req::SuggestReply { .. }
            | Req::Rewrite { .. }
            | Req::CatchUp { .. }
            | Req::AskMail { .. }
            | Req::SuggestQuery { .. }
            | Req::ModelInput
            | Req::ThreadSummary(..)
            | Req::AttachmentSummary(..)
            | Req::DigestSummary(..)
            | Req::Watched(..)
            | Req::DismissWarning(..)
            | Req::CanTranslate
            | Req::TranslateMessage { .. }
            | Req::TranslateReply { .. }
            | Req::EmbeddingProgress
            | Req::Surfaced
            | Req::Held(..)
            | Req::DigestWaiting(..)
            | Req::DeliveryMessages(..)
            | Req::FilteredTabs
            | Req::Filtered { .. }
            | Req::Vault { .. }
            | Req::CaptureTask { .. }
            | Req::CaptureNote { .. }
            | Req::SweepPreview) => self.answer_focus(req).await,

            req @ (Req::Accounts
            | Req::Account(..)
            | Req::BeginOAuth { .. }
            | Req::FinishOAuth(..)
            | Req::CancelOAuth(..)
            | Req::Discover { .. }
            | Req::AddAccount { .. }
            | Req::AccountSettings { .. }
            | Req::EditAccount(..)
            | Req::SaveSignature { .. }
            | Req::DeleteSignature(..)
            | Req::RebuildIndex(..)
            | Req::SaveAccount { .. }) => self.answer_accounts(req).await,

            req @ (Req::UndoTop
            | Req::LastPlace
            | Req::StorageCeiling(..)
            | Req::EgressLog(..)
            | Req::PrivacyLog
            | Req::SetBackfillExcluded { .. }
            | Req::OrientationSeen
            | Req::RetireOrientation
            | Req::MoveRecent
            | Req::NoteMove(..)
            | Req::ImportKeys(..)
            | Req::GnupgKeyring { .. }
            | Req::Propose { .. }
            | Req::Proposals
            | Req::ReviewProposal(..)
            | Req::AcceptProposal { .. }
            | Req::DismissProposal(..)) => self.answer_admin(client, req).await,
        }
    }
}
