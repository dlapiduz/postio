use std::sync::Arc;

use postio_account::backend::{AppendMessage, MailBackend, MockBackend, MockMailbox, MockMessage};
use postio_account::cancel::CancelToken;
use postio_classify::{Facts, Layer, Outcome, Reason, ReasonKind};
use postio_model::{
    Account, EmailAddress, Identity, Mailbox, MailboxRole, MessageId, Operation, UidValidity,
};
use postio_storage::repository::{
    CorrespondentRepository, FilterDecisionRepository, FilterLayer, FilterReason,
    IdentityRepository, MessageRepository, OperationQueueRepository,
};
use postio_storage::test_support::{self, counting};
use postio_storage::{Checkout, Connection};
use postio_sync::{
    Classifier, Drainer, FiledMessage, FilingEffects, FilingPass, FocusFiling, Outcome as Pass,
    SyncError, resync_mailbox_filing, sync_mailbox,
};

const INBOX: &str = "INBOX";
const VALIDITY: u32 = 1_707_000_000;

#[derive(Debug)]
struct FilesStrangers;

impl Classifier for FilesStrangers {
    fn at_filing(&self, filed: &FiledMessage<'_>, facts: &dyn Facts) -> Outcome {
        let senders = &filed.message.from;
        let guarded = senders.is_empty()
            || senders.iter().any(|sender| facts.never_filter(sender))
            || senders.iter().any(|sender| facts.own_domain(sender))
            || senders.iter().any(|sender| facts.wrote_to(sender))
            || filed.thread.is_none_or(|thread| facts.took_part(thread));
        if guarded || filed.role != MailboxRole::Inbox {
            return Outcome::default();
        }
        Outcome {
            filter: Some(Reason {
                kind: ReasonKind::Notification,
                source: None,
                layer: Layer::Header,
                waits_until: None,
            }),
            ..Outcome::default()
        }
    }
}

fn pass() -> FocusFiling {
    FocusFiling::with_classifier(Arc::new(FilesStrangers))
}

fn mail(n: u32, from: &str, extra: &str) -> Vec<u8> {
    format!(
        "From: {from}\r\n\
         To: Test User <test@example.com>\r\n\
         Message-ID: <arrival-{n}@example.com>\r\n\
         {extra}Subject: Arrival {n}\r\n\r\nBody {n}.\r\n"
    )
    .into_bytes()
}

struct World {
    backend: MockBackend,
    _database: postio_storage::Store,
    connection: Checkout,
    account: Account,
    inbox: Mailbox,
    archive: Option<Mailbox>,
    sent: Mailbox,
}

async fn world(with_archive: bool) -> World {
    let mut server = MockBackend::builder().mailbox(
        MockMailbox::new(INBOX)
            .uid_validity(UidValidity::new(VALIDITY))
            .message(MockMessage::new(mail(0, "Old <old@example.org>", ""))),
    );
    if with_archive {
        server =
            server.mailbox(MockMailbox::new("Archive").uid_validity(UidValidity::new(VALIDITY)));
    }
    let backend = server.build();
    backend.connect().await.expect("connect");
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let account = test_support::account(&connection).await;
    let inbox = test_support::mailbox(&connection, &account, INBOX).await;
    let archive = if with_archive {
        Some(test_support::mailbox(&connection, &account, "Archive").await)
    } else {
        None
    };
    let sent = test_support::mailbox(&connection, &account, "Sent").await;
    assert_eq!(
        sent.role,
        MailboxRole::Sent,
        "the fixture needs a Sent folder"
    );
    if let Some(archive) = &archive {
        assert_eq!(archive.role, MailboxRole::Archive);
    }
    sync_mailbox(&connection, &backend, &inbox, &CancelToken::new(), |_| {})
        .await
        .expect("the first sync");
    World {
        backend,
        _database: database,
        connection,
        account,
        inbox,
        archive,
        sent,
    }
}

impl World {
    async fn deliver(&self, raw: Vec<u8>) {
        self.backend
            .append(INBOX, &AppendMessage::new(raw))
            .await
            .expect("deliver");
    }

    async fn pass(&self, filing: &dyn FilingPass) -> Vec<MessageId> {
        let outcome = resync_mailbox_filing(
            &self.connection,
            &self.backend,
            &self.inbox,
            Some(filing),
            &CancelToken::new(),
            |_| {},
        )
        .await
        .expect("an incremental pass");
        let Pass::Incremental { arrived, .. } = outcome else {
            panic!("expected an incremental pass, got {outcome:?}");
        };
        arrived
    }

    async fn checked_and_resumed(&self, filing: &dyn FilingPass) {
        let messages = MessageRepository::new(&self.connection);
        let now = jiff::Timestamp::now();
        let pending: Vec<MessageId> = postio_storage::sql::all(
            &self.connection,
            "SELECT id FROM messages WHERE auto_filing_pending = 1 ORDER BY id LIMIT 500",
            (),
            |row| {
                use postio_storage::sql::RowExt as _;
                Ok(MessageId::new(row.col(0)?))
            },
        )
        .await
        .expect("pending");
        for id in pending {
            messages
                .set_validation_code(id, None, now)
                .await
                .expect("checked");
        }
        self.resumed(filing).await;
    }

    async fn resumed(&self, filing: &dyn FilingPass) {
        let messages = MessageRepository::new(&self.connection);
        let mailboxes = postio_storage::repository::MailboxRepository::new(&self.connection);
        let mut rows = Vec::new();
        let mut roles = Vec::new();
        for id in messages
            .pending_validation_filings(500)
            .await
            .expect("pending")
        {
            let row = messages.get(id).await.expect("read").expect("message");
            let role = mailboxes
                .get(row.mailbox_id)
                .await
                .expect("read")
                .expect("mailbox")
                .role;
            roles.push(role);
            rows.push(row);
        }
        let filed: Vec<FiledMessage<'_>> = rows
            .iter()
            .zip(&roles)
            .map(|(row, role)| FiledMessage {
                message: row,
                thread: row.thread_id,
                role: *role,
            })
            .collect();
        filing
            .resume_deferred(&self.connection, &filed)
            .await
            .expect("resumed");
    }

    async fn pending_filing(&self, subject: &str) -> bool {
        let (id, _) = self.id_of(subject).await;
        MessageRepository::new(&self.connection)
            .validation_filing_states(&[id])
            .await
            .expect("read")
            .get(&id)
            .is_some_and(|state| state.auto_filing_pending)
    }

    async fn checked(&self, subject: &str, code: Option<&str>) {
        let (id, _) = self.id_of(subject).await;
        MessageRepository::new(&self.connection)
            .set_validation_code(id, code, jiff::Timestamp::now())
            .await
            .expect("checked");
    }

    async fn where_is(&self, subject: &str) -> (Mailbox, Option<(FilterReason, FilterLayer)>) {
        let id: i64 = postio_storage::sql::first(
            &self.connection,
            "SELECT id FROM messages WHERE subject = ?1",
            [subject],
            |row| postio_storage::sql::RowExt::col(row, 0),
        )
        .await
        .expect("a read")
        .unwrap_or_else(|| panic!("no message `{subject}`"));
        let message = MessageRepository::new(&self.connection)
            .get(MessageId::new(id))
            .await
            .expect("a read")
            .expect("the message");
        let mailbox = postio_storage::repository::MailboxRepository::new(&self.connection)
            .get(message.mailbox_id)
            .await
            .expect("a read")
            .expect("its mailbox");
        let decision = FilterDecisionRepository::new(&self.connection)
            .get(message.id)
            .await
            .expect("a read")
            .map(|decision| (decision.reason, decision.layer));
        (mailbox, decision)
    }

    async fn id_of(&self, subject: &str) -> (MessageId, ()) {
        let id: i64 = postio_storage::sql::first(
            &self.connection,
            "SELECT id FROM messages WHERE subject = ?1",
            [subject],
            |row| postio_storage::sql::RowExt::col(row, 0),
        )
        .await
        .expect("a read")
        .unwrap_or_else(|| panic!("no message `{subject}`"));
        (MessageId::new(id), ())
    }

    async fn sent_to(&self, to: &str, message_id: &str) {
        let raw = format!(
            "From: Test User <test@example.com>\r\nTo: {to}\r\n\
             Message-ID: {message_id}\r\nSubject: From me\r\n\r\nHello.\r\n"
        );
        let mut copy = postio_model::mime::parse(raw.as_bytes()).into_message(
            self.account.id,
            self.sent.id,
            jiff::Timestamp::now(),
        );
        let id = MessageRepository::new(&self.connection)
            .create(&mut copy)
            .await
            .expect("the sent copy");
        postio_storage::repository::ThreadingRepository::new(&self.connection, self.account.id)
            .thread(&copy)
            .await
            .expect("threaded");
        CorrespondentRepository::new(&self.connection)
            .record_sent(self.account.id, &[id])
            .await
            .expect("counted");
    }
}

#[tokio::test]
async fn a_filtered_arrival_is_archived_with_its_reason_and_the_move_queued() {
    let world = world(true).await;
    world
        .deliver(mail(1, "Forge <notifications@forge.example>", ""))
        .await;

    let arrived = world.pass(&pass()).await;

    assert_eq!(arrived.len(), 1);
    let (mailbox, decision) = world.where_is("Arrival 1").await;
    assert_eq!(mailbox.id, world.inbox.id, "it waits for its body check");
    assert_eq!(decision, None);
    assert!(world.pending_filing("Arrival 1").await, "deferred");

    world.checked_and_resumed(&pass()).await;

    let archive = world.archive.as_ref().expect("an archive");
    let (mailbox, decision) = world.where_is("Arrival 1").await;
    assert_eq!(mailbox.id, archive.id, "it left the inbox for the archive");
    assert_eq!(
        decision,
        Some((FilterReason::Notification, FilterLayer::Header)),
        "with its reason and its layer"
    );
    assert!(!world.pending_filing("Arrival 1").await, "settled");
    let queued = OperationQueueRepository::new(&world.connection)
        .pending(world.account.id, jiff::Timestamp::now())
        .await
        .expect("a read");
    let operations: Vec<Operation> = queued.into_iter().map(|queued| queued.operation).collect();
    assert_eq!(
        operations,
        vec![
            Operation::SetFlags {
                flags: [FilterReason::Notification.keyword()].into_iter().collect()
            },
            Operation::Move {
                from: world.inbox.id,
                to: archive.id
            },
        ],
        "the reason, then the move, for the server"
    );
}

#[tokio::test]
async fn a_filtered_arrival_can_be_asked_for_once_its_move_has_drained() {
    let world = world(true).await;
    world
        .deliver(mail(1, "Forge <notifications@forge.example>", ""))
        .await;
    world.pass(&pass()).await;
    world.checked_and_resumed(&pass()).await;
    let (id, _) = world.id_of("Arrival 1").await;

    let report = Drainer::new(&world.backend)
        .drain(&world.connection, world.account.id, jiff::Timestamp::now())
        .await
        .expect("drain");
    assert_eq!(
        report.applied, 2,
        "the reason and the move reached the server: {report:?}"
    );
    let mailboxes = postio_storage::repository::MailboxRepository::new(&world.connection);
    for mailbox in &report.needs_resync {
        let mailbox = mailboxes.get(*mailbox).await.unwrap().expect("a folder");
        sync_mailbox(
            &world.connection,
            &world.backend,
            &mailbox,
            &CancelToken::new(),
            |_| {},
        )
        .await
        .expect("resync");
    }

    let mut backfill =
        postio_sync::backfill::Backfill::new(postio_sync::backfill::BackfillPolicy::default());
    let asked = postio_sync::backfill::request_body(&world.connection, &mut backfill, id)
        .await
        .expect("request_body");
    assert!(
        asked,
        "a filtered message the server holds is asked for when opened"
    );
}

#[tokio::test]
async fn an_account_with_no_archive_folder_keeps_its_mail_in_the_inbox() {
    let world = world(false).await;
    world
        .deliver(mail(1, "Forge <notifications@forge.example>", ""))
        .await;

    world.pass(&pass()).await;

    let (mailbox, decision) = world.where_is("Arrival 1").await;
    assert_eq!(mailbox.id, world.inbox.id);
    assert_eq!(decision, None);
}

#[tokio::test]
async fn each_guard_the_store_answers_keeps_mail_in_the_inbox() {
    let world = world(true).await;
    world
        .sent_to("Grace <grace@example.net>", "<to-grace@example.com>")
        .await;
    world
        .sent_to("Team <team@example.org>", "<mine@example.com>")
        .await;
    let mut work = Identity::new(
        world.account.id,
        EmailAddress::new(Some("Test User"), "test@firm.example"),
    );
    IdentityRepository::new(&world.connection)
        .create(&mut work)
        .await
        .expect("an identity");

    world
        .deliver(mail(1, "Grace <grace@example.net>", ""))
        .await;
    world
        .deliver(mail(
            2,
            "Oren <oren@example.org>",
            "In-Reply-To: <mine@example.com>\r\nReferences: <mine@example.com>\r\n",
        ))
        .await;
    world
        .deliver(mail(3, "Colleague <colleague@firm.example>", ""))
        .await;
    world
        .deliver(mail(4, "Forge <notifications@forge.example>", ""))
        .await;

    let arrived = world.pass(&pass()).await;
    assert_eq!(arrived.len(), 4);

    for (subject, guard) in [
        ("Arrival 1", "the user wrote to the sender"),
        ("Arrival 2", "the user took part in the conversation"),
        ("Arrival 3", "the sender is at the user's own domain"),
    ] {
        let (mailbox, decision) = world.where_is(subject).await;
        assert_eq!(mailbox.id, world.inbox.id, "{guard}: it left the inbox");
        assert_eq!(decision, None, "{guard}: it has a decision");
    }
    world.checked_and_resumed(&pass()).await;
    let (mailbox, _) = world.where_is("Arrival 4").await;
    assert_eq!(
        Some(mailbox.id),
        world.archive.as_ref().map(|archive| archive.id),
        "and the stranger's notification, which no guard covers, is filed"
    );
}

#[tokio::test]
async fn an_unchecked_arrival_is_not_automatically_filed_until_its_body_check() {
    let world = world(true).await;
    world
        .deliver(mail(1, "Forge <notifications@forge.example>", ""))
        .await;

    world.pass(&pass()).await;

    let (mailbox, decision) = world.where_is("Arrival 1").await;
    assert_eq!(mailbox.id, world.inbox.id, "left in the inbox");
    assert_eq!(decision, None, "no decision yet");
    assert!(world.pending_filing("Arrival 1").await, "deferred");

    world.resumed(&pass()).await;
    let (mailbox, _) = world.where_is("Arrival 1").await;
    assert_eq!(
        mailbox.id, world.inbox.id,
        "still waiting: the body is unchecked"
    );
    assert!(world.pending_filing("Arrival 1").await, "still deferred");

    world.checked("Arrival 1", None).await;
    world.resumed(&pass()).await;
    let (mailbox, decision) = world.where_is("Arrival 1").await;
    assert_eq!(
        Some(mailbox.id),
        world.archive.as_ref().map(|archive| archive.id),
        "the checked non-code files"
    );
    assert_eq!(
        decision,
        Some((FilterReason::Notification, FilterLayer::Header))
    );
    assert!(!world.pending_filing("Arrival 1").await, "settled");
}

#[tokio::test]
async fn a_detected_code_is_never_automatically_filed_and_settles_the_deferral() {
    let world = world(true).await;
    world
        .deliver(mail(1, "Forge <notifications@forge.example>", ""))
        .await;
    world.pass(&pass()).await;
    world.checked("Arrival 1", Some("483920")).await;

    world.resumed(&pass()).await;

    let (mailbox, decision) = world.where_is("Arrival 1").await;
    assert_eq!(mailbox.id, world.inbox.id, "the code stays in the inbox");
    assert_eq!(decision, None, "no automatic decision is recorded");
    assert!(!world.pending_filing("Arrival 1").await, "settled");

    let filing = pass();
    let (mailbox, _) = world.where_is("Arrival 1").await;
    let row = MessageRepository::new(&world.connection)
        .get(world.id_of("Arrival 1").await.0)
        .await
        .expect("read")
        .expect("message");
    let filed = [FiledMessage {
        message: &row,
        thread: row.thread_id,
        role: MailboxRole::Inbox,
    }];
    filing
        .file_away(&world.connection, &filed)
        .await
        .expect("sweep");
    let (swept, decision) = world.where_is("Arrival 1").await;
    assert_eq!(swept.id, mailbox.id, "a sweep leaves a code alone too");
    assert_eq!(decision, None);
}

#[tokio::test]
async fn a_sweep_does_not_move_a_code_but_still_moves_ordinary_mail() {
    let world = world(true).await;
    world
        .deliver(mail(
            1,
            "Forge <notifications@forge.example>",
            "Auto-Submitted: auto-generated\r\n",
        ))
        .await;
    world
        .deliver(mail(
            2,
            "Build <builds@forge.example>",
            "Auto-Submitted: auto-generated\r\n",
        ))
        .await;
    world.pass(&pass()).await;
    world.checked("Arrival 1", Some("483920")).await;
    world.checked("Arrival 2", None).await;

    let mut rows = Vec::new();
    for subject in ["Arrival 1", "Arrival 2"] {
        let (id, _) = world.id_of(subject).await;
        rows.push(
            MessageRepository::new(&world.connection)
                .get(id)
                .await
                .expect("a read")
                .expect("the message"),
        );
    }
    let filed: Vec<FiledMessage<'_>> = rows
        .iter()
        .map(|row| FiledMessage {
            message: row,
            thread: row.thread_id,
            role: MailboxRole::Inbox,
        })
        .collect();
    let effects = pass()
        .file_away(&world.connection, &filed)
        .await
        .expect("a sweep");

    assert_eq!(
        effects.filtered,
        vec![world.id_of("Arrival 2").await.0],
        "only ordinary mail moves"
    );
    let (mailbox, decision) = world.where_is("Arrival 1").await;
    assert_eq!(mailbox.id, world.inbox.id, "the code stays");
    assert_eq!(decision, None);
    let (mailbox, _) = world.where_is("Arrival 2").await;
    assert_eq!(mailbox.id, world.archive.as_ref().expect("archive").id);
}

#[tokio::test]
async fn an_explicit_digest_rule_applies_even_with_a_code() {
    let world = world(true).await;
    world
        .deliver(mail(1, "Ledger <news@ledger.example>", ""))
        .await;
    let config = postio_config::Config::from_toml_str(
        "[[focus.digests]]
name = \"Ledger\"
match = [\"from:news@ledger.example\"]
cadence = \"daily\"
at = \"09:00\"
",
    )
    .expect("a config");
    let filing = FocusFiling::from_config(&config.focus);
    world.pass(&filing).await;
    world.checked("Arrival 1", Some("483920")).await;

    world.resumed(&filing).await;

    let (mailbox, decision) = world.where_is("Arrival 1").await;
    assert_eq!(mailbox.id, world.inbox.id, "held for the digest");
    assert_eq!(decision, None, "a held message is not filed");
    assert!(!world.pending_filing("Arrival 1").await, "settled");
    let held: Option<String> = postio_storage::sql::first(
        &world.connection,
        "SELECT rule FROM digest_holds WHERE message_id = ?1",
        [world.id_of("Arrival 1").await.0.get()],
        |row| postio_storage::sql::RowExt::col(row, 0),
    )
    .await
    .expect("a read");
    assert_eq!(held.as_deref(), Some("Ledger"));
}

#[tokio::test]
async fn an_unchecked_sweep_candidate_stays_put_without_being_deferred() {
    let world = world(true).await;
    world
        .deliver(mail(1, "Forge <notifications@forge.example>", ""))
        .await;
    world
        .pass(&FocusFiling::with_classifier(Arc::new(FilesNothing)))
        .await;
    let row = MessageRepository::new(&world.connection)
        .get(world.id_of("Arrival 1").await.0)
        .await
        .expect("read")
        .expect("message");
    let filed = [FiledMessage {
        message: &row,
        thread: row.thread_id,
        role: MailboxRole::Inbox,
    }];

    let moving = pass()
        .would_file_away(&world.connection, &filed)
        .await
        .expect("preview");
    assert!(moving.is_empty(), "an unchecked body is not swept either");
    pass()
        .file_away(&world.connection, &filed)
        .await
        .expect("sweep");
    assert!(
        !world.pending_filing("Arrival 1").await,
        "a sweep does not mark anything pending"
    );
    let (mailbox, decision) = world.where_is("Arrival 1").await;
    assert_eq!(mailbox.id, world.inbox.id);
    assert_eq!(decision, None);
}

#[tokio::test]
async fn an_explicit_contact_rule_does_not_wait_for_the_body_check() {
    let world = world(true).await;
    world
        .deliver(mail(1, "Stranger <stranger@elsewhere.example>", ""))
        .await;
    let focus =
        postio_config::FocusConfig::default().with_contacts(&[postio_config::ContactRule {
            contact: 1,
            name: "Stranger".to_owned(),
            addresses: vec!["stranger@elsewhere.example".to_owned()],
            settings: postio_model::ContactSettings {
                arrival: Some(postio_model::ContactArrival::Filtered),
                ..postio_model::ContactSettings::default()
            },
        }]);
    let filing = pass().configured(&focus);

    world.pass(&filing).await;

    let (mailbox, decision) = world.where_is("Arrival 1").await;
    assert_eq!(
        Some(mailbox.id),
        world.archive.as_ref().map(|archive| archive.id),
        "the person's own rule files it at once"
    );
    assert_eq!(
        decision,
        Some((FilterReason::Chosen, FilterLayer::Contact)),
        "with the contact's reason"
    );
    assert!(
        !world.pending_filing("Arrival 1").await,
        "an explicit rule never defers"
    );
}

#[tokio::test]
async fn a_deferred_rule_that_no_longer_fires_settles_without_moving() {
    let world = world(true).await;
    world
        .deliver(mail(1, "Forge <notifications@forge.example>", ""))
        .await;
    world.pass(&pass()).await;
    world.checked("Arrival 1", None).await;

    let filing = FocusFiling::with_classifier(Arc::new(FilesNothing));
    world.resumed(&filing).await;

    let (mailbox, decision) = world.where_is("Arrival 1").await;
    assert_eq!(mailbox.id, world.inbox.id, "the rule no longer fires");
    assert_eq!(decision, None);
    assert!(!world.pending_filing("Arrival 1").await, "settled");
}

#[tokio::test]
async fn a_deferred_arrival_with_no_archive_settles_in_the_inbox() {
    let world = world(false).await;
    world
        .deliver(mail(1, "Forge <notifications@forge.example>", ""))
        .await;
    world.pass(&pass()).await;
    world.checked("Arrival 1", None).await;

    world.resumed(&pass()).await;

    let (mailbox, decision) = world.where_is("Arrival 1").await;
    assert_eq!(mailbox.id, world.inbox.id);
    assert_eq!(decision, None, "no automatic decision without an Archive");
    assert!(!world.pending_filing("Arrival 1").await, "settled");
}

#[tokio::test]
async fn a_deferred_arrival_that_left_the_inbox_settles_without_moving() {
    let world = world(true).await;
    world
        .deliver(mail(1, "Forge <notifications@forge.example>", ""))
        .await;
    world.pass(&pass()).await;
    world.checked("Arrival 1", None).await;
    let archive = world.archive.as_ref().expect("an archive");
    let (id, _) = world.id_of("Arrival 1").await;
    MessageRepository::new(&world.connection)
        .move_to(&[id], archive.id)
        .await
        .expect("the person moved it");

    world.resumed(&pass()).await;

    let (mailbox, decision) = world.where_is("Arrival 1").await;
    assert_eq!(mailbox.id, archive.id, "the person's move is not undone");
    assert_eq!(decision, None);
    assert!(!world.pending_filing("Arrival 1").await, "settled");
}

#[derive(Debug)]
struct Counted {
    inner: FocusFiling,
    counts: std::sync::Mutex<Vec<(usize, counting::Counts)>>,
}

#[async_trait::async_trait]
impl FilingPass for Counted {
    async fn file(
        &self,
        transaction: &Connection,
        filed: &[FiledMessage<'_>],
    ) -> Result<FilingEffects, SyncError> {
        counting::reset();
        let effects = self.inner.file(transaction, filed).await;
        self.counts
            .lock()
            .expect("not poisoned")
            .push((filed.len(), counting::here()));
        effects
    }
}

#[tokio::test]
async fn the_pass_reads_at_most_four_statements_per_arrival_and_scans_no_mail() {
    let world = world(true).await;
    for n in 1..=6 {
        world
            .deliver(mail(n, &format!("Forge <notify-{n}@forge.example>"), ""))
            .await;
    }
    let counted = Counted {
        inner: pass(),
        counts: std::sync::Mutex::default(),
    };

    let arrived = world.pass(&counted).await;
    assert_eq!(arrived.len(), 6);
    world.checked_and_resumed(&pass()).await;
    let (_, decision) = world.where_is("Arrival 6").await;
    assert!(decision.is_some(), "the fixture files every arrival");

    let counts = counted.counts.lock().expect("not poisoned").clone();
    assert!(!counts.is_empty(), "the pass was called");
    println!("statements per call (arrivals, counts): {counts:?}");
    for (messages, cost) in &counts {
        assert!(
            cost.statements <= 4 * messages + 1,
            "{} statements for {messages} arrivals",
            cost.statements
        );
    }

    let reads = FocusFiling::reads();
    assert!(!reads.is_empty());
    for sql in reads {
        let plan = test_support::plan(&world.connection, &sql).await;
        assert!(!plan.is_empty(), "{sql}: no plan");
        let scanned: Vec<&str> = plan
            .lines()
            .filter(|step| step.trim_start().starts_with("SCAN"))
            .collect();
        assert!(
            scanned
                .iter()
                .all(|step| step.contains("accounts") || step.contains("identities")),
            "{sql}\n{plan}"
        );
    }
}

fn configured(toml: &str) -> FocusFiling {
    let config = postio_config::Config::from_toml_str(toml).expect("a config");
    pass().configured(&config.focus)
}

#[tokio::test]
async fn with_filtering_off_nothing_new_is_filed_away() {
    let world = world(true).await;
    world
        .deliver(mail(1, "Forge <notifications@forge.example>", ""))
        .await;

    world
        .pass(&configured("[focus]\nfiltering = false\n"))
        .await;

    let (mailbox, decision) = world.where_is("Arrival 1").await;
    assert_eq!(mailbox.id, world.inbox.id, "it stayed in the inbox");
    assert_eq!(decision, None);
}

#[tokio::test]
async fn a_sender_the_user_never_filters_is_not_filtered() {
    let world = world(true).await;
    world
        .deliver(mail(1, "Forge <notifications@forge.example>", ""))
        .await;
    world
        .deliver(mail(2, "Weekly <digest@lists.example.net>", ""))
        .await;
    world
        .deliver(mail(3, "Stranger <alerts@elsewhere.example>", ""))
        .await;

    world
        .pass(&configured(
            "[focus.filter]\nnever = [\"Notifications@Forge.example\", \"@lists.example.net\"]\n",
        ))
        .await;

    for subject in ["Arrival 1", "Arrival 2"] {
        let (mailbox, decision) = world.where_is(subject).await;
        assert_eq!(mailbox.id, world.inbox.id, "{subject} left the inbox");
        assert_eq!(decision, None, "{subject}");
    }
    world.checked_and_resumed(&pass()).await;
    let (_, decision) = world.where_is("Arrival 3").await;
    assert!(decision.is_some(), "and a sender nobody pinned is filed");
}

async fn conversation_of(world: &World, n: u32) -> (MessageId, postio_model::ThreadId) {
    let id: i64 = postio_storage::sql::first(
        &world.connection,
        "SELECT id FROM messages WHERE rfc_message_id = ?1",
        [format!("<arrival-{n}@example.com>")],
        |row| postio_storage::sql::RowExt::col(row, 0),
    )
    .await
    .expect("a read")
    .expect("the message");
    let message = MessageRepository::new(&world.connection)
        .get(MessageId::new(id))
        .await
        .expect("a read")
        .expect("the message");
    (message.id, message.thread_id.expect("threaded"))
}

fn reply(n: u32, to: u32, from: &str) -> Vec<u8> {
    mail(
        n,
        from,
        &format!(
            "In-Reply-To: <arrival-{to}@example.com>\r\nReferences: <arrival-{to}@example.com>\r\n"
        ),
    )
}

async fn waiting_on_the_old_message(world: &World) -> postio_model::ThreadId {
    let (anchor, thread) = conversation_of(world, 0).await;
    postio_storage::repository::ReminderRepository::new(&world.connection)
        .set(
            thread,
            anchor,
            jiff::Timestamp::now() + jiff::SignedDuration::from_hours(24),
            jiff::Timestamp::now(),
        )
        .await
        .expect("a reminder");
    thread
}

async fn reminder_states(world: &World, thread: postio_model::ThreadId) -> Vec<(bool, bool, bool)> {
    postio_storage::sql::all(
        &world.connection,
        "SELECT cancelled_at IS NOT NULL, fired_at IS NOT NULL, settled_at IS NOT NULL
           FROM reminders WHERE thread_id = ?1 ORDER BY id",
        [thread.get()],
        |row| {
            use postio_storage::sql::RowExt as _;
            Ok((row.col(0)?, row.col(1)?, row.col(2)?))
        },
    )
    .await
    .expect("a read")
}

#[tokio::test]
async fn a_reply_from_somebody_else_cancels_the_reminder_waiting_on_it() {
    let world = world(true).await;
    let thread = waiting_on_the_old_message(&world).await;
    world.deliver(reply(1, 0, "Old <old@example.org>")).await;

    let arrived = world.pass(&FocusFiling::default()).await;
    assert_eq!(arrived.len(), 1);
    assert_eq!(
        conversation_of(&world, 1).await.1,
        thread,
        "the reply joined it"
    );
    assert_eq!(
        reminder_states(&world, thread).await,
        vec![(true, false, false)],
        "cancelled, before it fired"
    );
}

#[tokio::test]
async fn the_person_s_own_follow_up_leaves_the_reminder_waiting() {
    let world = world(true).await;
    let thread = waiting_on_the_old_message(&world).await;
    world
        .deliver(reply(1, 0, "Test User <test@example.com>"))
        .await;

    world.pass(&FocusFiling::default()).await;
    assert_eq!(
        reminder_states(&world, thread).await,
        vec![(false, false, false)],
        "still waiting"
    );
}

#[tokio::test]
async fn a_reply_to_a_surfaced_reminder_settles_it() {
    let world = world(true).await;
    let thread = waiting_on_the_old_message(&world).await;
    let reminders = postio_storage::repository::ReminderRepository::new(&world.connection);
    let standing = reminders
        .standing(thread)
        .await
        .expect("a read")
        .expect("the reminder");
    reminders
        .fire(standing.id, jiff::Timestamp::now())
        .await
        .expect("fired");
    world.deliver(reply(1, 0, "Old <old@example.org>")).await;

    world.pass(&FocusFiling::default()).await;
    assert_eq!(
        reminder_states(&world, thread).await,
        vec![(false, true, true)],
        "settled, having fired"
    );
    assert!(
        reminders.surfaced().await.expect("a read").is_empty(),
        "and no longer surfaced"
    );
}

async fn another_machine() -> (postio_storage::Store, Checkout, Mailbox, Mailbox) {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let account = test_support::account(&connection).await;
    let inbox = test_support::mailbox(&connection, &account, INBOX).await;
    let archive = test_support::mailbox(&connection, &account, "Archive").await;
    assert_eq!(archive.role, MailboxRole::Archive);
    (database, connection, inbox, archive)
}

async fn sync_each(world: &World, connection: &Checkout, mailboxes: &[&Mailbox]) {
    for mailbox in mailboxes {
        sync_mailbox(
            connection,
            &world.backend,
            mailbox,
            &CancelToken::new(),
            |_| {},
        )
        .await
        .expect("a sync");
    }
}

async fn filtered_on(connection: &Connection) -> Vec<(String, FilterReason)> {
    let decisions = FilterDecisionRepository::new(connection)
        .filtered(None, 0, 50)
        .await
        .expect("a read");
    let mut listed = Vec::new();
    for decision in decisions {
        let message = MessageRepository::new(connection)
            .get(decision.message)
            .await
            .expect("a read")
            .expect("the message");
        listed.push((message.subject.unwrap_or_default(), decision.reason));
    }
    listed
}

async fn drain(world: &World) {
    let report = Drainer::new(&world.backend)
        .drain(&world.connection, world.account.id, jiff::Timestamp::now())
        .await
        .expect("drain");
    assert!(
        report.failed.is_empty(),
        "nothing the server refused: {report:?}"
    );
}

#[tokio::test]
async fn a_message_filtered_on_one_machine_is_filtered_on_another() {
    let world = world(true).await;
    world
        .deliver(mail(1, "Forge <notifications@forge.example>", ""))
        .await;
    world.pass(&pass()).await;
    world.checked_and_resumed(&pass()).await;
    drain(&world).await;

    let (_database, other, inbox, archive) = another_machine().await;
    sync_each(&world, &other, &[&inbox, &archive]).await;

    assert_eq!(
        filtered_on(&other).await,
        vec![("Arrival 1".to_owned(), FilterReason::Notification)],
        "the other machine lists it in Filtered, under its reason"
    );
}

#[tokio::test]
async fn mail_the_person_archived_by_hand_is_not_filtered_on_another_machine() {
    let world = world(true).await;
    world.deliver(mail(1, "Ada <ada@example.org>", "")).await;
    world
        .pass(&FocusFiling::with_classifier(Arc::new(FilesNothing)))
        .await;
    let (id, _) = world.id_of("Arrival 1").await;
    let row = MessageRepository::new(&world.connection)
        .get(id)
        .await
        .expect("a read")
        .expect("the message");
    let archive = world.archive.as_ref().expect("an archive");
    postio_storage::actions::relocate(
        &world.connection,
        world.account.id,
        &[(world.inbox.id, vec![row.id])].into_iter().collect(),
        archive.id,
        postio_storage::actions::Relocation::Move,
        jiff::Timestamp::now(),
    )
    .await
    .expect("archived");
    drain(&world).await;

    let (_database, other, inbox, other_archive) = another_machine().await;
    sync_each(&world, &other, &[&inbox, &other_archive]).await;

    assert_eq!(filtered_on(&other).await, Vec::new());
}

#[derive(Debug)]
struct FilesNothing;

impl Classifier for FilesNothing {
    fn at_filing(&self, _: &FiledMessage<'_>, _: &dyn Facts) -> Outcome {
        Outcome::default()
    }
}

async fn user_moved(world: &World, id: MessageId) -> bool {
    postio_storage::sql::one(
        &world.connection,
        "SELECT validation_user_moved FROM messages WHERE id = ?1",
        [id.get()],
        |row| postio_storage::sql::RowExt::col::<i64>(row, 0),
    )
    .await
    .expect("the marker")
        != 0
}

#[tokio::test]
async fn automatic_and_explicit_rule_filing_never_mark_a_users_move() {
    let automatic = world(true).await;
    automatic
        .deliver(mail(1, "Forge <notifications@forge.example>", ""))
        .await;
    automatic.pass(&pass()).await;
    automatic.checked_and_resumed(&pass()).await;
    let (id, _) = automatic.id_of("Arrival 1").await;
    assert!(
        !user_moved(&automatic, id).await,
        "automatic filing leaves the expiry marker alone"
    );

    let explicit = world(true).await;
    explicit
        .deliver(mail(1, "Stranger <stranger@elsewhere.example>", ""))
        .await;
    let focus =
        postio_config::FocusConfig::default().with_contacts(&[postio_config::ContactRule {
            contact: 1,
            name: "Stranger".to_owned(),
            addresses: vec!["stranger@elsewhere.example".to_owned()],
            settings: postio_model::ContactSettings {
                arrival: Some(postio_model::ContactArrival::Filtered),
                ..postio_model::ContactSettings::default()
            },
        }]);
    explicit.pass(&pass().configured(&focus)).await;
    let (id, _) = explicit.id_of("Arrival 1").await;
    assert!(
        !user_moved(&explicit, id).await,
        "an explicit rule is not the person moving it by hand"
    );
}

async fn waits_until(world: &World, message: MessageId) -> Option<jiff::Timestamp> {
    postio_storage::sql::first(
        &world.connection,
        "SELECT due_at FROM filing_waits WHERE message_id = ?1",
        [message.get()],
        |row| postio_storage::sql::RowExt::col::<i64>(row, 0),
    )
    .await
    .expect("a read")
    .map(postio_storage::repository::from_millis)
}

#[tokio::test]
async fn a_delivery_notice_waits_a_day_in_the_inbox_and_is_filed_once_it_is_due() {
    let world = world(true).await;
    world
        .deliver(
            b"From: Shop <no-reply@shop.example>\r\nTo: Test User <test@example.com>\r\n\
              Message-ID: <shipped@shop.example>\r\nSubject: Your order has shipped\r\n\r\n\
              On its way.\r\n"
                .to_vec(),
        )
        .await;

    world.pass(&FocusFiling::default()).await;

    let (id, _) = world.id_of("Your order has shipped").await;
    let (mailbox, decision) = world.where_is("Your order has shipped").await;
    assert_eq!(mailbox.id, world.inbox.id, "it arrives in the inbox");
    assert_eq!(decision, None, "and is not filtered yet");
    let row = MessageRepository::new(&world.connection)
        .get(id)
        .await
        .expect("a read")
        .expect("the message");
    MessageRepository::new(&world.connection)
        .set_validation_code(id, None, row.received_at)
        .await
        .expect("checked");
    let due = row.received_at + jiff::SignedDuration::from_hours(24);
    assert_eq!(
        waits_until(&world, id).await,
        Some(due),
        "a day after it arrived"
    );

    let filed = [FiledMessage {
        message: &row,
        thread: row.thread_id,
        role: MailboxRole::Inbox,
    }];
    let early = FocusFiling::default()
        .file_due(
            &world.connection,
            &filed,
            due - jiff::SignedDuration::from_mins(1),
        )
        .await
        .expect("a pass");
    assert_eq!(early, FilingEffects::default(), "not a minute early");

    let effects = FocusFiling::default()
        .file_due(&world.connection, &filed, due)
        .await
        .expect("a pass");

    assert_eq!(effects.filtered, vec![id]);
    let (mailbox, decision) = world.where_is("Your order has shipped").await;
    assert_eq!(
        Some(mailbox.id),
        world.archive.as_ref().map(|archive| archive.id)
    );
    assert_eq!(
        decision,
        Some((FilterReason::Notification, FilterLayer::Senders)),
        "filed as its sender would have had it filed on arrival"
    );
}

#[tokio::test]
async fn a_login_alert_is_filed_on_arrival_with_no_wait() {
    let world = world(true).await;
    world
        .deliver(
            b"From: Shop <no-reply@shop.example>\r\nTo: Test User <test@example.com>\r\n\
              Message-ID: <login@shop.example>\r\nSubject: New login from macOS\r\n\r\n\
              Was it you?\r\n"
                .to_vec(),
        )
        .await;

    world.pass(&FocusFiling::default()).await;
    world.checked_and_resumed(&FocusFiling::default()).await;

    let (id, _) = world.id_of("New login from macOS").await;
    let (mailbox, _) = world.where_is("New login from macOS").await;
    assert_eq!(
        Some(mailbox.id),
        world.archive.as_ref().map(|archive| archive.id)
    );
    assert_eq!(waits_until(&world, id).await, None);
}

async fn queued_for_the_model(world: &World) -> Vec<MessageId> {
    postio_storage::repository::FilingModelQueueRepository::new(&world.connection)
        .take(50)
        .await
        .expect("a read")
}

const FILING_BY_MODEL: &str = "[focus.model]\nendpoint = \"system\"\nfiling = true\n";

fn built_in(toml: &str) -> FocusFiling {
    FocusFiling::from_config(
        &postio_config::Config::from_toml_str(toml)
            .expect("a config")
            .focus,
    )
}

#[tokio::test]
async fn with_filing_by_the_model_on_what_the_rules_leave_is_queued_for_it() {
    let world = world(true).await;
    world
        .deliver(mail(1, "Brightside Coffee <hello@brightside.example>", ""))
        .await;
    world
        .deliver(mail(2, "Forge <notifications@forge.example>", ""))
        .await;

    world.pass(&built_in(FILING_BY_MODEL)).await;

    let (left, _) = world.id_of("Arrival 1").await;
    let (filed, _) = world.id_of("Arrival 2").await;
    let queued = queued_for_the_model(&world).await;
    assert_eq!(queued, vec![left], "only what the rules left in the inbox");
    assert!(!queued.contains(&filed));
}

#[tokio::test]
async fn with_filing_by_the_model_off_nothing_is_queued() {
    let world = world(true).await;
    world
        .deliver(mail(1, "Brightside Coffee <hello@brightside.example>", ""))
        .await;

    world
        .pass(&built_in(
            "[focus.model]\nendpoint = \"system\"\nfiling = false\n",
        ))
        .await;

    assert!(queued_for_the_model(&world).await.is_empty());
}
