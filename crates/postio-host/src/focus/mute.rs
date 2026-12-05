//! A muted thread's new replies are archived on arrival, first, before any Focus rule or snooze
//! end. Not a Filtered decision: mute is the person's instruction.
//! Exempt: a message addressed to the person alone (one of their addresses the only `To`, no `Cc`)
//! arrives as usual.
//! Cost: one statement per batch when it holds any inbox mail, none otherwise.

use postio_model::{AccountId, EmailAddress, MailboxId, MailboxRole, MessageId, ThreadId};
use postio_storage::Connection;
use postio_storage::actions::{self, Relocation};
use postio_storage::repository::{
    IdentityRepository, MailboxRepository, MessageRepository, ThreadRepository,
};
use postio_sync::{FiledMessage, SyncError};
use std::collections::{BTreeMap, BTreeSet};

/// A failure leaves the person's mail in the inbox: logged by count, and the batch goes on.
pub(crate) async fn archive_muted<'a>(
    transaction: &Connection,
    filed: &[FiledMessage<'a>],
) -> Result<Vec<FiledMessage<'a>>, SyncError> {
    match try_archive(transaction, filed).await {
        Ok(rest) => Ok(rest),
        Err(error) => {
            tracing::warn!(%error, "muted replies could not be archived: {error}");
            Ok(filed.to_vec())
        }
    }
}

async fn try_archive<'a>(
    transaction: &Connection,
    filed: &[FiledMessage<'a>],
) -> Result<Vec<FiledMessage<'a>>, postio_storage::Error> {
    let mut threads: Vec<ThreadId> = filed
        .iter()
        .filter(|message| message.role == MailboxRole::Inbox)
        .filter_map(|message| message.thread)
        .collect();
    if threads.is_empty() {
        return Ok(filed.to_vec());
    }
    threads.sort_unstable();
    threads.dedup();
    let repository = ThreadRepository::new(transaction);
    let muted = repository.muted(&threads).await?;
    if muted.is_empty() {
        return Ok(filed.to_vec());
    }

    let own: BTreeSet<String> = IdentityRepository::new(transaction)
        .own_addresses()
        .await?
        .iter()
        .map(EmailAddress::normalized)
        .collect();
    let mut candidates = Vec::new();
    let mut rest = Vec::with_capacity(filed.len());
    for message in filed {
        let thread = message.thread.filter(|thread| muted.contains_key(thread));
        let (Some(thread), MailboxRole::Inbox) = (thread, message.role) else {
            rest.push(*message);
            continue;
        };
        if addressed_to_you_alone(message.message, &own) {
            rest.push(*message);
            continue;
        }
        candidates.push((message, thread));
    }
    // One batch read of the body-check state before anything moves.
    let states = MessageRepository::new(transaction)
        .validation_filing_states(
            &candidates
                .iter()
                .map(|(message, _)| message.message.id)
                .collect::<Vec<_>>(),
        )
        .await?;
    let mut archives: BTreeMap<AccountId, Option<MailboxId>> = BTreeMap::new();
    let mut leaving: BTreeMap<(AccountId, MailboxId), BTreeMap<MailboxId, Vec<MessageId>>> =
        BTreeMap::new();
    let mut counted: BTreeMap<ThreadId, u32> = BTreeMap::new();
    let mut deferred = Vec::new();
    for (message, thread) in candidates {
        let account = message.message.account_id;
        let archive = match archives.get(&account) {
            Some(archive) => *archive,
            None => {
                let archive = MailboxRepository::new(transaction)
                    .by_role(account, MailboxRole::Archive)
                    .await?
                    .map(|mailbox| mailbox.id);
                archives.insert(account, archive);
                archive
            }
        };
        let Some(archive) = archive.filter(|archive| *archive != message.message.mailbox_id) else {
            rest.push(*message);
            continue;
        };
        let state = states.get(&message.message.id);
        if state.is_some_and(|state| state.validation_code.is_some()) {
            rest.push(*message);
            continue;
        }
        if !state.is_some_and(|state| state.checked_at.is_some()) {
            deferred.push(message.message.id);
            rest.push(*message);
            continue;
        }
        leaving
            .entry((account, archive))
            .or_default()
            .entry(message.message.mailbox_id)
            .or_default()
            .push(message.message.id);
        *counted.entry(thread).or_insert(0) += 1;
    }
    let now = jiff::Timestamp::now();
    let messages = MessageRepository::new(transaction);
    for id in deferred {
        messages.set_auto_filing_pending(id, true).await?;
    }
    for ((account, archive), by_source) in &leaving {
        actions::relocate(
            transaction,
            *account,
            by_source,
            *archive,
            Relocation::Move,
            now,
        )
        .await?;
    }
    for (thread, replies) in &counted {
        repository.note_muted_replies(*thread, *replies).await?;
    }
    tracing::debug!(
        archived = counted.values().sum::<u32>(),
        threads = counted.len(),
        "replies in muted threads were archived"
    );
    Ok(rest)
}

/// Resume: a deferred muted reply whose body check found no code is archived now. A code leaves it
/// in the inbox. Pending clears exactly once per row.
pub(crate) async fn resume_deferred_muted<'a>(
    transaction: &Connection,
    filed: &[FiledMessage<'a>],
) -> Result<Vec<FiledMessage<'a>>, SyncError> {
    let mut threads: Vec<ThreadId> = filed
        .iter()
        .filter(|message| message.role == MailboxRole::Inbox)
        .filter_map(|message| message.thread)
        .collect();
    if threads.is_empty() {
        return Ok(filed.to_vec());
    }
    threads.sort_unstable();
    threads.dedup();
    let repository = ThreadRepository::new(transaction);
    let muted = repository.muted(&threads).await?;
    if muted.is_empty() {
        return Ok(filed.to_vec());
    }
    let messages = MessageRepository::new(transaction);
    let states = messages
        .validation_filing_states(
            &filed
                .iter()
                .map(|message| message.message.id)
                .collect::<Vec<_>>(),
        )
        .await?;
    let mut archives: BTreeMap<AccountId, Option<MailboxId>> = BTreeMap::new();
    let mut leaving: BTreeMap<(AccountId, MailboxId), BTreeMap<MailboxId, Vec<MessageId>>> =
        BTreeMap::new();
    let mut counted: BTreeMap<ThreadId, u32> = BTreeMap::new();
    let mut rest = Vec::with_capacity(filed.len());
    let mut settle = Vec::new();
    for message in filed {
        let Some(state) = states.get(&message.message.id) else {
            rest.push(*message);
            continue;
        };
        if !state.auto_filing_pending || state.checked_at.is_none() {
            rest.push(*message);
            continue;
        }
        settle.push(message.message.id);
        let thread = message.thread.filter(|thread| muted.contains_key(thread));
        let (Some(thread), MailboxRole::Inbox) = (thread, message.role) else {
            rest.push(*message);
            continue;
        };
        if state.validation_code.is_some() || !state.in_inbox {
            rest.push(*message);
            continue;
        }
        let account = message.message.account_id;
        let archive = match archives.get(&account) {
            Some(archive) => *archive,
            None => {
                let archive = MailboxRepository::new(transaction)
                    .by_role(account, MailboxRole::Archive)
                    .await?
                    .map(|mailbox| mailbox.id);
                archives.insert(account, archive);
                archive
            }
        };
        let Some(archive) = archive.filter(|archive| *archive != state.mailbox_id) else {
            rest.push(*message);
            continue;
        };
        leaving
            .entry((account, archive))
            .or_default()
            .entry(state.mailbox_id)
            .or_default()
            .push(message.message.id);
        *counted.entry(thread).or_insert(0) += 1;
    }
    let now = jiff::Timestamp::now();
    for ((account, archive), by_source) in &leaving {
        actions::relocate(
            transaction,
            *account,
            by_source,
            *archive,
            Relocation::Move,
            now,
        )
        .await?;
    }
    for (thread, replies) in &counted {
        repository.note_muted_replies(*thread, *replies).await?;
    }
    for id in settle {
        messages.set_auto_filing_pending(id, false).await?;
    }
    Ok(rest)
}

fn addressed_to_you_alone(message: &postio_model::Message, own: &BTreeSet<String>) -> bool {
    message.cc.is_empty() && message.to.len() == 1 && own.contains(&message.to[0].normalized())
}

#[cfg(test)]
mod tests {
    use postio_model::{Flag, Message, RfcMessageId};
    use postio_storage::repository::{
        FilterDecisionRepository, MessageRepository, OperationQueueRepository, ThreadingRepository,
    };
    use postio_storage::test_support::{self, counting};
    use postio_sync::{FilingEffects, FilingPass};
    use std::sync::{Arc, Mutex};

    use super::super::reply_wakes::ReplyWakes;
    use super::*;

    #[derive(Debug, Default)]
    struct Seen(Mutex<Vec<MessageId>>);

    #[async_trait::async_trait]
    impl FilingPass for Seen {
        async fn file(
            &self,
            _transaction: &Connection,
            filed: &[FiledMessage<'_>],
        ) -> Result<FilingEffects, SyncError> {
            self.0
                .lock()
                .expect("never poisoned")
                .extend(filed.iter().map(|message| message.message.id));
            Ok(FilingEffects::default())
        }
    }

    fn at(minutes: i64) -> jiff::Timestamp {
        jiff::Timestamp::from_second(1_800_000_000 + minutes * 60).expect("a time")
    }

    struct Scene {
        _database: postio_storage::Store,
        connection: postio_storage::Checkout,
        account: AccountId,
        inbox: MailboxId,
        archive: Option<MailboxId>,
        thread: ThreadId,
        seen: Arc<Seen>,
        pass: Arc<dyn FilingPass>,
    }

    async fn a_muted_thread(with_archive: bool) -> Scene {
        let database = test_support::memory().await;
        let connection = database.connect().await.expect("checkout");
        let (account, inbox) = test_support::account_with_inbox(&connection).await;
        let archive = if with_archive {
            Some(
                test_support::mailbox(&connection, &account, "Archive")
                    .await
                    .id,
            )
        } else {
            None
        };
        let seen = Arc::new(Seen::default());
        let mut scene = Scene {
            _database: database,
            connection,
            account: account.id,
            inbox,
            archive,
            thread: ThreadId::new(0),
            pass: ReplyWakes::wrapping(seen.clone()),
            seen,
        };
        let (_, thread) = scene.arrival("m1", &[], &["ada@example.com"], &[], 1).await;
        scene.thread = thread;
        ThreadRepository::new(&scene.connection)
            .mute(thread)
            .await
            .expect("mute");
        scene
    }

    impl Scene {
        async fn arrival(
            &self,
            rfc: &str,
            references: &[&str],
            to: &[&str],
            cc: &[&str],
            minutes: i64,
        ) -> (Message, ThreadId) {
            let mut message = Message::new(self.account, self.inbox, at(minutes));
            message.rfc_message_id = Some(RfcMessageId::new(format!("<{rfc}@example.com>")));
            message.references = references
                .iter()
                .map(|id| RfcMessageId::new(format!("<{id}@example.com>")))
                .collect();
            message.in_reply_to = message.references.last().cloned();
            message.subject = Some(if rfc.starts_with('x') {
                "Re: Something else".to_owned()
            } else {
                "Re: Harbor API".to_owned()
            });
            message.flags = [Flag::Seen].into_iter().collect();
            message.to = to
                .iter()
                .map(|address| EmailAddress::new(None::<String>, *address))
                .collect();
            message.cc = cc
                .iter()
                .map(|address| EmailAddress::new(None::<String>, *address))
                .collect();
            MessageRepository::new(&self.connection)
                .create(&mut message)
                .await
                .expect("a message");
            let thread = ThreadingRepository::new(&self.connection, self.account)
                .thread(&message)
                .await
                .expect("threaded")
                .thread_id;
            (message, thread)
        }

        /// Ordinary production timing: the body check landed, found no code, then the reply is
        /// filed. The gate's own tests call `files_unchecked`.
        async fn files(&self, message: &Message, thread: ThreadId, role: MailboxRole) {
            MessageRepository::new(&self.connection)
                .set_validation_code(message.id, None, jiff::Timestamp::now())
                .await
                .expect("checked");
            self.files_unchecked(message, thread, role).await;
        }

        async fn files_unchecked(&self, message: &Message, thread: ThreadId, role: MailboxRole) {
            let filed = [FiledMessage {
                message,
                thread: Some(thread),
                role,
            }];
            self.pass
                .file(&self.connection, &filed)
                .await
                .expect("filed");
        }

        async fn mailbox_of(&self, message: &Message) -> MailboxId {
            MessageRepository::new(&self.connection)
                .get(message.id)
                .await
                .expect("a read")
                .expect("still stored")
                .mailbox_id
        }

        async fn replies_since(&self) -> Option<u32> {
            ThreadRepository::new(&self.connection)
                .muted(&[self.thread])
                .await
                .expect("a read")
                .get(&self.thread)
                .copied()
        }

        async fn user_moved(&self, message: &Message) -> bool {
            postio_storage::sql::one(
                &self.connection,
                "SELECT validation_user_moved FROM messages WHERE id = ?1",
                [message.id.get()],
                |row| postio_storage::sql::RowExt::col::<i64>(row, 0),
            )
            .await
            .expect("the marker")
                != 0
        }

        fn handed_on(&self, message: &Message) -> bool {
            self.seen
                .0
                .lock()
                .expect("never poisoned")
                .contains(&message.id)
        }
    }

    #[tokio::test]
    async fn a_reply_in_a_muted_thread_is_archived_counted_and_judged_by_nothing_else() {
        let scene = a_muted_thread(true).await;
        let (reply, thread) = scene
            .arrival(
                "m2",
                &["m1"],
                &["ada@example.com", "ben@example.com"],
                &[],
                2,
            )
            .await;
        assert_eq!(thread, scene.thread, "the fixture joins the muted thread");

        scene.files(&reply, thread, MailboxRole::Inbox).await;

        let archive = scene.archive.expect("an archive");
        assert_eq!(scene.mailbox_of(&reply).await, archive, "out of the inbox");
        assert_eq!(scene.replies_since().await, Some(1));
        let queued = OperationQueueRepository::new(&scene.connection)
            .pending(scene.account, jiff::Timestamp::now())
            .await
            .expect("a read");
        assert!(
            queued.iter().any(|row| matches!(
                row.operation,
                postio_model::Operation::Move { from, to } if from == scene.inbox && to == archive
            )),
            "the server is told, as for any archive: {queued:?}"
        );
        assert!(
            FilterDecisionRepository::new(&scene.connection)
                .get(reply.id)
                .await
                .expect("a read")
                .is_none(),
            "mute is the person's word, not a Filtered decision"
        );
        assert!(!scene.handed_on(&reply), "no other filing rule runs on it");
        let stored = MessageRepository::new(&scene.connection)
            .get(reply.id)
            .await
            .expect("a read")
            .expect("stored");
        assert!(!stored.sync.deleted_locally);
    }

    #[tokio::test]
    async fn a_demo_or_test_filing_what_it_stored_takes_the_same_path() {
        let scene = a_muted_thread(true).await;
        let (reply, thread) = scene
            .arrival(
                "m2",
                &["m1"],
                &["ada@example.com", "ben@example.com"],
                &[],
                2,
            )
            .await;

        MessageRepository::new(&scene.connection)
            .set_validation_code(reply.id, None, jiff::Timestamp::now())
            .await
            .expect("checked");
        crate::FocusSetup::default()
            .file_stored(&scene._database, reply.id, thread)
            .await
            .expect("filed");

        assert_eq!(
            scene.mailbox_of(&reply).await,
            scene.archive.expect("an archive"),
            "a muted thread's reply is archived"
        );
        assert_eq!(scene.replies_since().await, Some(1));
    }

    #[tokio::test]
    async fn an_unchecked_muted_reply_waits_in_the_inbox_and_resumes_into_the_archive() {
        let scene = a_muted_thread(true).await;
        let (reply, thread) = scene
            .arrival(
                "m2",
                &["m1"],
                &["ada@example.com", "ben@example.com"],
                &[],
                2,
            )
            .await;

        scene
            .files_unchecked(&reply, thread, MailboxRole::Inbox)
            .await;

        assert_eq!(
            scene.mailbox_of(&reply).await,
            scene.inbox,
            "an unchecked body is not archived"
        );
        assert_eq!(scene.replies_since().await, Some(0), "not counted yet");
        let pending = MessageRepository::new(&scene.connection)
            .validation_filing_states(&[reply.id])
            .await
            .expect("a read");
        assert!(
            pending[&reply.id].auto_filing_pending,
            "the deferral is recorded for the resume pass"
        );

        MessageRepository::new(&scene.connection)
            .set_validation_code(reply.id, None, jiff::Timestamp::now())
            .await
            .expect("checked");
        let filed = [FiledMessage {
            message: &reply,
            thread: Some(thread),
            role: MailboxRole::Inbox,
        }];
        scene
            .pass
            .resume_deferred(&scene.connection, &filed)
            .await
            .expect("resumed");

        assert_eq!(
            scene.mailbox_of(&reply).await,
            scene.archive.expect("an archive"),
            "the checked non-code reply is archived"
        );
        assert_eq!(scene.replies_since().await, Some(1), "counted once");
        let state = MessageRepository::new(&scene.connection)
            .validation_filing_states(&[reply.id])
            .await
            .expect("a read");
        assert!(!state[&reply.id].auto_filing_pending, "pending cleared");
        assert!(
            !scene.user_moved(&reply).await,
            "a muted resume is automatic, not the person moving the reply"
        );
    }

    #[tokio::test]
    async fn a_muted_reply_with_a_code_stays_in_the_inbox() {
        let scene = a_muted_thread(true).await;
        let (reply, thread) = scene
            .arrival(
                "m2",
                &["m1"],
                &["ada@example.com", "ben@example.com"],
                &[],
                2,
            )
            .await;
        MessageRepository::new(&scene.connection)
            .set_validation_code(reply.id, Some("483920"), jiff::Timestamp::now())
            .await
            .expect("checked");

        scene
            .files_unchecked(&reply, thread, MailboxRole::Inbox)
            .await;

        assert_eq!(
            scene.mailbox_of(&reply).await,
            scene.inbox,
            "a code reply is never archived as muted"
        );
        assert_eq!(scene.replies_since().await, Some(0), "not counted");
        assert!(
            scene.handed_on(&reply),
            "the automatic filing pass sees it and may defer nothing"
        );
        let state = MessageRepository::new(&scene.connection)
            .validation_filing_states(&[reply.id])
            .await
            .expect("a read");
        assert!(
            !state[&reply.id].auto_filing_pending,
            "no mute deferral for a code"
        );
        assert!(
            !scene.user_moved(&reply).await,
            "leaving a code in the inbox is not a user move"
        );
    }

    #[tokio::test]
    async fn a_reply_addressed_to_you_alone_arrives_in_the_inbox_and_the_thread_stays_muted() {
        let scene = a_muted_thread(true).await;
        let (reply, thread) = scene
            .arrival("m2", &["m1"], &["Test@Example.com"], &[], 2)
            .await;

        scene.files(&reply, thread, MailboxRole::Inbox).await;

        assert_eq!(
            scene.mailbox_of(&reply).await,
            scene.inbox,
            "in the inbox as usual"
        );
        assert!(scene.handed_on(&reply), "filed as any arrival is");
        assert_eq!(
            scene.replies_since().await,
            Some(0),
            "still muted, nothing counted"
        );
    }

    #[tokio::test]
    async fn a_cc_or_a_second_recipient_takes_the_exemption_away() {
        for (to, cc) in [
            (vec!["test@example.com", "ben@example.com"], vec![]),
            (vec!["test@example.com"], vec!["ben@example.com"]),
            (vec!["ben@example.com"], vec!["test@example.com"]),
            (vec![], vec![]),
        ] {
            let scene = a_muted_thread(true).await;
            let (reply, thread) = scene.arrival("m2", &["m1"], &to, &cc, 2).await;

            scene.files(&reply, thread, MailboxRole::Inbox).await;

            assert_eq!(
                scene.mailbox_of(&reply).await,
                scene.archive.expect("an archive"),
                "to {to:?}, cc {cc:?}: archived"
            );
            assert_eq!(scene.replies_since().await, Some(1), "to {to:?}, cc {cc:?}");
        }
    }

    #[tokio::test]
    async fn a_thread_that_is_not_muted_and_mail_not_received_are_left_alone() {
        let scene = a_muted_thread(true).await;
        ThreadRepository::new(&scene.connection)
            .unmute(scene.thread)
            .await
            .expect("unmute");
        let (reply, thread) = scene
            .arrival("m2", &["m1"], &["ben@example.com"], &[], 2)
            .await;
        scene.files(&reply, thread, MailboxRole::Inbox).await;
        assert_eq!(scene.mailbox_of(&reply).await, scene.inbox, "not muted");
        assert!(scene.handed_on(&reply));

        ThreadRepository::new(&scene.connection)
            .mute(scene.thread)
            .await
            .expect("mute");
        let (sent, thread) = scene
            .arrival("m3", &["m2"], &["ben@example.com"], &[], 3)
            .await;
        scene.files(&sent, thread, MailboxRole::Sent).await;
        assert_eq!(scene.mailbox_of(&sent).await, scene.inbox, "untouched");
        assert!(scene.handed_on(&sent));
        assert_eq!(scene.replies_since().await, Some(0));
    }

    #[tokio::test]
    async fn an_account_with_no_archive_keeps_the_reply_in_the_inbox() {
        let scene = a_muted_thread(false).await;
        let (reply, thread) = scene
            .arrival("m2", &["m1"], &["ben@example.com"], &[], 2)
            .await;

        scene.files(&reply, thread, MailboxRole::Inbox).await;

        assert_eq!(
            scene.mailbox_of(&reply).await,
            scene.inbox,
            "nowhere to put it"
        );
        assert!(scene.handed_on(&reply));
        assert_eq!(scene.replies_since().await, Some(0), "and nothing counted");
    }

    #[tokio::test]
    async fn the_mute_check_is_one_statement_for_the_batch_and_none_for_sent_mail() {
        let scene = a_muted_thread(true).await;
        let (one, thread) = scene
            .arrival("m2", &["m1"], &["ben@example.com"], &[], 2)
            .await;
        let (two, _) = scene
            .arrival("m3", &["m1"], &["ben@example.com"], &[], 3)
            .await;
        let (stranger, other) = scene.arrival("x1", &[], &["ben@example.com"], &[], 4).await;
        let messages = MessageRepository::new(&scene.connection);
        for id in [one.id, two.id, stranger.id] {
            messages
                .set_validation_code(id, None, jiff::Timestamp::now())
                .await
                .expect("checked");
        }
        let batch = [
            FiledMessage {
                message: &one,
                thread: Some(thread),
                role: MailboxRole::Inbox,
            },
            FiledMessage {
                message: &two,
                thread: Some(thread),
                role: MailboxRole::Inbox,
            },
            FiledMessage {
                message: &stranger,
                thread: Some(other),
                role: MailboxRole::Inbox,
            },
        ];

        let counts = counting::counted_async(|| async {
            scene
                .pass
                .file(&scene.connection, &batch)
                .await
                .expect("filed");
        })
        .await;

        // One mute lookup, the own addresses, one body-check batch read and Archive once each,
        // and the `replies_since` key; the moves and the count are writes, which `counting` does
        // not see.
        assert_eq!(scene.replies_since().await, Some(2), "both counted");
        assert_eq!(counts.statements, 5, "{counts:?}");

        let sent = [FiledMessage {
            message: &stranger,
            thread: Some(other),
            role: MailboxRole::Sent,
        }];
        let none = counting::counted_async(|| async {
            scene
                .pass
                .file(&scene.connection, &sent)
                .await
                .expect("filed");
        })
        .await;
        assert_eq!((none.statements, none.rows), (0, 0), "{none:?}");
    }
}
