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
mod contacts;
mod focus;
mod folders;
mod keys;
mod mail;
mod send;
mod undo;
use contacts::{contact_failure, contacts_applied};
pub use focus::invitation_of;
use folders::account_of;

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
    CommandId::DismissOrder,
    CommandId::DismissBill,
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
                let mut entry = UndoEntry::bulk(changed.kind, 1, changed.inverse);
                if let Command::SaveEvent {
                    event: None,
                    fields: Some(fields),
                    ..
                } = command
                {
                    entry = entry.naming(fields.title.clone());
                }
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
            Command::DismissBill { message, dismissed } => {
                vec![self.dismiss_bill(*message, *dismissed).await?]
            }
            Command::DismissOrder { order, dismissed } => {
                vec![self.dismiss_order(*order, *dismissed).await?]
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
            Command::NoteEvent {
                event,
                note,
                reminders,
            } => self.note_event(event, note, reminders).await?,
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
                let ids = threads_messages(connection, &threads).await?;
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

const THREAD_MESSAGES_CHUNK: usize = 500;

async fn threads_messages(
    connection: &Checkout,
    threads: &[ThreadId],
) -> Result<Vec<MessageId>, CommandError> {
    use postio_storage::sql::{self, RowExt as _};
    use std::collections::HashMap;

    if threads.is_empty() {
        return Ok(Vec::new());
    }
    let mut by_thread: HashMap<ThreadId, Vec<MessageId>> = HashMap::with_capacity(threads.len());
    for chunk in threads.chunks(THREAD_MESSAGES_CHUNK) {
        let placeholders = std::iter::repeat_n("?", chunk.len())
            .collect::<Vec<_>>()
            .join(", ");
        // Matches `ThreadRepository::explain_messages` (visible, non-draft, oldest first).
        let query = format!(
            "SELECT thread_id, id FROM messages
              WHERE thread_id IN ({placeholders})
                AND deleted_locally = 0
                AND (snoozed_until IS NULL OR snoozed_until <= (strftime('%s','now') * 1000))
                AND draft = 0
              ORDER BY received_at ASC, id ASC"
        );
        let mut statement = sql::statement(connection, &query)
            .await
            .map_err(store_failure)?;
        let rows = sql::mapped(
            &mut statement,
            chunk.iter().map(|id| id.get()).collect::<Vec<_>>(),
            |row| Ok((ThreadId::new(row.col(0)?), MessageId::new(row.col(1)?))),
        )
        .await
        .map_err(store_failure)?;
        for (thread, message) in rows {
            by_thread.entry(thread).or_default().push(message);
        }
    }

    let mut ids = Vec::new();
    for thread in threads {
        let Some(members) = by_thread.get(thread).filter(|members| !members.is_empty()) else {
            return Err(CommandError::rejected("That thread is empty"));
        };
        ids.extend_from_slice(members);
    }
    Ok(ids)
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

    #[tokio::test]
    async fn threads_messages_batches_multiple_threads_in_one_query() {
        let store = postio_storage::test_support::memory().await;
        let connection = store.connect().await.expect("connection");
        let (account, inbox) = postio_storage::test_support::account_with_inbox(&connection).await;
        let messages = MessageRepository::new(&connection);
        connection
            .execute(
                "INSERT INTO threads (id, account_id) VALUES (10, ?1), (20, ?1), (30, ?1)",
                [account.id.get()],
            )
            .await
            .expect("threads");

        let mut expected = Vec::new();
        for (thread_id, base) in [(10i64, 100i64), (20, 200)] {
            for offset in 0..3i64 {
                let mut msg = Message::new(
                    account.id,
                    inbox,
                    Timestamp::from_second(base + offset).unwrap(),
                );
                let id = messages.create(&mut msg).await.expect("create");
                messages
                    .set_thread(id, Some(ThreadId::new(thread_id)))
                    .await
                    .expect("set thread");
                expected.push(id);
            }
        }
        let mut draft = Message::new(account.id, inbox, Timestamp::from_second(300).unwrap());
        draft.flags.insert(Flag::Draft);
        let draft_id = messages.create(&mut draft).await.expect("draft");
        messages
            .set_thread(draft_id, Some(ThreadId::new(10)))
            .await
            .expect("set draft thread");

        let mut got = None;
        let counts = postio_storage::test_support::counting::counted_async(async || {
            got = Some(
                threads_messages(&connection, &[ThreadId::new(10), ThreadId::new(20)])
                    .await
                    .expect("batched"),
            );
        })
        .await;
        assert_eq!(counts.statements, 1, "one batched query for both threads");
        assert_eq!(got.expect("ids"), expected);

        let err = threads_messages(&connection, &[ThreadId::new(10), ThreadId::new(30)])
            .await
            .expect_err("empty thread rejected");
        assert!(matches!(err, CommandError::Rejected(_)));
    }
}
