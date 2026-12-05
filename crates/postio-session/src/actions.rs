//! The message verbs, as the command bus runs them: resolve the target, write SQLite, enqueue the
//! server operation, push undo, emit events.
//! Nothing here awaits the network. Undo replays inverses with `Recording::Replay` instead of going
//! through the bus, or `u` `u` would toggle.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use jiff::{SignedDuration, Timestamp};
use postio_core::bridge::EventSink;
use postio_core::dispatch::{CommandError, DispatcherBuilder};
use postio_core::state::{Resolved, SharedState, ViewScope};
use postio_core::undo::{UndoEntry, UndoKind, UndoStack};
use postio_core::{
    Command, CommandId, ContactAddressAction, ContactEditAction, ContactGroupNewAction,
    ContactJoinAction, ContactNewAction, Event, MessageTarget,
};
use postio_model::ids::DraftId;
use postio_model::mailbox::MailboxRole;
use postio_model::{
    AccountId, AddressId, ContactGroupId, ContactId, ContactState, DraftState, Flag, FlagSet,
    LabelId, MailboxId, Message, MessageId, Operation, OperationState, OperationTarget, ThreadId,
};
use postio_storage::repository::{
    ColumnFlag, ContactGroupRepository, ContactRepository, DraftRepository, FlagSource,
    LabelRepository, MailboxRepository, MailboxRoleRepository, MessageRepository, MessageSet,
    OperationQueueRepository, ThreadOrder, ThreadRepository,
};
use postio_storage::{Checkout, Store, WritePermit, WritePriority};

mod calendar;
mod focus;
mod keys;
pub use focus::invitation_of;

fn now() -> Timestamp {
    postio_model::clock::now().timestamp()
}

/// Named once so the registration and the match in `Actions::act` cannot drift apart.
///
/// Public so a frontend can prove every command it passes on is one of these.
pub const WIRED: &[CommandId] = &[
    CommandId::Archive,
    CommandId::Delete,
    CommandId::Move,
    CommandId::Flag,
    CommandId::ToggleRead,
    CommandId::Snooze,
    CommandId::Unsnooze,
    CommandId::RemindIfNoReply,
    // After Unsnooze, matching the registry's order: `bus.wired()` reports in registry order
    // and a test compares the two lists directly.
    CommandId::AddLabel,
    CommandId::AcceptInvite,
    CommandId::DeclineInvite,
    CommandId::StopDigestingSender,
    CommandId::DismissMarker,
    CommandId::MarkSent,
    CommandId::RetrySend,
    CommandId::CancelSend,
    CommandId::Undo,
    CommandId::MapMailboxRole,
    CommandId::RenameFolder,
    CommandId::CreateFolder,
    CommandId::DeleteFolder,
    CommandId::RestoreFiltered,
    CommandId::AcceptKey,
    CommandId::ForgetKey,
    CommandId::SweepInbox,
    CommandId::ContactSetArrival,
    CommandId::ContactJoin,
    CommandId::ContactAddAddress,
    CommandId::ContactDetachAddress,
    CommandId::ContactSetPreferred,
    CommandId::ContactNew,
    CommandId::ContactEdit,
    CommandId::ContactDelete,
    CommandId::ContactRestore,
    CommandId::SuggestionDismiss,
    CommandId::ContactGroupNew,
    CommandId::ContactGroupRename,
    CommandId::ContactGroupAdd,
    CommandId::ContactGroupRemove,
    CommandId::MuteThread,
    CommandId::SplitThread,
    CommandId::MoveEvent,
    CommandId::DuplicateEvent,
    CommandId::TentativeInvite,
    CommandId::SaveEvent,
    CommandId::SaveAndSendEvent,
    CommandId::ProposeTime,
];

/// How long `Command::Snooze` hides a message when it names no time.
const DEFAULT_SNOOZE: SignedDuration = SignedDuration::from_hours(3);

pub use postio_core::command::RSVP_WINDOW;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Recording {
    Record,
    Replay,
    /// Repaints but raises no toast and takes no undo entry: the dwell mark fires per message, and
    /// recording each would bury the verb `u` should reach.
    Incidental,
}

impl Recording {
    async fn records(self) -> bool {
        self == Recording::Record
    }
}

#[derive(Debug, Clone, Copy)]
enum Destination {
    Role(MailboxRole),
    Mailbox(MailboxId),
}

/// A whole-mailbox selection stays a predicate: turning it into rows is the mailbox-sized read the
/// 16 ms budget forbids.
enum Aim {
    Rows(Vec<Message>),
    /// Split by account because the folder `Archive` names, the queue and the events' account are
    /// all per account (ADR 0005 Q11).
    Bulk(Vec<BulkUnit>),
}

struct BulkUnit {
    set: MessageSet,
    account: AccountId,
    /// `None` for a smart folder or the aggregate, whose rows span folders; a move out of one is
    /// grouped by source (#52).
    from: Option<MailboxId>,
}

struct Applied {
    kind: UndoKind,
    account: AccountId,
    /// Empty for a bulk unit, which knows how many it touched and not which.
    messages: Vec<MessageId>,
    count: usize,
    rows: Option<Chosen>,
    removed: Vec<(MailboxId, Vec<MessageId>)>,
    /// The list showing it must reload, or an undone archive would not reappear until the next
    /// sync.
    arrived: Option<MailboxId>,
    /// A bulk action reports here instead of `removed`: naming the rows that left is the read the
    /// predicate avoids.
    reloaded: Vec<MailboxId>,
    changed: Vec<MessageId>,
    mailboxes_changed: bool,
    /// `Some(true)` when names shown in mail could have changed, so every list and reader re-reads
    /// them.
    contacts_changed: Option<bool>,
    inverse: Vec<Command>,
    /// Set when shorter than the undo stack's expiry: an answer's reply leaves once its window
    /// closes.
    lasts: Option<std::time::Duration>,
    surfaced: bool,
    folder: Option<String>,
}

impl Applied {
    fn changes_authenticity(kind: UndoKind) -> bool {
        matches!(
            kind,
            UndoKind::AcceptKey
                | UndoKind::UnacceptKey
                | UndoKind::ForgetKey
                | UndoKind::RestoreKey
        )
    }

    fn changed_one(
        kind: UndoKind,
        account: AccountId,
        message: MessageId,
        inverse: Command,
    ) -> Applied {
        Applied {
            folder: None,
            kind,
            account,
            messages: vec![message],
            count: 1,
            rows: None,
            removed: Vec::new(),
            arrived: None,
            reloaded: Vec::new(),
            changed: vec![message],
            mailboxes_changed: false,
            contacts_changed: None,
            inverse: vec![inverse],
            lasts: None,
            surfaced: false,
        }
    }
}

#[derive(Clone, Copy)]
struct Chosen {
    rows: usize,
    holding: usize,
}

fn conversations<'a>(messages: impl Iterator<Item = &'a Message>) -> Chosen {
    let mut holding = 0;
    let rows = messages
        .inspect(|_| holding += 1)
        .map(|message| match message.thread_id {
            Some(thread) => (Some(thread), None),
            None => (None, Some(message.id)),
        })
        .collect::<std::collections::BTreeSet<_>>()
        .len();
    Chosen { rows, holding }
}

#[derive(Clone)]
pub struct Actions {
    database: Store,
    state: SharedState,
    undo: Arc<Mutex<UndoStack>>,
    /// `None` for a bus composed without them; Focus verbs then say they cannot run.
    blobs: Option<postio_storage::BlobStore>,
    focus: crate::focus::FocusSettings,
}

impl Actions {
    pub fn new(database: Store, state: SharedState) -> Self {
        Actions {
            database,
            state,
            undo: Arc::new(Mutex::new(UndoStack::new())),
            blobs: None,
            focus: crate::focus::FocusSettings::default(),
        }
    }

    #[must_use]
    pub fn with_focus(mut self, focus: crate::focus::FocusSettings) -> Self {
        self.focus = focus;
        self
    }

    #[must_use]
    pub fn with_blob_store(mut self, blobs: postio_storage::BlobStore) -> Self {
        self.blobs = Some(blobs);
        self
    }

    /// `Err` is what the user sees: a rejection becomes a quiet hint, a failure something louder.
    pub async fn run(&self, command: &Command, events: &EventSink) -> Result<(), CommandError> {
        match command {
            Command::Undo => self.undo(events).await,
            // A rejection is silent here: `set_flag` rejects "Already set" when nothing changes,
            // which is the ordinary case once a mailbox is worked through. A `Failed` still gets
            // through.
            dwell @ Command::MarkReadOnDwell { .. } => {
                match self
                    .act_again_if_busy(dwell, events, Recording::Incidental)
                    .await
                {
                    Err(CommandError::Rejected(_)) => Ok(()),
                    other => other,
                }
            }
            other => {
                self.act_again_if_busy(other, events, Recording::Record)
                    .await
            }
        }
    }

    /// Re-runs `act` while the store reports busy: another writer committed between read and write,
    /// and the verb rolled back whole (#1594). Bounded.
    async fn act_again_if_busy(
        &self,
        command: &Command,
        events: &EventSink,
        recording: Recording,
    ) -> Result<(), CommandError> {
        let mut tries = 0u64;
        loop {
            match self.act(command, events, recording).await {
                Err(CommandError::Failed(message))
                    if message == STORE_BUSY && tries < BUSY_RETRIES =>
                {
                    tries += 1;
                    tokio::time::sleep(std::time::Duration::from_millis(10 * tries)).await;
                }
                other => return other,
            }
        }
    }

    async fn act(
        &self,
        command: &Command,
        events: &EventSink,
        recording: Recording,
    ) -> Result<(), CommandError> {
        if let Some(changed) = self.calendar_verb(command).await? {
            events.emit(Event::CalendarChanged);
            if recording.records().await {
                let entry = UndoEntry::bulk(changed.kind, 1, changed.inverse);
                self.record_undo(entry, changed.lasts, events).await;
            }
            return Ok(());
        }
        let applied: Vec<Applied> = match command {
            Command::Archive { target } => {
                self.relocate(
                    target,
                    Destination::Role(MailboxRole::Archive),
                    UndoKind::Archive,
                )
                .await?
            }
            Command::Delete { target } => {
                self.relocate(
                    target,
                    Destination::Role(MailboxRole::Trash),
                    UndoKind::Delete,
                )
                .await?
            }
            Command::Move { target, to } => {
                // `None` means ask the user; the folder picker is postio-agr.2.
                let to = to.ok_or_else(|| {
                    CommandError::rejected("Pick a folder to move to — drag the rows onto one")
                })?;
                let mut units = self
                    .relocate(target, Destination::Mailbox(to), UndoKind::Move)
                    .await?;
                let folder = self.folder_said(to).await?;
                for unit in &mut units {
                    unit.folder.clone_from(&folder);
                }
                units
            }
            Command::Flag { target, flagged } => {
                self.set_flag(target, Flag::Flagged, *flagged).await?
            }
            // `\Seen` is stored the other way up from how the verb reads:
            // marking unread is clearing a flag, not setting one.
            Command::ToggleRead { target, unread } => {
                self.set_flag(target, Flag::Seen, unread.map(|unread| !unread))
                    .await?
            }
            Command::AddLabel { target, label, on } => {
                // `None` is half a request, like `Move { to: None }`; the window opens the picker
                // first.
                let label = label.ok_or_else(|| CommandError::rejected("Pick a label to add"))?;
                vec![self.set_label(target, label, *on).await?]
            }
            Command::Snooze { target, until } => {
                let until = until.unwrap_or_else(|| now() + DEFAULT_SNOOZE);
                vec![self.snooze(target, until).await?]
            }
            Command::Unsnooze { target } => vec![self.unsnooze(target).await?],
            Command::RemindIfNoReply { target, at } => vec![self.remind(target, *at).await?],
            Command::AcceptInvite { message } => {
                vec![
                    self.answer(*message, postio_calendar::Answer::Accept)
                        .await?,
                ]
            }
            Command::TentativeInvite { message } => {
                vec![
                    self.answer(*message, postio_calendar::Answer::Tentative)
                        .await?,
                ]
            }
            Command::DeclineInvite { message } => {
                vec![
                    self.answer(*message, postio_calendar::Answer::Decline)
                        .await?,
                ]
            }
            Command::DismissMarker { target, dismissed } => {
                vec![self.dismiss(target, *dismissed).await?]
            }
            Command::RestoreFiltered { target, restored } => {
                self.restore(target, *restored).await?
            }
            Command::ArchiveDigest { delivery, archived } => {
                self.archive_digest(*delivery, *archived).await?
            }
            Command::StopDigestingSender {
                target,
                stopped,
                kept,
            } => vec![self.stop_digesting(target, *stopped, kept.as_ref()).await?],
            Command::AcceptKey {
                message,
                accepted,
                kept,
            } => vec![
                self.accept_key(*message, *accepted, kept.as_deref())
                    .await?,
            ],
            Command::ForgetKey {
                message,
                forgotten,
                kept,
            } => vec![self.forget_key(*message, *forgotten, kept.as_ref()).await?],
            Command::SweepInbox => self.sweep().await?,
            Command::UnsweepInbox { target } => self.unsweep(target).await?,
            // Deliberately `Some(true)` rather than a toggle: a dwell says
            // "this was read", never "flip whatever it was".
            Command::MarkSent { draft } => vec![self.mark_sent(*draft).await?],
            Command::RetrySend { draft } => vec![self.retry_send(*draft).await?],
            Command::CancelSend { draft } => vec![self.cancel_send(*draft).await?],
            Command::CreateFolder {
                account,
                parent,
                name,
            } => vec![
                self.create_folder(*account, *parent, name.as_deref())
                    .await?,
            ],
            Command::DeleteFolder { mailbox } => vec![self.delete_folder(*mailbox).await?],
            Command::RestoreFolder {
                mailbox,
                account,
                path,
                delimiter,
                parent,
            } => vec![
                self.restore_folder(*mailbox, *account, path, *delimiter, *parent)
                    .await?,
            ],
            Command::RenameFolder { mailbox, name } => {
                vec![self.rename_folder(*mailbox, name.as_deref()).await?]
            }
            Command::MapMailboxRole {
                account,
                role,
                path,
            } => vec![
                self.map_mailbox_role(*account, *role, path.as_deref())
                    .await?,
            ],
            Command::ContactJoin { action } => {
                let applied = self.join_contacts(action).await?;
                self.rules_follow_people().await;
                vec![applied]
            }
            Command::ContactAddAddress { action } => {
                let applied = self.contact_address(action).await?;
                self.rules_follow_people().await;
                vec![applied]
            }
            Command::ContactDetachAddress { address } => {
                let address = address.ok_or_else(|| CommandError::rejected("Pick an address"))?;
                let applied = self.detach_address(address).await?;
                self.rules_follow_people().await;
                vec![applied]
            }
            Command::ContactSetPreferred { person, address } => {
                let (Some(person), Some(address)) = (person, address) else {
                    return Err(CommandError::rejected("Pick an address"));
                };
                vec![self.set_preferred(*person, *address).await?]
            }
            Command::ContactNew { action } => {
                let applied = self.new_contact(action).await?;
                self.rules_follow_people().await;
                vec![applied]
            }
            Command::ContactEdit { action } => vec![self.edit_contact(action).await?],
            Command::ContactSetArrival { address, arrival } => {
                let applied = self.set_arrival(address, *arrival).await?;
                self.rules_follow_people().await;
                vec![applied]
            }
            Command::BlockSweep { address } => self.block_sweep(address).await?,
            Command::ContactDelete { person, group } => match (person, group) {
                (Some(person), _) => {
                    let applied = self.delete_contact(*person).await?;
                    self.rules_follow_people().await;
                    vec![applied]
                }
                (None, Some(group)) => vec![self.delete_group(*group).await?],
                (None, None) => return Err(CommandError::rejected("Choose someone first")),
            },
            Command::ContactRestore { person, state } => {
                let person =
                    person.ok_or_else(|| CommandError::rejected("Choose someone first"))?;
                let applied = self
                    .restore_contact(person, state.unwrap_or(ContactState::Live))
                    .await?;
                self.rules_follow_people().await;
                vec![applied]
            }
            Command::SuggestionDismiss { pairs, again } => {
                if pairs.is_empty() {
                    return Err(CommandError::rejected("Choose a suggestion first"));
                }
                let (connection, _permit) = self.connect().await?;
                let contacts = ContactRepository::new(&connection);
                if *again {
                    contacts.undismiss(pairs).await
                } else {
                    contacts.dismiss(pairs).await
                }
                .map_err(contact_failure)?;
                vec![contacts_applied(
                    if *again {
                        UndoKind::SuggestedAgain
                    } else {
                        UndoKind::KeptApart
                    },
                    false,
                    vec![Command::SuggestionDismiss {
                        pairs: pairs.clone(),
                        again: !again,
                    }],
                )]
            }
            Command::ContactGroupNew { action } => vec![self.new_group(action).await?],
            Command::ContactGroupRename { group, name } => {
                let (Some(group), Some(name)) = (group, name) else {
                    return Err(CommandError::rejected("Name the group"));
                };
                vec![self.rename_group(*group, name).await?]
            }
            Command::ContactGroupAdd { group, people } => {
                let group = group.ok_or_else(|| CommandError::rejected("Choose a group"))?;
                vec![self.group_members(group, people, true).await?]
            }
            Command::ContactGroupRemove { group, people } => {
                let group = group.ok_or_else(|| CommandError::rejected("Choose a group"))?;
                vec![self.group_members(group, people, false).await?]
            }
            Command::MuteThread { thread, muted } => {
                let thread = thread.ok_or_else(|| CommandError::rejected("Choose a thread"))?;
                vec![self.mute(thread, *muted, events).await?]
            }
            Command::SplitThread {
                rejoin: Some((split, original)),
                ..
            } => vec![self.unsplit(*split, *original, events).await?],
            Command::SplitThread {
                message: Some(message),
                rejoin: None,
            } => vec![self.split(*message, events).await?.0],
            Command::SplitThread { .. } => {
                return Err(CommandError::rejected("Choose a message to split off"));
            }
            Command::MarkReadOnDwell { message } => {
                self.set_flag(
                    &MessageTarget::Messages(vec![*message]),
                    Flag::Seen,
                    Some(true),
                )
                .await?
            }
            other => {
                return Err(CommandError::rejected(format!(
                    "`{}` is not wired up yet",
                    other.id()
                )));
            }
        };
        for unit in applied {
            self.announce(unit, events, recording).await;
        }
        Ok(())
    }

    /// What Undo would take back now, in the toast's words, without taking it; `None` when nothing
    /// can be undone.
    pub fn peek_description(&self) -> Option<String> {
        self.undo
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .peek()
            .map(UndoEntry::description)
    }

    /// Nothing to take back is a rejection, not a failure.
    async fn undo(&self, events: &EventSink) -> Result<(), CommandError> {
        let entry = self
            .stack()
            .await
            .undo()
            .ok_or_else(|| CommandError::rejected("Nothing to undo"))?;
        // Not a replay: the undo stack records only source rows, so the saga table is asked first
        // (#531, ADR 0005 Q9).
        if let Some(cancelled) = self
            .cancel_cross_account_moves(entry.messages(), events)
            .await?
        {
            events.emit(Event::UndoPerformed {
                description: cancelled,
            });
            return Ok(());
        }
        for command in entry.inverse() {
            self.act(command, events, Recording::Replay).await?;
        }
        events.emit(Event::UndoPerformed {
            description: entry.undone_description(),
        });
        Ok(())
    }

    /// Withdraw the cross-account moves still open for `messages`; `None` when none started a saga.
    ///
    /// Only before the copy is confirmed. After that it refuses: un-hiding the source while the
    /// target keeps its copy would leave mail on two servers with nothing recording it (#531, ADR
    /// 0005 Q9).
    async fn cancel_cross_account_moves(
        &self,
        messages: &[MessageId],
        events: &EventSink,
    ) -> Result<Option<String>, CommandError> {
        use postio_storage::repository::{CrossAccountMoveRepository, MovePhase};

        // `done` included: a finished move is the one most likely taken back (#531).
        const OPEN: [MovePhase; 4] = [
            MovePhase::Copying,
            MovePhase::Unconfirmed,
            MovePhase::Confirmed,
            MovePhase::Done,
        ];
        // Read turn first: nearly every undo has no saga, and taking the writer to find out made
        // each wait twice (#1607).
        {
            let reader = self.database.read().await.map_err(store_failure)?;
            let open = CrossAccountMoveRepository::new(&reader.checkout())
                .for_sources(messages, &OPEN)
                .await
                .map_err(store_failure)?;
            if open.is_empty() {
                return Ok(None);
            }
        }

        let (mut connection, _permit) = self.connect().await?;
        let sagas = CrossAccountMoveRepository::new(&connection)
            .for_sources(messages, &OPEN)
            .await
            .map_err(store_failure)?;
        if sagas.is_empty() {
            return Ok(None);
        }

        let mut undone = 0usize;
        let mut skipped = 0usize;
        let mut reloaded: BTreeSet<MailboxId> = BTreeSet::new();
        let mut accounts: BTreeSet<postio_model::ids::AccountId> = BTreeSet::new();
        let at = now();
        let transaction = connection.transaction().await.map_err(store_failure)?;
        {
            let repository = MessageRepository::new(&transaction);
            let queue = OperationQueueRepository::new(&transaction);
            let sagas_repository = CrossAccountMoveRepository::new(&transaction);
            for saga in &sagas {
                match saga.phase {
                    MovePhase::Copying => {
                        cancel_one(&repository, &queue, &sagas_repository, saga).await?;
                        undone += 1;
                    }
                    // ADR 0005 Q9: an unprovable copy means stop and ask; an inverse saga on it
                    // would guess. Left as is and counted.
                    MovePhase::Unconfirmed => skipped += 1,
                    // Abort the forward saga first: its pending source removal would delete the
                    // source after the inverse restored it.
                    MovePhase::Confirmed => {
                        withdraw_pending(&queue, saga.source_message).await?;
                        sagas_repository
                            .transition(saga.id, MovePhase::Aborted)
                            .await
                            .map_err(store_failure)?;
                        invert_one(&repository, &queue, &sagas_repository, saga, at).await?;
                        undone += 1;
                    }
                    MovePhase::Done => {
                        invert_one(&repository, &queue, &sagas_repository, saga, at).await?;
                        undone += 1;
                    }
                    MovePhase::Aborted => {}
                }
                for mailbox in [saga.source_mailbox, saga.target_mailbox]
                    .into_iter()
                    .flatten()
                {
                    reloaded.insert(mailbox);
                }
                for account in [saga.source_account, saga.target_account]
                    .into_iter()
                    .flatten()
                {
                    accounts.insert(account);
                }
            }
        }

        // Rolled back, not committed, so a partial undo and a refused one cannot be told apart in
        // the store.
        if undone == 0 {
            transaction.rollback().await.map_err(store_failure)?;
            return Err(CommandError::rejected(
                "That move reached the other account but Postio could not confirm it,                  so taking it back would be a guess. Nothing was changed.",
            ));
        }
        transaction.commit().await.map_err(store_failure)?;

        for account in accounts {
            for mailbox in &reloaded {
                events.emit(Event::MessageListChanged {
                    account,
                    mailbox: *mailbox,
                });
            }
        }

        let plural = if undone == 1 { "message" } else { "messages" };
        // One sentence whatever the phase (ADR 0005 Q9), except the skipped count: that mail is not
        // back.
        Ok(Some(match skipped {
            0 => format!("Moved {undone} {plural} back"),
            skipped => format!(
                "Moved {undone} {plural} back; {skipped} could not be confirmed and \
                 were left where they are"
            ),
        }))
    }

    /// Move messages between folders. The source mailbox is read per message: a unified selection
    /// can span folders, and undo must restore each.
    async fn folder_said(&self, id: MailboxId) -> Result<Option<String>, CommandError> {
        let (connection, _permit) = self.connect().await?;
        let mailbox = MailboxRepository::new(&connection)
            .get(id)
            .await
            .map_err(store_failure)?;
        Ok(mailbox.map(|mailbox| {
            postio_ui::sidebar::role_name(mailbox.role).map_or(mailbox.name, str::to_owned)
        }))
    }

    async fn relocate(
        &self,
        target: &MessageTarget,
        to: Destination,
        kind: UndoKind,
    ) -> Result<Vec<Applied>, CommandError> {
        let (mut connection, _permit) = self.connect().await?;
        match self.aim(&connection, target).await? {
            // One unit per account: a role destination resolves per account, and filing mail into
            // another account's Archive would move it on the wrong server (#182).
            Aim::Rows(rows) => {
                let mut by_account: BTreeMap<AccountId, Vec<Message>> = BTreeMap::new();
                for row in rows {
                    by_account.entry(row.account_id).or_default().push(row);
                }
                // Resolve every destination before writing: each account commits its own
                // transaction, so a failure half way would leave part of the selection moved.
                for account in by_account.keys() {
                    mailbox_for(&connection, *account, to).await?;
                }

                let mut units = Vec::with_capacity(by_account.len());
                let mut nothing_to_do = None;
                for (_, rows) in by_account {
                    match self.relocate_rows(&mut connection, rows, to, kind).await {
                        Ok(unit) => units.push(unit),
                        // Nothing to do in one account is not a failure unless no account had
                        // anything to do.
                        Err(CommandError::Rejected(reason)) => nothing_to_do = Some(reason),
                        Err(error) => return Err(error),
                    }
                }
                match (units.is_empty(), nothing_to_do) {
                    (true, Some(reason)) => Err(CommandError::Rejected(reason)),
                    _ => Ok(units),
                }
            }
            Aim::Bulk(units) => {
                for unit in &units {
                    mailbox_for(&connection, unit.account, to).await?;
                }
                let mut applied = Vec::with_capacity(units.len());
                let mut nothing_to_do = None;
                for unit in units {
                    match self
                        .relocate_set(&mut connection, unit.set, unit.account, unit.from, to, kind)
                        .await
                    {
                        Ok(one) => applied.push(one),
                        Err(CommandError::Rejected(reason)) => nothing_to_do = Some(reason),
                        Err(error) => return Err(error),
                    }
                }
                match (applied.is_empty(), nothing_to_do) {
                    (true, Some(reason)) => Err(CommandError::Rejected(reason)),
                    _ => Ok(applied),
                }
            }
        }
    }

    /// Move a whole mailbox's worth of messages in four statements, never naming them; one `u`
    /// suffices because of the run of queue rows (`OperationRange`).
    async fn relocate_set(
        &self,
        connection: &mut Checkout,
        set: MessageSet,
        account: AccountId,
        from: Option<MailboxId>,
        to: Destination,
        kind: UndoKind,
    ) -> Result<Applied, CommandError> {
        let destination = mailbox_for(connection, account, to).await?;
        if from == Some(destination) {
            return Err(CommandError::rejected("Already there"));
        }

        // A smart folder's rows span folders and the queue payload carries one `from` per run,
        // so enqueue a source folder at a time. One `SELECT DISTINCT` over the same index.
        let sources = match from {
            Some(from) => vec![from],
            None => {
                let mut sources = MessageRepository::new(connection)
                    .mailboxes_of_set(&set)
                    .await
                    .map_err(store_failure)?;
                // Rows already at the destination are not moving; enqueueing them would put them in
                // the run `u` takes back.
                sources.retain(|mailbox| *mailbox != destination);
                sources
            }
        };
        if sources.is_empty() {
            return Err(CommandError::rejected("There is nothing here to move"));
        }

        let at = now();
        let transaction = connection.transaction().await.map_err(store_failure)?;
        let mut count = 0usize;
        let mut inverse = Vec::new();
        let mut reloaded = vec![destination];
        for source in sources {
            let group = set.clone().within(source);
            let operation = match kind {
                UndoKind::Delete => Operation::Delete {
                    from: source,
                    trash: destination,
                },
                _ => Operation::Move {
                    from: source,
                    to: destination,
                },
            };
            // Enqueue before moving: the predicate for a whole-view selection
            // names the rows as they are now, and after the move it does not.
            let Some(range) = OperationQueueRepository::new(&transaction)
                .enqueue_set(account, &group, &operation, at)
                .await
                .map_err(store_failure)?
            else {
                continue;
            };
            let messages = MessageRepository::new(&transaction);
            if matches!(kind, UndoKind::Archive | UndoKind::Move) {
                let inbox = MailboxRepository::new(&transaction)
                    .by_role(account, MailboxRole::Inbox)
                    .await
                    .map_err(store_failure)?
                    .map(|mailbox| mailbox.id);
                messages
                    .set_validation_user_moved_in(&group, inbox != Some(destination))
                    .await
                    .map_err(store_failure)?;
            }
            count += messages
                .move_set(&group, destination)
                .await
                .map_err(store_failure)?;
            reloaded.push(source);
            inverse.push(Command::Move {
                target: MessageTarget::Batch {
                    range,
                    account,
                    from: Some(destination),
                },
                to: Some(source),
            });
        }
        if count == 0 {
            return Err(CommandError::rejected("There is nothing here to move"));
        }
        transaction.commit().await.map_err(store_failure)?;

        Ok(Applied {
            folder: None,
            rows: None,
            lasts: None,
            surfaced: false,
            account,
            kind,
            messages: Vec::new(),
            count,
            removed: Vec::new(),
            arrived: None,
            reloaded,
            changed: Vec::new(),
            mailboxes_changed: false,
            contacts_changed: None,
            inverse,
        })
    }

    async fn relocate_rows(
        &self,
        connection: &mut Checkout,
        rows: Vec<Message>,
        to: Destination,
        kind: UndoKind,
    ) -> Result<Applied, CommandError> {
        // `relocate` grouped by account, so the role resolves against this account's folders
        // (#182).
        let account = rows[0].account_id;
        debug_assert!(
            rows.iter().all(|row| row.account_id == account),
            "relocate_rows is single-account by construction; `relocate` groups"
        );
        // A destination in another account becomes the three-phase saga of ADR 0005 Q9; this row is
        // its local-first half.
        if let Destination::Mailbox(mailbox) = to {
            let target = MailboxRepository::new(connection)
                .get(mailbox)
                .await
                .map_err(store_failure)?
                .ok_or_else(|| CommandError::rejected("That folder no longer exists"))?;
            if target.account_id != account {
                return self
                    .cross_account_relocate(connection, rows, &target, kind)
                    .await;
            }
        }
        let destination = mailbox_for(connection, account, to).await?;

        let mut by_source: BTreeMap<MailboxId, Vec<MessageId>> = BTreeMap::new();
        // The toast counts the rows chosen, including those already there (#2086).
        let chosen_rows = conversations(rows.iter());
        for message in &rows {
            if message.mailbox_id == destination {
                continue;
            }
            by_source
                .entry(message.mailbox_id)
                .or_default()
                .push(message.id);
        }
        if by_source.is_empty() {
            return Err(CommandError::rejected("Already there"));
        }

        let at = now();
        // Rows and queue rows are `postio-storage`'s half (ADR 0028); this side owns the
        // transaction, and sync hands over its own (ADR 0008 Q3).
        let transaction = connection.transaction().await.map_err(store_failure)?;
        postio_storage::actions::relocate(
            &transaction,
            account,
            &by_source,
            destination,
            match kind {
                UndoKind::Delete => postio_storage::actions::Relocation::Trash,
                _ => postio_storage::actions::Relocation::Move,
            },
            at,
        )
        .await
        .map_err(store_failure)?;
        // A deliberate move out of the inbox is the person's choice, which expiry must not undo.
        // Automatic and explicit-rule filing uses the storage action directly and never sets this.
        if matches!(kind, UndoKind::Archive | UndoKind::Move) {
            let moved: Vec<MessageId> = by_source.values().flatten().copied().collect();
            let inbox = MailboxRepository::new(&transaction)
                .by_role(account, MailboxRole::Inbox)
                .await
                .map_err(store_failure)?
                .map(|mailbox| mailbox.id);
            MessageRepository::new(&transaction)
                .set_validation_user_moved_many(&moved, inbox != Some(destination))
                .await
                .map_err(store_failure)?;
        }
        transaction.commit().await.map_err(store_failure)?;

        let removed: Vec<(MailboxId, Vec<MessageId>)> = by_source.into_iter().collect();
        let messages: Vec<MessageId> = removed
            .iter()
            .flat_map(|(_, ids)| ids.iter().copied())
            .collect();
        Ok(Applied {
            folder: None,
            rows: Some(chosen_rows),
            lasts: None,
            surfaced: false,
            account,
            kind,
            count: messages.len(),
            messages,
            mailboxes_changed: false,
            contacts_changed: None,
            inverse: removed
                .iter()
                .map(|(source, ids)| Command::Move {
                    target: MessageTarget::Messages(ids.clone()),
                    to: Some(*source),
                })
                .collect(),
            arrived: Some(destination),
            reloaded: Vec::new(),
            changed: Vec::new(),
            removed,
        })
    }

    /// Local-first half of a cross-account move (#188, ADR 0005 Q9): one saga per message; the
    /// remove waits for the copy's confirmation, which the saga table enforces.
    ///
    /// No undo entry yet: the inverse is an inverse saga, which the servers cannot do yet.
    async fn cross_account_relocate(
        &self,
        connection: &mut Checkout,
        rows: Vec<Message>,
        target: &postio_model::Mailbox,
        kind: UndoKind,
    ) -> Result<Applied, CommandError> {
        let account = rows[0].account_id;
        let at = now();
        let transaction = connection.transaction().await.map_err(store_failure)?;
        let mut moved: Vec<MessageId> = Vec::new();
        let mut by_source: BTreeMap<MailboxId, Vec<MessageId>> = BTreeMap::new();
        {
            let messages = MessageRepository::new(&transaction);
            let queue = OperationQueueRepository::new(&transaction);
            let sagas = postio_storage::repository::CrossAccountMoveRepository::new(&transaction);
            let ids: Vec<MessageId> = rows.iter().map(|row| row.id).collect();
            let states = messages
                .validation_filing_states(&ids)
                .await
                .map_err(store_failure)?;
            let target_inbox = MailboxRepository::new(&transaction)
                .by_role(target.account_id, MailboxRole::Inbox)
                .await
                .map_err(store_failure)?
                .map(|mailbox| mailbox.id);
            for row in &rows {
                // The raw `.eml` and payloads are content-addressed, so the copy shares them; the
                // body text is copied since ADR 0020 put it in the row.
                let mut copy = row.clone();
                copy.id = MessageId::UNASSIGNED;
                copy.account_id = target.account_id;
                copy.mailbox_id = target.id;
                copy.thread_id = None;
                // Reset all server identity at once: clearing fields one by one left the copy
                // claiming account A's `remote_id` and `mod_seq` (#940).
                copy.server = postio_model::ServerIdentifiers::default();
                let copy_id = messages.create(&mut copy).await.map_err(store_failure)?;
                if let Some(body) = messages.body(row.id).await.map_err(store_failure)? {
                    messages
                        .set_body(copy_id, &body, row.sync.body_state)
                        .await
                        .map_err(store_failure)?;
                }

                let saga = sagas
                    .create(&postio_storage::repository::NewCrossAccountMove {
                        source_message: row.id,
                        source_account: account,
                        source_mailbox: row.mailbox_id,
                        target_account: target.account_id,
                        target_mailbox: target.id,
                        target_message: Some(copy_id),
                        raw_blob_id: row
                            .raw_blob_id
                            .as_ref()
                            .map(|blob| blob.as_str().to_owned()),
                        rfc_message_id: row
                            .rfc_message_id
                            .as_ref()
                            .map(|id| id.as_str().to_owned()),
                    })
                    .await
                    .map_err(store_failure)?;

                queue
                    .enqueue(
                        target.account_id,
                        postio_model::OperationTarget::Message(copy_id),
                        &Operation::CrossAccountCopy { saga },
                        at,
                    )
                    .await
                    .map_err(store_failure)?;
                queue
                    .enqueue(
                        account,
                        postio_model::OperationTarget::Message(row.id),
                        &Operation::CrossAccountRemove { saga },
                        at,
                    )
                    .await
                    .map_err(store_failure)?;
                messages
                    .set_deleted_locally(&[row.id], true)
                    .await
                    .map_err(store_failure)?;
                // The copy is the occurrence the person will read, so it carries the
                // local detection state; the source row is on its way out.
                if let Some(state) = states.get(&row.id) {
                    if let Some(checked_at) = state.checked_at {
                        messages
                            .set_validation_code(
                                copy_id,
                                state.validation_code.as_deref(),
                                checked_at,
                            )
                            .await
                            .map_err(store_failure)?;
                    }
                    if state.auto_filing_pending {
                        messages
                            .set_auto_filing_pending(copy_id, true)
                            .await
                            .map_err(store_failure)?;
                    }
                }
                if matches!(kind, UndoKind::Archive | UndoKind::Move) {
                    messages
                        .set_validation_user_moved(copy_id, target_inbox != Some(target.id))
                        .await
                        .map_err(store_failure)?;
                }

                moved.push(row.id);
                by_source.entry(row.mailbox_id).or_default().push(row.id);
            }
        }
        transaction.commit().await.map_err(store_failure)?;

        Ok(Applied {
            folder: None,
            rows: None,
            lasts: None,
            surfaced: false,
            account,
            kind,
            count: moved.len(),
            messages: moved,
            // Deliberately empty: see the doc comment. `u` says "nothing to
            // undo" rather than pretending a saga is a move.
            mailboxes_changed: false,
            contacts_changed: None,
            inverse: Vec::new(),
            arrived: None,
            reloaded: Vec::new(),
            changed: Vec::new(),
            removed: by_source.into_iter().collect(),
        })
    }

    /// Hide the targeted messages from every ordinary list until `until`. Row selection only.
    ///
    /// Local only: no queue row, the server never hears of a snooze. Reports `removed` rather than
    /// `changed` because the row leaves the list.
    async fn snooze(
        &self,
        target: &MessageTarget,
        until: Timestamp,
    ) -> Result<Applied, CommandError> {
        let (connection, _permit) = self.connect().await?;
        let rows = match self.aim(&connection, target).await? {
            Aim::Rows(rows) => rows,
            Aim::Bulk(_) => {
                return Err(CommandError::rejected("Select the messages to snooze"));
            }
        };
        let account = rows[0].account_id;
        let ids: Vec<MessageId> = rows.iter().map(|message| message.id).collect();
        MessageRepository::new(&connection)
            .snooze(&ids, until)
            .await
            .map_err(store_failure)?;

        let mut removed: BTreeMap<MailboxId, Vec<MessageId>> = BTreeMap::new();
        for message in &rows {
            removed
                .entry(message.mailbox_id)
                .or_default()
                .push(message.id);
        }
        Ok(Applied {
            folder: None,
            rows: None,
            lasts: None,
            surfaced: false,
            account,
            kind: UndoKind::Snooze,
            count: ids.len(),
            messages: ids.clone(),
            removed: removed.into_iter().collect(),
            arrived: None,
            reloaded: Vec::new(),
            changed: Vec::new(),
            mailboxes_changed: false,
            contacts_changed: None,
            inverse: vec![Command::Unsnooze {
                target: MessageTarget::Messages(ids),
            }],
        })
    }

    /// Cancel a snooze now. Reports `reloaded` rather than `arrived`: nothing moved, the rows
    /// reappear in the folders they were already filed in.
    async fn unsnooze(&self, target: &MessageTarget) -> Result<Applied, CommandError> {
        let (connection, _permit) = self.connect().await?;
        // A conversation row in Snoozed stands for the asleep messages, which a thread's visible
        // members leave out.
        let threads = match self.state.read(|app| app.resolve(target)) {
            Some(Resolved::Thread(thread)) => Some(vec![thread]),
            Some(Resolved::Threads(threads)) => Some(threads),
            _ => None,
        };
        let aimed = match threads {
            Some(threads) => {
                let mut ids = Vec::new();
                for thread in threads {
                    let asleep = ThreadRepository::new(&connection)
                        .snoozed_messages(thread)
                        .await
                        .map_err(store_failure)?;
                    ids.extend(asleep.into_iter().map(|row| row.id));
                }
                if ids.is_empty() {
                    return Err(CommandError::rejected("Nothing there is snoozed"));
                }
                Aim::Rows(self.rows(&connection, ids).await?)
            }
            None => self.aim(&connection, target).await?,
        };
        let rows = match aimed {
            Aim::Rows(rows) => rows,
            Aim::Bulk(_) => {
                return Err(CommandError::rejected("Select the messages to unsnooze"));
            }
        };
        let account = rows[0].account_id;
        let ids: Vec<MessageId> = rows.iter().map(|message| message.id).collect();
        MessageRepository::new(&connection)
            .unsnooze(&ids)
            .await
            .map_err(store_failure)?;

        let reloaded: Vec<MailboxId> = rows
            .iter()
            .map(|message| message.mailbox_id)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        // The way back re-snoozes each message until the time it had, grouped by that time; a
        // message that was not asleep stays awake.
        let mut asleep: BTreeMap<Timestamp, Vec<MessageId>> = BTreeMap::new();
        for message in &rows {
            if let Some(until) = message.snoozed_until {
                asleep.entry(until).or_default().push(message.id);
            }
        }
        Ok(Applied {
            folder: None,
            rows: None,
            lasts: None,
            surfaced: false,
            account,
            kind: UndoKind::Unsnooze,
            count: ids.len(),
            messages: ids,
            removed: Vec::new(),
            arrived: None,
            reloaded,
            changed: Vec::new(),
            mailboxes_changed: false,
            contacts_changed: None,
            inverse: asleep
                .into_iter()
                .map(|(until, ids)| Command::Snooze {
                    target: MessageTarget::Messages(ids),
                    until: Some(until),
                })
                .collect(),
        })
    }

    /// Put a label on the selection, or take it off (#780).
    ///
    /// Writes both the `message_labels` row the UI renders and the IMAP keyword the queue carries;
    /// either alone would be invisible to other clients or have no name or colour.
    /// `want` of `None` toggles, as `Flag` does.
    async fn set_label(
        &self,
        target: &MessageTarget,
        label: LabelId,
        want: Option<bool>,
    ) -> Result<Applied, CommandError> {
        let (mut connection, _permit) = self.connect().await?;
        let rows = match self.aim(&connection, target).await? {
            Aim::Rows(rows) => rows,
            // A whole mailbox would need the counted shape `set_flag_set` has; nothing asks for it
            // yet.
            Aim::Bulk { .. } => {
                return Err(CommandError::rejected(
                    "Labelling a whole mailbox at once is not supported yet",
                ));
            }
        };
        let account = rows[0].account_id;

        let name = {
            let repository = LabelRepository::new(&connection);
            repository
                .get(label)
                .await
                .map_err(store_failure)?
                .ok_or_else(|| CommandError::rejected("That label no longer exists"))?
                .name
        };
        let keyword = Flag::Keyword(name);

        // A loop, not `map().collect()`: the read awaits.
        let carried: Vec<bool> = {
            let repository = LabelRepository::new(&connection);
            let mut carried = Vec::with_capacity(rows.len());
            for message in rows.iter() {
                let labels = repository
                    .for_message(message.id)
                    .await
                    .map_err(store_failure)?;
                carried.push(labels.contains(&label));
            }
            carried
        };
        let wanted = want.unwrap_or_else(|| !carried.iter().all(|has| *has));

        let touched: Vec<&Message> = rows
            .iter()
            .zip(&carried)
            .filter(|(_, has)| **has != wanted)
            .map(|(message, _)| message)
            .collect();
        if touched.is_empty() {
            return Err(CommandError::rejected("Already set"));
        }

        let one: FlagSet = std::iter::once(keyword.clone()).collect();
        let at = now();
        let transaction = connection.transaction().await.map_err(store_failure)?;
        {
            let labels = LabelRepository::new(&transaction);
            let messages = MessageRepository::new(&transaction);
            let queue = OperationQueueRepository::new(&transaction);
            for message in &touched {
                if wanted {
                    labels
                        .attach(message.id, label)
                        .await
                        .map_err(store_failure)?;
                } else {
                    labels
                        .detach(message.id, label)
                        .await
                        .map_err(store_failure)?;
                }
                let mut flags = message.flags.clone();
                if wanted {
                    flags.insert(keyword.clone());
                } else {
                    flags.remove(&keyword);
                }
                messages
                    .set_flags(message.id, &flags, FlagSource::Local)
                    .await
                    .map_err(store_failure)?;
                let operation = if wanted {
                    Operation::SetFlags { flags: one.clone() }
                } else {
                    Operation::ClearFlags { flags: one.clone() }
                };
                queue
                    .enqueue(
                        account,
                        OperationTarget::Message(message.id),
                        &operation,
                        at,
                    )
                    .await
                    .map_err(store_failure)?;
            }
        }
        transaction.commit().await.map_err(store_failure)?;

        let changed: Vec<MessageId> = touched.iter().map(|message| message.id).collect();
        // Every touched row held the opposite value, so one command takes all back.
        let inverse = Command::AddLabel {
            target: MessageTarget::Messages(changed.clone()),
            label: Some(label),
            on: Some(!wanted),
        };
        Ok(Applied {
            folder: None,
            rows: None,
            lasts: None,
            surfaced: false,
            account,
            kind: UndoKind::Label,
            count: changed.len(),
            messages: changed.clone(),
            removed: Vec::new(),
            arrived: None,
            reloaded: Vec::new(),
            changed,
            // A label is a keyword, not a move: no folder gained or lost a row.
            mailboxes_changed: false,
            contacts_changed: None,
            inverse: vec![inverse],
        })
    }

    /// Set or clear one flag across the target. `want` of `None` toggles, and over several rows
    /// that means make them agree.
    ///
    /// Across accounts it is still one decision: a unified selection arrives as one unit per
    /// account, and deciding per unit could flag one account while unflagging another (#811).
    async fn set_flag(
        &self,
        target: &MessageTarget,
        flag: Flag,
        want: Option<bool>,
    ) -> Result<Vec<Applied>, CommandError> {
        let (mut connection, _permit) = self.connect().await?;
        match self.aim(&connection, target).await? {
            Aim::Rows(rows) => self
                .set_flag_rows(&mut connection, rows, flag, want)
                .await
                .map(|one| vec![one]),
            Aim::Bulk(units) => {
                let wanted = match want {
                    Some(wanted) => wanted,
                    None => self.agreeing_on(&connection, &units, &flag).await?,
                };
                let mut applied = Vec::with_capacity(units.len());
                let mut nothing_to_do = None;
                for unit in units {
                    match self
                        .set_flag_set(
                            &mut connection,
                            unit.set,
                            unit.account,
                            unit.from,
                            flag.clone(),
                            Some(wanted),
                        )
                        .await
                    {
                        Ok(one) => applied.push(one),
                        // This account already agreed; that is a failure only if no account had
                        // anything to do.
                        Err(CommandError::Rejected(reason)) => nothing_to_do = Some(reason),
                        Err(error) => return Err(error),
                    }
                }
                match (applied.is_empty(), nothing_to_do) {
                    (true, Some(reason)) => Err(CommandError::Rejected(reason)),
                    _ => Ok(applied),
                }
            }
        }
    }

    /// Which way a toggle over `units` goes: on, unless they all carry it. One indexed `count(*)`
    /// per unit, never a read.
    async fn agreeing_on(
        &self,
        connection: &Checkout,
        units: &[BulkUnit],
        flag: &Flag,
    ) -> Result<bool, CommandError> {
        let column = ColumnFlag::of(flag)
            .ok_or_else(|| CommandError::rejected("That flag does not work on a whole mailbox"))?;
        let repository = MessageRepository::new(connection);
        for unit in units {
            let disagreeing = repository
                .count_set(&unit.set.clone().with_flag(column, false))
                .await
                .map_err(store_failure)?;
            if disagreeing > 0 {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Set or clear one flag across a whole mailbox without naming a row: two indexed counts and
    /// three statements.
    ///
    /// Both sides are counted: the toggle needs the disagreeing count, the toast needs the other,
    /// and together they tell an empty mailbox from one that already agrees.
    /// The queue rows are written only over the disagreeing rows, because the queue run is the undo
    /// set and `u` must not clear a flag this action never set.
    async fn set_flag_set(
        &self,
        connection: &mut Checkout,
        set: MessageSet,
        account: AccountId,
        from: Option<MailboxId>,
        flag: Flag,
        want: Option<bool>,
    ) -> Result<Applied, CommandError> {
        // Only the two flags with a column of their own; `Flag` and `ToggleRead` are the only
        // flagging verbs.
        let column = ColumnFlag::of(&flag)
            .ok_or_else(|| CommandError::rejected("That flag does not work on a whole mailbox"))?;
        let repository = MessageRepository::new(connection);
        let carrying = |present: bool| set.clone().with_flag(column, present);
        let without = repository
            .count_set(&carrying(false))
            .await
            .map_err(store_failure)? as usize;
        let with = repository
            .count_set(&carrying(true))
            .await
            .map_err(store_failure)? as usize;
        if without + with == 0 {
            return Err(CommandError::rejected("There is nothing here to change"));
        }

        let wanted = want.unwrap_or(without > 0);
        let changing = carrying(!wanted);
        let count = if wanted { without } else { with };
        if count == 0 {
            return Err(CommandError::rejected("Already set"));
        }

        // Which folders to reload, answered now: a bulk unflag over Flagged empties its own
        // predicate, so a query after the commit would answer "no folders".
        let reloaded = match from {
            Some(from) => vec![from],
            None => MessageRepository::new(connection)
                .mailboxes_of_set(&changing)
                .await
                .map_err(store_failure)?,
        };

        let one: FlagSet = std::iter::once(flag.clone()).collect();
        let operation = if wanted {
            Operation::SetFlags { flags: one }
        } else {
            Operation::ClearFlags { flags: one }
        };
        let at = now();
        let transaction = connection.transaction().await.map_err(store_failure)?;
        // Enqueue before writing: the predicate is "the rows that disagree", and after the write
        // none do.
        let range = OperationQueueRepository::new(&transaction)
            .enqueue_set(account, &changing, &operation, at)
            .await
            .map_err(store_failure)?
            .ok_or_else(|| CommandError::rejected("Already set"))?;
        MessageRepository::new(&transaction)
            .set_flag_on_set(&changing, column, wanted)
            .await
            .map_err(store_failure)?;
        transaction.commit().await.map_err(store_failure)?;

        let target = MessageTarget::Batch {
            range,
            account,
            from,
        };
        let inverse = match flag {
            Flag::Seen => Command::ToggleRead {
                target,
                unread: Some(wanted),
            },
            _ => Command::Flag {
                target,
                flagged: Some(!wanted),
            },
        };
        Ok(Applied {
            folder: None,
            rows: None,
            lasts: None,
            surfaced: false,
            account,
            kind: kind_for(&flag, wanted).await,
            messages: Vec::new(),
            count,
            removed: Vec::new(),
            arrived: None,
            reloaded,
            changed: Vec::new(),
            mailboxes_changed: false,
            contacts_changed: None,
            inverse: vec![inverse],
        })
    }

    async fn set_flag_rows(
        &self,
        connection: &mut Checkout,
        rows: Vec<Message>,
        flag: Flag,
        want: Option<bool>,
    ) -> Result<Applied, CommandError> {
        let account = rows[0].account_id;
        let wanted =
            want.unwrap_or_else(|| !rows.iter().all(|message| message.flags.contains(&flag)));

        let touched: Vec<&Message> = rows
            .iter()
            .filter(|message| message.flags.contains(&flag) != wanted)
            .collect();
        if touched.is_empty() {
            return Err(CommandError::rejected("Already set"));
        }

        let at = now();
        // Rows, queue entries and thread recompute are `postio-storage`'s half (ADR 0028); this
        // side owns the transaction.
        let transaction = connection.transaction().await.map_err(store_failure)?;
        let siblings =
            postio_storage::actions::set_flag(&transaction, account, &touched, &flag, wanted, at)
                .await
                .map_err(store_failure)?;
        transaction.commit().await.map_err(store_failure)?;

        let changed: Vec<MessageId> = touched.iter().map(|message| message.id).collect();
        // Repaint wider than the change: a list row is its conversation's representative and
        // `pages_holding` matches row ids, so a sibling marked read left the row unread (#754). The
        // inverse and queue stay as wide as the touch.
        let mut repaint = changed.clone();
        repaint.extend(siblings);
        repaint.sort_unstable();
        repaint.dedup();
        let inverse = match flag {
            Flag::Seen => Command::ToggleRead {
                target: MessageTarget::Messages(changed.clone()),
                unread: Some(wanted),
            },
            _ => Command::Flag {
                target: MessageTarget::Messages(changed.clone()),
                flagged: Some(!wanted),
            },
        };
        Ok(Applied {
            folder: None,
            rows: Some(conversations(touched.iter().copied())),
            lasts: None,
            surfaced: false,
            account,
            kind: kind_for(&flag, wanted).await,
            count: changed.len(),
            messages: changed,
            removed: Vec::new(),
            arrived: None,
            reloaded: Vec::new(),
            changed: repaint,
            mailboxes_changed: false,
            contacts_changed: None,
            inverse: vec![inverse],
        })
    }

    async fn announce(&self, applied: Applied, events: &EventSink, recording: Recording) {
        let account = applied.account;
        for (mailbox, messages) in &applied.removed {
            events.emit(Event::MessagesRemoved {
                account,
                mailbox: *mailbox,
                messages: messages.clone(),
            });
        }
        if let Some(mailbox) = applied.arrived {
            // An undone archive has to reappear now, not at the next sync.
            events.emit(Event::MessageListChanged { account, mailbox });
        }
        for mailbox in &applied.reloaded {
            events.emit(Event::MessageListChanged {
                account,
                mailbox: *mailbox,
            });
        }
        if !applied.changed.is_empty() {
            events.emit(Event::MessagesChanged {
                account,
                messages: applied.changed.clone(),
            });
            if Applied::changes_authenticity(applied.kind) {
                events.emit(Event::AuthenticityChanged {
                    account,
                    messages: applied.changed.clone(),
                });
            }
        }
        if applied.mailboxes_changed {
            events.emit(Event::MailboxesChanged { account });
        }
        if applied.surfaced {
            events.emit(Event::SurfacedChanged);
        }
        if let Some(names_changed) = applied.contacts_changed {
            events.emit(Event::ContactsChanged { names_changed });
        }
        if !recording.records().await {
            return;
        }
        // A bulk unit knows its size, not its members; `UndoEntry::new` would count the empty list
        // and the toast would say nothing happened.
        let entry = if applied.messages.len() == applied.count {
            UndoEntry::new(applied.kind, applied.messages, applied.inverse)
        } else {
            UndoEntry::bulk(applied.kind, applied.count, applied.inverse)
        };
        let entry = match applied.rows {
            Some(rows) if !entry.is_bulk() => entry.acting_on(rows.rows, rows.holding),
            _ => entry,
        };
        let entry = match applied.folder {
            Some(folder) => entry.into_folder(folder),
            None => entry,
        };
        self.record_undo(entry, applied.lasts, events).await;
    }

    async fn record_undo(
        &self,
        entry: UndoEntry,
        lasts: Option<std::time::Duration>,
        events: &EventSink,
    ) {
        let entry = match lasts {
            Some(window) => entry.lasting(window),
            None => entry,
        };
        // Describe from the stack's entry: a burst coalesces into the unit already there.
        let description = self.stack().await.record(entry).description();
        events.emit(Event::ActionCompleted {
            description,
            undoable: true,
        });
    }

    async fn calendar_verb(
        &self,
        command: &Command,
    ) -> Result<Option<calendar::Changed>, CommandError> {
        let save = |event, calendar, fields, scope, send| calendar::Save {
            event,
            calendar,
            fields,
            scope,
            send,
        };
        Ok(Some(match command {
            Command::SaveEvent {
                event,
                calendar,
                fields,
                scope,
            } => {
                self.save_event(save(
                    event.as_ref(),
                    *calendar,
                    fields.as_ref(),
                    *scope,
                    false,
                ))
                .await?
            }
            Command::SaveAndSendEvent {
                event,
                calendar,
                fields,
                scope,
            } => {
                self.save_event(save(
                    event.as_ref(),
                    *calendar,
                    fields.as_ref(),
                    *scope,
                    true,
                ))
                .await?
            }
            Command::DeleteEvent {
                event,
                scope,
                tell_guests,
            } => self.delete_event(event, *scope, *tell_guests).await?,
            Command::AcceptEvent { event } => {
                self.answer_event(event, postio_calendar::Answer::Accept)
                    .await?
            }
            Command::DeclineEvent { event } => {
                self.answer_event(event, postio_calendar::Answer::Decline)
                    .await?
            }
            Command::TentativeEvent { event } => {
                self.answer_event(event, postio_calendar::Answer::Tentative)
                    .await?
            }
            Command::ProposeTime {
                event: Some(event),
                start: Some(start),
            } => self.propose_time(event, *start).await?,
            Command::ProposeTime { .. } => {
                return Err(CommandError::rejected("Pick a time to propose"));
            }
            Command::MoveEventTo {
                event,
                start,
                scope,
                tell_guests,
            } => self.move_event(event, *start, *scope, *tell_guests).await?,
            Command::MoveEvent => return Err(CommandError::rejected("Pick when to move it to")),
            Command::DuplicateEventOf { event } => self.duplicate_event(*event).await?,
            Command::DuplicateEvent => return Err(CommandError::rejected("Pick an event first")),
            Command::RevertEventChange { change } => self.revert_event_change(*change).await?,
            _ => return Ok(None),
        }))
    }

    async fn rows(
        &self,
        connection: &Checkout,
        ids: Vec<MessageId>,
    ) -> Result<Vec<Message>, CommandError> {
        let repository = MessageRepository::new(connection);
        let mut rows = Vec::with_capacity(ids.len());
        for id in ids {
            let Some(message) = repository.get(id).await.map_err(store_failure)? else {
                // The row can be gone by the time a key press reaches here.
                continue;
            };
            rows.push(message);
        }
        if rows.is_empty() {
            return Err(CommandError::rejected("Those messages are no longer here"));
        }
        Ok(rows)
    }

    /// What a verb will act on: rows, or a predicate. The whole-mailbox cases (`Everything`,
    /// `Batch`) never become rows.
    async fn aim(
        &self,
        connection: &Checkout,
        target: &MessageTarget,
    ) -> Result<Aim, CommandError> {
        let resolved = self
            .state
            .read(|app| app.resolve(target))
            .ok_or_else(|| CommandError::rejected("Nothing selected"))?;
        let units = match resolved {
            Resolved::Messages(ids) => return self.rows(connection, ids).await.map(Aim::Rows),
            Resolved::Thread(thread) => {
                let ids = thread_messages(connection, thread).await?;
                return self.rows(connection, ids).await.map(Aim::Rows);
            }
            Resolved::Threads(threads) => {
                let mut ids = Vec::new();
                for thread in threads {
                    ids.extend(thread_messages(connection, thread).await?);
                }
                return self.rows(connection, ids).await.map(Aim::Rows);
            }
            Resolved::Everything { scope, except } => match scope {
                ViewScope::Mailbox(mailbox) => vec![BulkUnit {
                    set: MessageSet::InMailbox { mailbox, except },
                    account: account_of(connection, mailbox).await?,
                    from: Some(mailbox),
                }],
                ViewScope::Flagged(account) => vec![BulkUnit {
                    set: MessageSet::Flagged { account, except },
                    account,
                    from: None,
                }],
                // Accounts come off the scope, not looked up again: one that reconnected since was
                // not in the selection the user saw (#811).
                // Each predicate is the account's inbox, which is what Unified shows (#1692).
                // Focus: held digest mail is not listed so not selected; a deselected row is a
                // conversation folded across accounts, so every copy stays out.
                ViewScope::Focus { accounts } => {
                    let (lone, except_threads) = focus_exceptions(connection, &except).await?;
                    let folders = MailboxRepository::new(connection);
                    let mut units = Vec::with_capacity(accounts.len());
                    for account in accounts {
                        let Some(inbox) = folders
                            .by_role(account, MailboxRole::Inbox)
                            .await
                            .map_err(store_failure)?
                        else {
                            continue;
                        };
                        units.push(BulkUnit {
                            set: MessageSet::InFocusInbox {
                                mailbox: inbox.id,
                                except: lone.clone(),
                                except_threads: except_threads.clone(),
                            },
                            account,
                            from: Some(inbox.id),
                        });
                    }
                    units
                }
                ViewScope::Unified { accounts } => {
                    let folders = MailboxRepository::new(connection);
                    let mut units = Vec::with_capacity(accounts.len());
                    for account in accounts {
                        let Some(inbox) = folders
                            .by_role(account, MailboxRole::Inbox)
                            .await
                            .map_err(store_failure)?
                        else {
                            continue;
                        };
                        units.push(BulkUnit {
                            set: MessageSet::InMailbox {
                                mailbox: inbox.id,
                                except: except.clone(),
                            },
                            account,
                            from: Some(inbox.id),
                        });
                    }
                    units
                }
            },
            Resolved::Batch {
                range,
                account,
                from,
            } => vec![BulkUnit {
                set: MessageSet::Queued(range),
                account,
                from,
            }],
        };
        // An aggregate reaching no account must not silently do nothing.
        if units.is_empty() {
            return Err(CommandError::rejected("Nothing selected"));
        }
        Ok(Aim::Bulk(units))
    }

    /// Settle a draft whose send could not be confirmed: it did arrive (ADR 0021 Decision 3, #674).
    ///
    /// `None` means the draft the list is on.
    /// Point one of `account`'s roles at the folder at `path`, or back to automatic (ADR 0035).
    ///
    /// One transaction: the chosen row takes the role and every other row wearing it goes back to
    /// `Regular` (#964). Back to automatic clears the map and leaves the rows as they are. Mail is
    /// never moved (#164).
    async fn map_mailbox_role(
        &self,
        account: Option<AccountId>,
        role: Option<MailboxRole>,
        path: Option<&str>,
    ) -> Result<Applied, CommandError> {
        let Some(account) = account else {
            return Err(CommandError::rejected("Pick an account first"));
        };
        let Some(role) = role else {
            return Err(CommandError::rejected("Pick a role to map"));
        };
        if !role.is_special() || matches!(role, MailboxRole::Inbox | MailboxRole::Flagged) {
            return Err(CommandError::rejected(
                "That is not a role a folder can be mapped to",
            ));
        }

        let (mut connection, _permit) = self.connect().await?;
        let previous = MailboxRoleRepository::new(&connection)
            .for_account(account)
            .await
            .map_err(store_failure)?
            .into_iter()
            .find(|(mapped, _)| *mapped == role)
            .map(|(_, path)| path);
        if previous.as_deref() == path {
            return Err(CommandError::rejected("Already mapped there"));
        }

        let transaction = connection.transaction().await.map_err(store_failure)?;
        let roles = MailboxRoleRepository::new(&transaction);
        let mailboxes = MailboxRepository::new(&transaction);
        match path {
            Some(path) => {
                let chosen = mailboxes
                    .by_path(account, path)
                    .await
                    .map_err(store_failure)?
                    .filter(|mailbox| mailbox.selectable)
                    .ok_or_else(|| CommandError::rejected("This account has no such folder"))?;
                roles
                    .set(account, role, path)
                    .await
                    .map_err(store_failure)?;
                for mut mailbox in mailboxes
                    .list_for_account(account)
                    .await
                    .map_err(store_failure)?
                {
                    let wanted = if mailbox.id == chosen.id {
                        role
                    } else if mailbox.role == role {
                        MailboxRole::Regular
                    } else {
                        continue;
                    };
                    if mailbox.role != wanted {
                        mailbox.role = wanted;
                        mailboxes.update(&mailbox).await.map_err(store_failure)?;
                    }
                }
            }
            None => roles.clear(account, role).await.map_err(store_failure)?,
        }
        transaction.commit().await.map_err(store_failure)?;

        Ok(Applied {
            folder: None,
            rows: None,
            lasts: None,
            surfaced: false,
            account,
            kind: UndoKind::MapMailboxRole,
            count: 1,
            messages: Vec::new(),
            removed: Vec::new(),
            arrived: None,
            reloaded: Vec::new(),
            changed: Vec::new(),
            mailboxes_changed: true,
            contacts_changed: None,
            inverse: vec![Command::MapMailboxRole {
                account: Some(account),
                role: Some(role),
                path: previous,
            }],
        })
    }

    async fn create_folder(
        &self,
        account: Option<AccountId>,
        parent: Option<MailboxId>,
        name: Option<&str>,
    ) -> Result<Applied, CommandError> {
        let Some(account) = account else {
            return Err(CommandError::rejected("Pick an account first"));
        };
        let Some(name) = name.map(str::trim).filter(|name| !name.is_empty()) else {
            return Err(CommandError::rejected("A new folder needs a name"));
        };
        let (mut connection, _permit) = self.connect().await?;
        let transaction = connection.transaction().await.map_err(store_failure)?;
        let mailboxes = MailboxRepository::new(&transaction);
        let existing = mailboxes
            .list_for_account(account)
            .await
            .map_err(store_failure)?;
        let parent_row = match parent {
            None => None,
            Some(id) => Some(
                existing
                    .iter()
                    .find(|mailbox| mailbox.id == id)
                    .ok_or_else(|| CommandError::rejected("This account has no such folder"))?,
            ),
        };
        let delimiter = parent_row
            .and_then(|parent| parent.delimiter)
            .or_else(|| {
                existing
                    .iter()
                    .find(|mailbox| mailbox.role == MailboxRole::Inbox)
                    .and_then(|inbox| inbox.delimiter)
            })
            .unwrap_or('/');
        if name.contains(delimiter) {
            return Err(CommandError::rejected(format!(
                "A folder's name cannot hold \"{delimiter}\""
            )));
        }
        if parent_row.is_none() && MailboxRole::guess_from_name(name).is_special() {
            return Err(CommandError::rejected("That name is a special folder's"));
        }
        let path = match parent_row {
            Some(parent) => format!("{}{delimiter}{name}", parent.path),
            None => name.to_owned(),
        };
        if existing
            .iter()
            .any(|mailbox| mailbox.path.eq_ignore_ascii_case(&path))
        {
            return Err(CommandError::rejected("There is a folder by that name"));
        }
        let mut folder = postio_model::Mailbox::new(account, &path, Some(delimiter));
        folder.role = MailboxRole::Regular;
        folder.parent_id = parent;
        folder.pending_create = true;
        let id = mailboxes.create(&mut folder).await.map_err(store_failure)?;
        OperationQueueRepository::new(&transaction)
            .enqueue(
                account,
                OperationTarget::Mailbox(id),
                &Operation::CreateMailbox { mailbox: id },
                now(),
            )
            .await
            .map_err(store_failure)?;
        transaction.commit().await.map_err(store_failure)?;
        Ok(Applied {
            folder: None,
            rows: None,
            lasts: None,
            surfaced: false,
            account,
            kind: UndoKind::CreateFolder,
            count: 1,
            messages: Vec::new(),
            removed: Vec::new(),
            arrived: None,
            reloaded: Vec::new(),
            changed: Vec::new(),
            mailboxes_changed: true,
            contacts_changed: None,
            inverse: vec![Command::DeleteFolder { mailbox: Some(id) }],
        })
    }

    async fn rename_folder(
        &self,
        mailbox: Option<MailboxId>,
        name: Option<&str>,
    ) -> Result<Applied, CommandError> {
        let Some(mailbox) = mailbox else {
            return Err(CommandError::rejected("Pick a folder first"));
        };
        let Some(name) = name.map(str::trim).filter(|name| !name.is_empty()) else {
            return Err(CommandError::rejected("A folder needs a name"));
        };
        let (mut connection, _permit) = self.connect().await?;
        let transaction = connection.transaction().await.map_err(store_failure)?;
        let mailboxes = MailboxRepository::new(&transaction);
        let folder = mailboxes
            .get(mailbox)
            .await
            .map_err(store_failure)?
            .ok_or_else(|| CommandError::rejected("That folder is gone already"))?;
        let existing = mailboxes
            .list_for_account(folder.account_id)
            .await
            .map_err(store_failure)?;
        if folder.role != MailboxRole::Regular {
            return Err(CommandError::rejected("A special folder keeps its name"));
        }
        let mut ancestor = folder.parent_id;
        while let Some(parent) = ancestor.and_then(|id| existing.iter().find(|row| row.id == id)) {
            if matches!(parent.role, MailboxRole::Trash | MailboxRole::Junk) {
                return Err(CommandError::rejected(
                    "A folder in Trash or Junk keeps its name",
                ));
            }
            ancestor = parent.parent_id;
        }
        let delimiter = folder.delimiter.unwrap_or('/');
        if name.contains(delimiter) {
            return Err(CommandError::rejected(format!(
                "A folder's name cannot hold \"{delimiter}\""
            )));
        }
        let parent_path = folder
            .path
            .rsplit_once(delimiter)
            .map(|(parent, _)| parent.to_owned());
        if parent_path.is_none() && MailboxRole::guess_from_name(name).is_special() {
            return Err(CommandError::rejected("That name is a special folder's"));
        }
        let path = match &parent_path {
            Some(parent) => format!("{parent}{delimiter}{name}"),
            None => name.to_owned(),
        };
        if path == folder.path {
            return Err(CommandError::rejected("That is its name already"));
        }
        if existing
            .iter()
            .any(|row| row.id != folder.id && row.path.eq_ignore_ascii_case(&path))
        {
            return Err(CommandError::rejected("There is a folder by that name"));
        }

        let queue = OperationQueueRepository::new(&transaction);
        let queued = match &folder.pending_rename {
            Some(_) => match queue
                .pending_for(OperationTarget::Mailbox(mailbox))
                .await
                .map_err(store_failure)?
            {
                Some(row)
                    if row.state == OperationState::Pending
                        && matches!(row.operation, Operation::RenameMailbox { .. }) =>
                {
                    Some(row.id)
                }
                _ => {
                    return Err(CommandError::rejected(
                        "The server is renaming it now; try again in a moment",
                    ));
                }
            },
            None => None,
        };
        let inside = format!("{}{delimiter}", folder.path);
        for row in existing
            .iter()
            .filter(|row| row.id == folder.id || row.path.starts_with(&inside))
        {
            let mut renamed = row.clone();
            renamed.path = format!("{path}{}", &row.path[folder.path.len()..]);
            if row.id == folder.id {
                renamed.name = name.to_owned();
            }
            renamed.pending_rename = match (&row.pending_rename, row.pending_create) {
                (_, true) => None,
                (Some(server), false) => Some(server.clone()),
                (None, false) => Some(row.path.clone()),
            }
            .filter(|server| *server != renamed.path);
            mailboxes.update(&renamed).await.map_err(store_failure)?;
        }
        match queued {
            Some(id) if folder.pending_rename.as_deref() == Some(path.as_str()) => {
                queue.delete(id).await.map_err(store_failure)?;
            }
            Some(_) => {}
            None if folder.pending_create => {}
            None => {
                queue
                    .enqueue(
                        folder.account_id,
                        OperationTarget::Mailbox(mailbox),
                        &Operation::RenameMailbox {
                            mailbox,
                            from: folder.path.clone(),
                        },
                        now(),
                    )
                    .await
                    .map_err(store_failure)?;
            }
        }
        transaction.commit().await.map_err(store_failure)?;
        Ok(Applied {
            folder: None,
            rows: None,
            lasts: None,
            surfaced: false,
            account: folder.account_id,
            kind: UndoKind::RenameFolder,
            count: 1,
            messages: Vec::new(),
            removed: Vec::new(),
            arrived: None,
            reloaded: Vec::new(),
            changed: Vec::new(),
            mailboxes_changed: true,
            contacts_changed: None,
            inverse: vec![Command::RenameFolder {
                mailbox: Some(mailbox),
                name: Some(folder.name),
            }],
        })
    }

    async fn delete_folder(&self, mailbox: Option<MailboxId>) -> Result<Applied, CommandError> {
        let Some(mailbox) = mailbox else {
            return Err(CommandError::rejected("Pick a folder first"));
        };
        let (mut connection, _permit) = self.connect().await?;
        let transaction = connection.transaction().await.map_err(store_failure)?;
        let mailboxes = MailboxRepository::new(&transaction);
        let mut folder = mailboxes
            .get(mailbox)
            .await
            .map_err(store_failure)?
            .filter(|folder| !folder.pending_delete)
            .ok_or_else(|| CommandError::rejected("That folder is gone already"))?;
        if folder.role.is_special() {
            return Err(CommandError::rejected("A special folder stays"));
        }
        if folder.pending_rename.is_some() {
            return Err(CommandError::rejected(
                "The server is renaming it now; try again in a moment",
            ));
        }
        let queue = OperationQueueRepository::new(&transaction);
        let under = format!("{}{}", folder.path, folder.delimiter.unwrap_or('/'));
        let has_subfolders = mailboxes
            .list_for_account(folder.account_id)
            .await
            .map_err(store_failure)?
            .iter()
            .any(|other| other.parent_id == Some(mailbox) || other.path.starts_with(&under));
        let far = now() + jiff::SignedDuration::from_hours(24 * 365);
        let queued_into = queue
            .pending(folder.account_id, far)
            .await
            .map_err(store_failure)?
            .iter()
            .any(|row| lands_in(&row.operation, mailbox));
        if has_subfolders
            || queued_into
            || mailboxes
                .holds_messages(mailbox)
                .await
                .map_err(store_failure)?
        {
            return Err(CommandError::rejected(postio_ui::places::NOT_EMPTY));
        }
        let inverse = Command::RestoreFolder {
            mailbox,
            account: folder.account_id,
            path: folder.path.clone(),
            delimiter: folder.delimiter,
            parent: folder.parent_id,
        };
        if folder.pending_create {
            mailboxes.delete(mailbox).await.map_err(store_failure)?;
        } else {
            folder.pending_delete = true;
            mailboxes.update(&folder).await.map_err(store_failure)?;
            queue
                .enqueue(
                    folder.account_id,
                    OperationTarget::Mailbox(mailbox),
                    &Operation::DeleteMailbox { mailbox },
                    now(),
                )
                .await
                .map_err(store_failure)?;
        }
        transaction.commit().await.map_err(store_failure)?;
        Ok(folder_changed(
            folder.account_id,
            UndoKind::DeleteFolder,
            vec![inverse],
        ))
    }

    async fn restore_folder(
        &self,
        mailbox: MailboxId,
        account: AccountId,
        path: &str,
        delimiter: Option<char>,
        parent: Option<MailboxId>,
    ) -> Result<Applied, CommandError> {
        let (mut connection, _permit) = self.connect().await?;
        let transaction = connection.transaction().await.map_err(store_failure)?;
        let mailboxes = MailboxRepository::new(&transaction);
        let queue = OperationQueueRepository::new(&transaction);
        match mailboxes.get(mailbox).await.map_err(store_failure)? {
            Some(mut folder) => {
                if let Some(queued) = queue
                    .pending_for(OperationTarget::Mailbox(mailbox))
                    .await
                    .map_err(store_failure)?
                    .filter(|queued| matches!(queued.operation, Operation::DeleteMailbox { .. }))
                {
                    queue.delete(queued.id).await.map_err(store_failure)?;
                }
                folder.pending_delete = false;
                mailboxes.update(&folder).await.map_err(store_failure)?;
            }
            None => {
                if mailboxes
                    .by_path(account, path)
                    .await
                    .map_err(store_failure)?
                    .is_some()
                {
                    return Err(CommandError::rejected("There is a folder by that name"));
                }
                let mut folder = postio_model::Mailbox::new(account, path, delimiter);
                folder.id = mailbox;
                folder.role = MailboxRole::Regular;
                folder.parent_id = parent;
                folder.pending_create = true;
                mailboxes
                    .recreate(&mut folder)
                    .await
                    .map_err(store_failure)?;
                queue
                    .enqueue(
                        account,
                        OperationTarget::Mailbox(mailbox),
                        &Operation::CreateMailbox { mailbox },
                        now(),
                    )
                    .await
                    .map_err(store_failure)?;
            }
        }
        transaction.commit().await.map_err(store_failure)?;
        Ok(folder_changed(
            account,
            UndoKind::DeleteFolder,
            vec![Command::DeleteFolder {
                mailbox: Some(mailbox),
            }],
        ))
    }

    /// A join, split, deletion or new person changes which addresses people own: tell the filing
    /// pass and Focus's tasks again (ADR 0048).
    async fn rules_follow_people(&self) {
        if self.focus.is_on()
            && let Err(reason) = self.focus.refresh(&self.database).await
        {
            tracing::warn!(%reason, "could not follow a change to who owns what: {reason}");
        }
    }

    /// Join people, or take a join back. The store's receipt is the inverse, so taking it back is
    /// exact.
    async fn join_contacts(&self, action: &ContactJoinAction) -> Result<Applied, CommandError> {
        let (connection, _permit) = self.connect().await?;
        let contacts = ContactRepository::new(&connection);
        match action {
            ContactJoinAction::Ask => Err(CommandError::rejected("Pick the people to join")),
            ContactJoinAction::Join {
                into,
                others,
                name,
                organization,
            } => {
                if others.is_empty() {
                    return Err(CommandError::rejected("Pick at least two people to join"));
                }
                if name.trim().is_empty() {
                    return Err(CommandError::rejected("A joined contact needs a name"));
                }
                let receipt = contacts
                    .join(*into, others, name.trim(), organization.as_deref())
                    .await
                    .map_err(contact_failure)?;
                Ok(contacts_applied(
                    UndoKind::JoinContacts,
                    true,
                    vec![Command::ContactJoin {
                        action: ContactJoinAction::Unjoin(receipt),
                    }],
                ))
            }
            ContactJoinAction::Unjoin(receipt) => {
                contacts.unjoin(receipt).await.map_err(contact_failure)?;
                Ok(contacts_applied(UndoKind::JoinContacts, true, Vec::new()))
            }
        }
    }

    async fn contact_address(
        &self,
        action: &ContactAddressAction,
    ) -> Result<Applied, CommandError> {
        let (connection, _permit) = self.connect().await?;
        let contacts = ContactRepository::new(&connection);
        match action {
            ContactAddressAction::Ask => Err(CommandError::rejected("Type the address to add")),
            ContactAddressAction::Add { person, address } => {
                // A deleted person's address moves without asking, and undo gives it back.
                let before = contacts
                    .by_address(&address.address)
                    .await
                    .map_err(store_failure)?
                    .map(|owner| (owner.id, owner.state));
                let added = contacts
                    .add_address(*person, address)
                    .await
                    .map_err(contact_failure)?;
                let back = match before {
                    Some((owner, state)) => {
                        let emptied = contacts
                            .get(owner)
                            .await
                            .map_err(store_failure)?
                            .filter(|now| now.addresses.is_empty())
                            .map(|_| state);
                        Command::ContactAddAddress {
                            action: ContactAddressAction::Put {
                                address: added,
                                to: Some(owner),
                                revive: emptied,
                            },
                        }
                    }
                    None => Command::ContactAddAddress {
                        action: ContactAddressAction::Put {
                            address: added,
                            to: None,
                            revive: None,
                        },
                    },
                };
                Ok(contacts_applied(UndoKind::ContactAddress, true, vec![back]))
            }
            ContactAddressAction::Put {
                address,
                to,
                revive,
            } => {
                let moved = match to {
                    Some(to) => contacts.move_address(*address, *to, *revive).await,
                    None => contacts.release_address(*address).await,
                }
                .map_err(contact_failure)?;
                let back = Command::ContactAddAddress {
                    action: ContactAddressAction::Put {
                        address: *address,
                        to: moved.previous,
                        revive: moved.emptied,
                    },
                };
                Ok(contacts_applied(UndoKind::ContactAddress, true, vec![back]))
            }
        }
    }

    async fn detach_address(&self, address: AddressId) -> Result<Applied, CommandError> {
        let (connection, _permit) = self.connect().await?;
        let contacts = ContactRepository::new(&connection);
        let original = contacts
            .owner_of_address(address)
            .await
            .map_err(contact_failure)?
            .ok_or_else(|| CommandError::rejected("That address belongs to nobody"))?;
        contacts
            .detach_address(address)
            .await
            .map_err(contact_failure)?;
        Ok(contacts_applied(
            UndoKind::DetachAddress,
            true,
            vec![Command::ContactAddAddress {
                action: ContactAddressAction::Put {
                    address,
                    to: Some(original),
                    revive: None,
                },
            }],
        ))
    }

    async fn set_preferred(
        &self,
        person: ContactId,
        address: AddressId,
    ) -> Result<Applied, CommandError> {
        let (connection, _permit) = self.connect().await?;
        let previous = ContactRepository::new(&connection)
            .set_preferred(person, address)
            .await
            .map_err(contact_failure)?;
        Ok(contacts_applied(
            UndoKind::PreferredAddress,
            false,
            vec![Command::ContactSetPreferred {
                person: Some(person),
                address: Some(previous),
            }],
        ))
    }

    /// Make a person the user typed in. Undo gives each address back to whoever had it.
    async fn new_contact(&self, action: &ContactNewAction) -> Result<Applied, CommandError> {
        let ContactNewAction::Create { name, addresses } = action else {
            return Err(CommandError::rejected("Type a name and an address"));
        };
        if addresses.is_empty() {
            return Err(CommandError::rejected("A contact needs an address"));
        }
        let (connection, _permit) = self.connect().await?;
        let contacts = ContactRepository::new(&connection);
        let mut before = Vec::with_capacity(addresses.len());
        for address in addresses {
            before.push(
                contacts
                    .by_address(&address.address)
                    .await
                    .map_err(store_failure)?
                    .map(|owner| (owner.id, owner.state)),
            );
        }
        let person = contacts
            .create(name.as_deref(), addresses)
            .await
            .map_err(contact_failure)?;
        let mut inverse = Vec::with_capacity(addresses.len());
        for (address, before) in addresses.iter().zip(before) {
            let Some(id) = contacts
                .get(person)
                .await
                .map_err(store_failure)?
                .and_then(|made| {
                    made.addresses
                        .iter()
                        .find(|a| a.address.address.eq_ignore_ascii_case(&address.address))
                        .map(|a| a.id)
                })
            else {
                continue;
            };
            let back = match before {
                Some((owner, state)) => {
                    let emptied = contacts
                        .get(owner)
                        .await
                        .map_err(store_failure)?
                        .filter(|now| now.addresses.is_empty())
                        .map(|_| state);
                    ContactAddressAction::Put {
                        address: id,
                        to: Some(owner),
                        revive: emptied,
                    }
                }
                None => ContactAddressAction::Put {
                    address: id,
                    to: None,
                    revive: None,
                },
            };
            inverse.push(Command::ContactAddAddress { action: back });
        }
        Ok(contacts_applied(UndoKind::CreateContact, true, inverse))
    }

    async fn edit_contact(&self, action: &ContactEditAction) -> Result<Applied, CommandError> {
        let (connection, _permit) = self.connect().await?;
        let contacts = ContactRepository::new(&connection);
        match action {
            ContactEditAction::Ask => Err(CommandError::rejected("Choose someone to edit")),
            ContactEditAction::Edit { person, edit } => {
                let prior = contacts
                    .edit(*person, edit)
                    .await
                    .map_err(contact_failure)?;
                Ok(contacts_applied(
                    UndoKind::EditContact,
                    true,
                    vec![Command::ContactEdit {
                        action: ContactEditAction::Put {
                            person: *person,
                            fields: prior,
                        },
                    }],
                ))
            }
            ContactEditAction::Switch {
                address,
                switch,
                on,
            } => {
                use postio_storage::repository::ContactSettingsRepository;
                let person = contacts
                    .by_address(address.trim())
                    .await
                    .map_err(contact_failure)?
                    .ok_or_else(|| CommandError::rejected("That is not someone in your mail"))?
                    .id;
                let settings = ContactSettingsRepository::new(&connection);
                let mut held = settings.get(person).await.map_err(contact_failure)?;
                let was = switch.is_on(&held);
                switch.set(&mut held, *on);
                settings.put(person, &held).await.map_err(contact_failure)?;
                Ok(contacts_applied(
                    UndoKind::ContactArrival,
                    false,
                    vec![Command::ContactEdit {
                        action: ContactEditAction::Switch {
                            address: address.clone(),
                            switch: *switch,
                            on: was,
                        },
                    }],
                ))
            }
            ContactEditAction::AddSender { address, details } => {
                let person = contacts
                    .by_address(address.trim())
                    .await
                    .map_err(contact_failure)?
                    .ok_or_else(|| CommandError::rejected("That is not someone in your mail"))?
                    .id;
                let prior = contacts
                    .add_sender(person, details)
                    .await
                    .map_err(contact_failure)?;
                Ok(contacts_applied(
                    UndoKind::CreateContact,
                    true,
                    vec![Command::ContactEdit {
                        action: ContactEditAction::RestoreSender { person, prior },
                    }],
                ))
            }
            ContactEditAction::RestoreSender { person, prior } => {
                contacts
                    .restore_sender(*person, prior)
                    .await
                    .map_err(contact_failure)?;
                Ok(contacts_applied(UndoKind::EditContact, true, Vec::new()))
            }
            ContactEditAction::Detail {
                address,
                kind,
                value,
                keep,
            } => {
                let person = contacts
                    .by_address(address.trim())
                    .await
                    .map_err(contact_failure)?
                    .ok_or_else(|| CommandError::rejected("That is not someone in your mail"))?
                    .id;
                let was = contacts
                    .details(person)
                    .await
                    .map_err(contact_failure)?
                    .into_iter()
                    .find(|d| d.kind == *kind && &d.value == value)
                    .map(|d| d.added);
                contacts
                    .set_detail(person, *kind, value, *keep)
                    .await
                    .map_err(contact_failure)?;
                Ok(contacts_applied(
                    UndoKind::EditContact,
                    false,
                    vec![Command::ContactEdit {
                        action: ContactEditAction::Detail {
                            address: address.clone(),
                            kind: *kind,
                            value: value.clone(),
                            keep: was,
                        },
                    }],
                ))
            }
            ContactEditAction::Ignore { address, ignored } => {
                use postio_storage::repository::ContactSettingsRepository;
                let person = contacts
                    .by_address(address.trim())
                    .await
                    .map_err(contact_failure)?
                    .ok_or_else(|| CommandError::rejected("That is not someone in your mail"))?
                    .id;
                let settings = ContactSettingsRepository::new(&connection);
                let mut held = settings.get(person).await.map_err(contact_failure)?;
                let was = std::mem::replace(&mut held.ignored, *ignored);
                settings.put(person, &held).await.map_err(contact_failure)?;
                Ok(contacts_applied(
                    UndoKind::ContactArrival,
                    false,
                    vec![Command::ContactEdit {
                        action: ContactEditAction::Ignore {
                            address: address.clone(),
                            ignored: was,
                        },
                    }],
                ))
            }
            ContactEditAction::Save { person, form } => {
                let saved = contacts
                    .save_form(*person, form)
                    .await
                    .map_err(contact_failure)?;
                let (kind, inverse) = match saved.prior {
                    Some(prior) => (
                        UndoKind::EditContact,
                        Command::ContactEdit {
                            action: ContactEditAction::Save {
                                person: Some(saved.person),
                                form: Box::new(prior),
                            },
                        },
                    ),
                    None => (
                        UndoKind::CreateContact,
                        Command::ContactDelete {
                            person: Some(saved.person),
                            group: None,
                        },
                    ),
                };
                Ok(contacts_applied(kind, true, vec![inverse]))
            }
            ContactEditAction::Put { person, fields } => {
                contacts
                    .put_fields(*person, fields)
                    .await
                    .map_err(contact_failure)?;
                Ok(contacts_applied(UndoKind::EditContact, true, Vec::new()))
            }
        }
    }

    async fn set_arrival(
        &self,
        address: &str,
        arrival: Option<postio_model::ContactArrival>,
    ) -> Result<Applied, CommandError> {
        use postio_storage::repository::ContactSettingsRepository;
        let (connection, _permit) = self.connect().await?;
        let person = ContactRepository::new(&connection)
            .by_address(address.trim())
            .await
            .map_err(contact_failure)?
            .ok_or_else(|| CommandError::rejected("That is not someone in your mail"))?
            .id;
        let settings = ContactSettingsRepository::new(&connection);
        let mut held = settings.get(person).await.map_err(contact_failure)?;
        let prior = std::mem::replace(&mut held.arrival, arrival);
        settings.put(person, &held).await.map_err(contact_failure)?;
        Ok(contacts_applied(
            UndoKind::ContactArrival,
            false,
            vec![Command::ContactSetArrival {
                address: address.to_owned(),
                arrival: prior,
            }],
        ))
    }

    async fn block_sweep(&self, address: &str) -> Result<Vec<Applied>, CommandError> {
        let by_account = {
            let (connection, _permit) = self.connect().await?;
            let contacts = ContactRepository::new(&connection);
            let person = contacts
                .by_address(address.trim())
                .await
                .map_err(contact_failure)?
                .ok_or_else(|| CommandError::rejected("That is not someone in your mail"))?
                .id;
            contacts
                .inbox_mail_from(person)
                .await
                .map_err(store_failure)?
        };
        let mut applied = Vec::new();
        for (account, messages) in by_account {
            let folder = {
                let (mut connection, _permit) = self.connect().await?;
                let transaction = connection.transaction().await.map_err(store_failure)?;
                let folder = postio_storage::actions::blocked_folder(&transaction, account, now())
                    .await
                    .map_err(store_failure)?;
                transaction.commit().await.map_err(store_failure)?;
                folder
            };
            let mut moved = self
                .relocate(
                    &MessageTarget::Messages(messages),
                    Destination::Mailbox(folder),
                    UndoKind::Move,
                )
                .await?;
            for one in &mut moved {
                one.mailboxes_changed = true;
            }
            applied.extend(moved);
        }
        if applied.is_empty() {
            return Err(CommandError::rejected("Nothing from them is in the inbox"));
        }
        Ok(applied)
    }

    async fn delete_contact(&self, person: ContactId) -> Result<Applied, CommandError> {
        let (connection, _permit) = self.connect().await?;
        let was = ContactRepository::new(&connection)
            .delete(person)
            .await
            .map_err(contact_failure)?;
        Ok(contacts_applied(
            UndoKind::DeleteContact,
            true,
            vec![Command::ContactRestore {
                person: Some(person),
                state: Some(was),
            }],
        ))
    }

    async fn restore_contact(
        &self,
        person: ContactId,
        state: ContactState,
    ) -> Result<Applied, CommandError> {
        let (connection, _permit) = self.connect().await?;
        ContactRepository::new(&connection)
            .restore(person, state)
            .await
            .map_err(contact_failure)?;
        Ok(contacts_applied(
            UndoKind::RestoreContact,
            true,
            vec![Command::ContactDelete {
                person: Some(person),
                group: None,
            }],
        ))
    }

    async fn new_group(&self, action: &ContactGroupNewAction) -> Result<Applied, CommandError> {
        let (connection, _permit) = self.connect().await?;
        let groups = ContactGroupRepository::new(&connection);
        let id = match action {
            ContactGroupNewAction::Ask => return Err(CommandError::rejected("Name the group")),
            ContactGroupNewAction::Create { name, members } => {
                let name = name.trim();
                if name.is_empty() {
                    return Err(CommandError::rejected("A group needs a name"));
                }
                let mut group = postio_model::ContactGroup::new(name, Timestamp::now());
                let id = groups.create(&mut group).await.map_err(contact_failure)?;
                groups
                    .add_members(id, members)
                    .await
                    .map_err(store_failure)?;
                id
            }
            ContactGroupNewAction::Restore { group, members } => {
                groups
                    .restore(group, members)
                    .await
                    .map_err(contact_failure)?;
                group.id
            }
        };
        Ok(contacts_applied(
            UndoKind::CreateGroup,
            false,
            vec![Command::ContactDelete {
                person: None,
                group: Some(id),
            }],
        ))
    }

    async fn rename_group(
        &self,
        group: ContactGroupId,
        name: &str,
    ) -> Result<Applied, CommandError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(CommandError::rejected("A group needs a name"));
        }
        let (connection, _permit) = self.connect().await?;
        let groups = ContactGroupRepository::new(&connection);
        let before = groups
            .get(group)
            .await
            .map_err(store_failure)?
            .ok_or_else(|| CommandError::rejected("That group is no longer here"))?;
        groups
            .set_name(group, name)
            .await
            .map_err(contact_failure)?;
        Ok(contacts_applied(
            UndoKind::RenameGroup,
            false,
            vec![Command::ContactGroupRename {
                group: Some(group),
                name: Some(before.name),
            }],
        ))
    }

    async fn delete_group(&self, group: ContactGroupId) -> Result<Applied, CommandError> {
        let (connection, _permit) = self.connect().await?;
        let (group, members) = ContactGroupRepository::new(&connection)
            .remove(group)
            .await
            .map_err(store_failure)?
            .ok_or_else(|| CommandError::rejected("That group is no longer here"))?;
        Ok(contacts_applied(
            UndoKind::DeleteGroup,
            false,
            vec![Command::ContactGroupNew {
                action: ContactGroupNewAction::Restore { group, members },
            }],
        ))
    }

    async fn group_members(
        &self,
        group: ContactGroupId,
        people: &[ContactId],
        add: bool,
    ) -> Result<Applied, CommandError> {
        if people.is_empty() {
            return Err(CommandError::rejected("Choose someone first"));
        }
        let (connection, _permit) = self.connect().await?;
        let groups = ContactGroupRepository::new(&connection);
        let changed = if add {
            groups.add_members(group, people).await
        } else {
            groups.remove_members(group, people).await
        }
        .map_err(store_failure)?;
        let inverse = if add {
            Command::ContactGroupRemove {
                group: Some(group),
                people: changed,
            }
        } else {
            Command::ContactGroupAdd {
                group: Some(group),
                people: changed,
            }
        };
        Ok(contacts_applied(
            UndoKind::GroupMembers,
            false,
            vec![inverse],
        ))
    }

    /// Put a send that stopped back on the queue, through the path the composer uses so the draft
    /// state and `Send` operation commit together.
    async fn retry_send(&self, draft: Option<DraftId>) -> Result<Applied, CommandError> {
        let (connection, _permit) = self.connect().await?;
        let drafts = DraftRepository::new(&connection);
        let mut draft = self.stopped_send(&connection, &drafts, draft).await?;

        // `Editing` belongs to the composer, and `Queued`/`Sending` are on their way: retrying
        // those would duplicate the message (ADR 0021).
        if !matches!(draft.state, DraftState::Failed | DraftState::Unconfirmed) {
            return Err(CommandError::rejected(
                "Only a send that stopped can be sent again",
            ));
        }
        if !draft.has_recipients() {
            return Err(CommandError::rejected("That draft has no recipients"));
        }

        let account = draft.account_id;
        drafts
            .queue_send(&mut draft, now())
            .await
            .map_err(store_failure)?;
        Ok(Applied {
            folder: None,
            rows: None,
            lasts: None,
            surfaced: false,
            account,
            kind: UndoKind::RetriedSend,
            mailboxes_changed: true,
            contacts_changed: None,
            count: 1,
            messages: Vec::new(),
            removed: Vec::new(),
            arrived: None,
            reloaded: drafts_folder(&connection, account).await?,
            changed: Vec::new(),
            // The way back is `CancelSend`, a command a person can reach.
            inverse: Vec::new(),
        })
    }

    /// Take a queued send back off the queue, leaving the draft editable. Refused once the drainer
    /// has it: ADR 0021's exactly-once never cancels a submission that may have reached the server.
    async fn cancel_send(&self, draft: Option<DraftId>) -> Result<Applied, CommandError> {
        use postio_storage::repository::CancelSendOutcome;

        let (mut connection, _permit) = self.connect().await?;
        let draft = {
            let drafts = DraftRepository::new(&connection);
            self.stopped_send(&connection, &drafts, draft).await?
        };
        let account = draft.account_id;

        // One transaction: an answer to an invitation is withdrawn with its send or not at all, or
        // the due timer would finalise an answer nothing sent.
        let transaction = connection.transaction().await.map_err(store_failure)?;
        match DraftRepository::new(&transaction)
            .cancel_send(draft.id, now())
            .await
            .map_err(store_failure)?
        {
            CancelSendOutcome::Cancelled => {
                let changed = self.withdraw_answer(&transaction, &draft).await?;
                let reloaded = drafts_folder(&transaction, account).await?;
                transaction.commit().await.map_err(store_failure)?;
                Ok(Applied {
                    folder: None,
                    rows: None,
                    lasts: None,
                    surfaced: false,
                    account,
                    kind: UndoKind::CancelledSend,
                    mailboxes_changed: true,
                    contacts_changed: None,
                    count: 1,
                    messages: Vec::new(),
                    removed: Vec::new(),
                    arrived: None,
                    reloaded,
                    changed,
                    inverse: Vec::new(),
                })
            }
            CancelSendOutcome::NotQueued => Err(CommandError::rejected(
                "That message is not waiting to be sent",
            )),
            // Not a failure of ours: the message may already have arrived, and claiming otherwise
            // breaks exactly-once.
            CancelSendOutcome::AlreadyInFlight => Err(CommandError::rejected(
                "That message is already being sent, so it is too late to stop it",
            )),
        }
    }

    /// The draft `RetrySend` and `CancelSend` act on: the one named, or the one behind the row in
    /// view.
    async fn stopped_send(
        &self,
        connection: &Checkout,
        drafts: &DraftRepository<'_>,
        draft: Option<DraftId>,
    ) -> Result<postio_model::Draft, CommandError> {
        match draft {
            Some(id) => drafts
                .get(id)
                .await
                .map_err(store_failure)?
                .ok_or_else(|| CommandError::rejected("That draft is no longer here")),
            None => {
                let rows = match self.aim(connection, &MessageTarget::Selection).await? {
                    Aim::Rows(rows) => rows,
                    Aim::Bulk { .. } => {
                        return Err(CommandError::rejected("Pick the message this is about"));
                    }
                };
                drafts
                    .by_message(rows[0].id)
                    .await
                    .map_err(store_failure)?
                    .ok_or_else(|| CommandError::rejected("That row is not a message being sent"))
            }
        }
    }

    async fn mark_sent(&self, draft: Option<DraftId>) -> Result<Applied, CommandError> {
        let (connection, _permit) = self.connect().await?;
        let drafts = DraftRepository::new(&connection);

        let draft = match draft {
            Some(id) => drafts
                .get(id)
                .await
                .map_err(store_failure)?
                .ok_or_else(|| CommandError::rejected("That draft is no longer here"))?,
            None => {
                let rows = match self.aim(&connection, &MessageTarget::Selection).await? {
                    Aim::Rows(rows) => rows,
                    Aim::Bulk { .. } => {
                        return Err(CommandError::rejected("Pick the message this is about"));
                    }
                };
                drafts
                    .by_message(rows[0].id)
                    .await
                    .map_err(store_failure)?
                    .ok_or_else(|| {
                        CommandError::rejected("That row is not a draft Postio is unsure about")
                    })?
            }
        };

        // Only `Unconfirmed`: saying "it arrived" about a draft still edited or already sent would
        // lose the draft, since `Sent` stops it being offered for editing.
        if draft.state != DraftState::Unconfirmed {
            return Err(CommandError::rejected(
                "Only a send Postio could not confirm can be marked as sent",
            ));
        }

        drafts
            .set_state(draft.id, DraftState::Sent)
            .await
            .map_err(store_failure)?;
        Ok(Applied {
            folder: None,
            rows: None,
            lasts: None,
            surfaced: false,
            account: draft.account_id,
            kind: UndoKind::MarkedSent,
            count: 1,
            messages: Vec::new(),
            removed: Vec::new(),
            arrived: None,
            reloaded: drafts_folder(&connection, draft.account_id).await?,
            changed: Vec::new(),
            // No inverse: every `Command` needs a `CommandId` with a registry entry and key
            // binding, and this settles a claim about the world rather than changing it. A wrong
            // answer is corrected by sending again.
            mailboxes_changed: false,
            contacts_changed: None,
            inverse: Vec::new(),
        })
    }

    /// A connection to write a verb through, plus the right to write ahead of bulk background work
    /// (#425).
    ///
    /// SQLite's `busy_timeout` is a retry loop with no fairness: during a first sync an archive
    /// keystroke lost repeatedly to back-to-back backfill commits. The permit puts a person's write
    /// in front. See `postio_storage::WriteGate`.
    /// The gate is not re-entrant and the connection must be taken before the permit, or a
    /// permit-holder can wait on the pool for a connection a permit-waiter holds; so the pair is
    /// scoped to one call.
    async fn connect(&self) -> Result<(Checkout, WritePermit), CommandError> {
        let connection = self.database.connect().await.map_err(store_failure)?;
        let permit = self
            .database
            .write_gate()
            .acquire(WritePriority::Interactive)
            .await;
        Ok((connection, permit))
    }

    async fn stack(&self) -> std::sync::MutexGuard<'_, UndoStack> {
        // A panicking handler must not cost the application its history.
        self.undo
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// `account`'s Drafts folder, the one list a draft's send verb moves its row within (Drafts and the
/// Outbox are both over it). Empty when the account has none yet.
async fn drafts_folder(
    connection: &postio_storage::Connection,
    account: AccountId,
) -> Result<Vec<MailboxId>, CommandError> {
    Ok(MailboxRepository::new(connection)
        .by_role(account, postio_model::mailbox::MailboxRole::Drafts)
        .await
        .map_err(store_failure)?
        .map(|mailbox| mailbox.id)
        .into_iter()
        .collect())
}

async fn mailbox_for(
    connection: &Checkout,
    account: AccountId,
    to: Destination,
) -> Result<MailboxId, CommandError> {
    match to {
        Destination::Mailbox(id) => Ok(id),
        Destination::Role(role) => MailboxRepository::new(connection)
            .by_role(account, role)
            .await
            .map_err(store_failure)?
            .map(|mailbox| mailbox.id)
            .ok_or_else(|| {
                // Not every server has one; inventing a folder is not this command's decision.
                CommandError::rejected(format!(
                    "This account has no {} folder",
                    role.as_str().to_lowercase()
                ))
            }),
    }
}

async fn focus_exceptions(
    connection: &Checkout,
    except: &[MessageId],
) -> Result<(Vec<MessageId>, Vec<ThreadId>), CommandError> {
    let messages = MessageRepository::new(connection);
    let mut lone = Vec::new();
    let mut threads = Vec::new();
    for id in except {
        match messages.get(*id).await.map_err(store_failure)? {
            Some(Message {
                thread_id: Some(thread),
                ..
            }) => threads.push(thread),
            _ => lone.push(*id),
        }
    }
    if threads.is_empty() {
        return Ok((lone, threads));
    }
    let threads = ThreadRepository::new(connection)
        .with_folded_copies(&threads)
        .await
        .map_err(store_failure)?;
    Ok((lone, threads))
}

async fn thread_messages(
    connection: &Checkout,
    thread: ThreadId,
) -> Result<Vec<MessageId>, CommandError> {
    let rows = ThreadRepository::new(connection)
        .messages(thread, ThreadOrder::Oldest)
        .await
        .map_err(store_failure)?;
    if rows.is_empty() {
        return Err(CommandError::rejected("That thread is empty"));
    }
    Ok(rows.into_iter().map(|row| row.id).collect())
}

async fn kind_for(flag: &Flag, wanted: bool) -> UndoKind {
    match (flag, wanted) {
        (Flag::Seen, true) => UndoKind::MarkRead,
        (Flag::Seen, false) => UndoKind::MarkUnread,
        (_, true) => UndoKind::Flag,
        (_, false) => UndoKind::Unflag,
    }
}

/// A change to the address book, as a unit undo can hold. Recorded as a bulk unit of one so two in
/// a burst never coalesce: joins depend on one another and replaying both inverses together would
/// reorder them.
fn contacts_applied(kind: UndoKind, names_changed: bool, inverse: Vec<Command>) -> Applied {
    Applied {
        folder: None,
        kind,
        account: AccountId::UNASSIGNED,
        messages: Vec::new(),
        count: 1,
        removed: Vec::new(),
        arrived: None,
        reloaded: Vec::new(),
        changed: Vec::new(),
        mailboxes_changed: false,
        contacts_changed: Some(names_changed),
        inverse,
        lasts: None,
        rows: None,
        surfaced: false,
    }
}

fn contact_failure(error: postio_storage::Error) -> CommandError {
    match error {
        postio_storage::Error::AddressOwned { .. } => {
            CommandError::rejected("That address belongs to someone else")
        }
        postio_storage::Error::NotFound { .. } => {
            CommandError::rejected("That contact is no longer here")
        }
        postio_storage::Error::ForbiddenTransition { reason, .. } => CommandError::rejected(reason),
        other => store_failure(other),
    }
}

/// A store that would not take the write. The detail goes to stderr, where it carries SQL rather
/// than anyone's mail.
fn store_failure(error: impl Into<postio_storage::Error>) -> CommandError {
    let error: postio_storage::Error = error.into();
    if error.is_busy() {
        // Another writer committed first; `Actions::run` retries (#1594).
        tracing::debug!(%error, "the local store was busy; the verb will run again");
        return CommandError::failed(STORE_BUSY);
    }
    tracing::error!(%error, "the local store refused a write: {error}");
    CommandError::failed("Could not save that change")
}

const BUSY_RETRIES: u64 = 5;

const STORE_BUSY: &str = "Postio was busy saving something else — try that again";

async fn account_of(connection: &Checkout, mailbox: MailboxId) -> Result<AccountId, CommandError> {
    Ok(MailboxRepository::new(connection)
        .get(mailbox)
        .await
        .map_err(store_failure)?
        .ok_or_else(|| CommandError::rejected("That folder is no longer here"))?
        .account_id)
}

fn lands_in(operation: &Operation, folder: MailboxId) -> bool {
    match operation {
        Operation::Move { to, .. } => *to == folder,
        Operation::Delete { trash, .. } => *trash == folder,
        Operation::Append { mailbox, .. } | Operation::SaveDraft { mailbox } => *mailbox == folder,
        _ => false,
    }
}

fn folder_changed(account: AccountId, kind: UndoKind, inverse: Vec<Command>) -> Applied {
    Applied {
        folder: None,
        rows: None,
        lasts: None,
        surfaced: false,
        account,
        kind,
        count: 1,
        messages: Vec::new(),
        removed: Vec::new(),
        arrived: None,
        reloaded: Vec::new(),
        changed: Vec::new(),
        mailboxes_changed: true,
        contacts_changed: None,
        inverse,
    }
}

/// Register every verb this module answers on `builder`, which is taken so other modules' verbs
/// (`Refresh`) can join the same bus.
pub fn wire(builder: DispatcherBuilder, actions: Actions) -> DispatcherBuilder {
    builder.on_each(WIRED.iter().copied(), move |invocation| {
        let actions = actions.clone();
        // Awaited, not spawned: app state and the undo stack see a total order. Anything slow
        // belongs on a spawned task with its own events.
        async move { actions.run(&invocation.command, &invocation.events()).await }
    })
}

/// Withdraw every queue operation still pending for `message`; left in the queue they would reach a
/// server, and an undo at `confirmed` must stop the forward removal.
async fn withdraw_pending(
    queue: &OperationQueueRepository<'_>,
    message: Option<MessageId>,
) -> Result<(), CommandError> {
    let Some(message) = message else {
        return Ok(());
    };
    while let Some(operation) = queue
        .pending_for(postio_model::OperationTarget::Message(message))
        .await
        .map_err(store_failure)?
    {
        queue.delete(operation.id).await.map_err(store_failure)?;
    }
    Ok(())
}

/// Undo a saga nothing has left the machine for: pure bookkeeping.
async fn cancel_one(
    messages: &MessageRepository<'_>,
    queue: &OperationQueueRepository<'_>,
    sagas: &postio_storage::repository::CrossAccountMoveRepository<'_>,
    saga: &postio_storage::repository::CrossAccountMove,
) -> Result<(), CommandError> {
    // Queue rows first, so a crash cannot leave an operation pointing at a deleted row.
    withdraw_pending(queue, saga.source_message).await?;
    withdraw_pending(queue, saga.target_message).await?;
    if let Some(copy) = saga.target_message {
        messages.delete(&[copy]).await.map_err(store_failure)?;
    }
    if let Some(source) = saga.source_message {
        messages
            .set_deleted_locally(&[source], false)
            .await
            .map_err(store_failure)?;
    }
    sagas
        .transition(saga.id, postio_storage::repository::MovePhase::Aborted)
        .await
        .map_err(store_failure)?;
    Ok(())
}

/// Start the inverse of a saga whose copy is proven: the same machine with source and target
/// exchanged (ADR 0026, #531).
///
/// The original hidden row is restored rather than a new one created; phase 1 is idempotent by
/// Message-ID, so a source copy still on the server is found, not duplicated.
async fn invert_one(
    messages: &MessageRepository<'_>,
    queue: &OperationQueueRepository<'_>,
    sagas: &postio_storage::repository::CrossAccountMoveRepository<'_>,
    saga: &postio_storage::repository::CrossAccountMove,
    at: Timestamp,
) -> Result<(), CommandError> {
    let (Some(copy), Some(original)) = (saga.target_message, saga.source_message) else {
        // A saga that lost either end cannot be inverted; left alone rather than guessed at.
        return Ok(());
    };
    let (Some(from_account), Some(from_mailbox)) = (saga.target_account, saga.target_mailbox)
    else {
        return Ok(());
    };
    let (Some(to_account), Some(to_mailbox)) = (saga.source_account, saga.source_mailbox) else {
        return Ok(());
    };

    let row = messages
        .get(copy)
        .await
        .map_err(store_failure)?
        .ok_or_else(|| CommandError::rejected("That message is no longer in the store"))?;

    let inverse = sagas
        .create(&postio_storage::repository::NewCrossAccountMove {
            source_message: copy,
            source_account: from_account,
            source_mailbox: from_mailbox,
            target_account: to_account,
            target_mailbox: to_mailbox,
            target_message: Some(original),
            raw_blob_id: row
                .raw_blob_id
                .as_ref()
                .map(|blob| blob.as_str().to_owned()),
            rfc_message_id: row.rfc_message_id.as_ref().map(|id| id.as_str().to_owned()),
        })
        .await
        .map_err(store_failure)?;

    queue
        .enqueue(
            to_account,
            postio_model::OperationTarget::Message(original),
            &Operation::CrossAccountCopy { saga: inverse },
            at,
        )
        .await
        .map_err(store_failure)?;
    // Enqueue while the copy still carries the identity phase 2 wrote, which `source_remote_id`
    // snapshots (#289).
    queue
        .enqueue(
            from_account,
            postio_model::OperationTarget::Message(copy),
            &Operation::CrossAccountRemove { saga: inverse },
            at,
        )
        .await
        .map_err(store_failure)?;

    messages
        .set_deleted_locally(&[original], false)
        .await
        .map_err(store_failure)?;
    messages
        .set_deleted_locally(&[copy], true)
        .await
        .map_err(store_failure)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_decision_is_an_authenticity_change_and_a_flag_is_not() {
        for kind in [
            UndoKind::AcceptKey,
            UndoKind::UnacceptKey,
            UndoKind::ForgetKey,
            UndoKind::RestoreKey,
        ] {
            assert!(Applied::changes_authenticity(kind), "{kind:?}");
        }
        assert!(!Applied::changes_authenticity(UndoKind::Flag));
    }
}
