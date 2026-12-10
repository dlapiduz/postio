use postio_account::backend::{AppendMessage, MailBackend, MockBackend, MockMailbox, MockMessage};
use postio_account::cancel::CancelToken;
use postio_model::{EmailAddress, Flag, FlagSet, Identity, MailboxRole, MessageId, UidValidity};
use postio_storage::repository::{
    CorrespondentRepository, FilterDecisionRepository, FilterLayer, FilterReason,
    IdentityRepository, MailboxRepository, MessageRepository, ThreadingRepository,
};
use postio_storage::test_support;
use postio_sync::{FocusFiling, Outcome, resync_mailbox_filing, sync_mailbox};

const INBOX: &str = "INBOX";
const VALIDITY: u32 = 1_707_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fate {
    Inbox,
    Filtered(FilterReason, FilterLayer, &'static str),
}

struct Case {
    subject: &'static str,
    from: &'static str,
    headers: &'static str,
    junk: bool,
    fate: Fate,
    guarded: bool,
}

const fn case(
    subject: &'static str,
    from: &'static str,
    headers: &'static str,
    fate: Fate,
) -> Case {
    Case {
        subject,
        from,
        headers,
        junk: false,
        fate,
        guarded: false,
    }
}

const BULK: &str = "List-Unsubscribe: <https://list.example/u/1>\r\nPrecedence: bulk\r\n";
const MACHINE: &str = "Auto-Submitted: auto-generated\r\n";

fn corpus() -> Vec<Case> {
    use Fate::{Filtered, Inbox};
    use FilterLayer::{Header, Senders, Server};
    use FilterReason::{Notification, Promotion, Receipt, Shipping, Spam};
    vec![
        case(
            "Build 2231 passed",
            "Forge <notifications@forge.example>",
            MACHINE,
            Filtered(Notification, Senders, "Forge"),
        ),
        Case {
            guarded: true,
            ..case(
                "Autumn offers",
                "Shop Deals <deals@shop.example>",
                BULK,
                Inbox,
            )
        },
        Case {
            guarded: true,
            ..case(
                "Re: your letter to the editor",
                "Ledger <news@ledger.example>",
                "In-Reply-To: <mine@example.com>\r\nReferences: <mine@example.com>\r\n\
                 List-Unsubscribe: <https://ledger.example/u>\r\nPrecedence: bulk\r\n",
                Inbox,
            )
        },
        case("Lunch on Thursday?", "Tove <tove@example.org>", "", Inbox),
        case(
            "[harbour-dev] tide tables",
            "Oren <oren@example.org>",
            "List-Id: Harbour dev <harbour-dev.lists.example.org>\r\n\
             List-Unsubscribe: <mailto:leave@lists.example.org>\r\nPrecedence: list\r\n",
            Inbox,
        ),
        Case {
            guarded: true,
            ..case(
                "Nightly backup finished",
                "Builds <builds@firm.example>",
                MACHINE,
                Inbox,
            )
        },
        Case {
            guarded: true,
            ..case(
                "Water level alert",
                "Alerts <alerts@pinned.example>",
                MACHINE,
                Inbox,
            )
        },
        Case {
            junk: true,
            ..case(
                "You have won",
                "Winner <prize@lottery.example>",
                "",
                Filtered(Spam, Server, "Winner"),
            )
        },
        case(
            "The weekly numbers",
            "Ledger <editor@ledger.example>",
            BULK,
            Filtered(Promotion, Header, "Ledger"),
        ),
        case(
            "Your receipt",
            "Shop <receipts@shop.example>",
            "",
            Filtered(Receipt, Senders, "Shop"),
        ),
        case(
            "Tracking number for order 4821",
            "Parcels <tracking@parcels.example>",
            "",
            Filtered(Shipping, Senders, "Parcels"),
        ),
        case(
            "Your parcel is on its way",
            "Parcels <tracking@parcels.example>",
            "",
            Inbox,
        ),
        case(
            "Deploy finished",
            "robot@builds.example",
            MACHINE,
            Filtered(Notification, Header, "builds.example"),
        ),
    ]
}

fn raw(n: usize, case: &Case) -> Vec<u8> {
    format!(
        "From: {}\r\nTo: Test User <test@example.com>\r\n\
         Message-ID: <corpus-{n}@example.com>\r\n{}Subject: {}\r\n\r\nBody.\r\n",
        case.from, case.headers, case.subject
    )
    .into_bytes()
}

#[tokio::test]
async fn the_known_answer_corpus_is_filed_as_written_down_and_no_guarded_mail_is_filtered() {
    let backend = MockBackend::builder()
        .mailbox(
            MockMailbox::new(INBOX)
                .uid_validity(UidValidity::new(VALIDITY))
                .message(MockMessage::new(
                    b"From: Old <old@example.org>\r\nSubject: Old\r\n\r\nOld.\r\n".to_vec(),
                )),
        )
        .build();
    backend.connect().await.expect("connect");
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let account = test_support::account(&connection).await;
    let inbox = test_support::mailbox(&connection, &account, INBOX).await;
    let archive = test_support::mailbox(&connection, &account, "Archive").await;
    let sent = test_support::mailbox(&connection, &account, "Sent").await;
    sync_mailbox(&connection, &backend, &inbox, &CancelToken::new(), |_| {})
        .await
        .expect("the first sync");

    for (to, message_id) in [
        ("deals@shop.example", "<to-deals@example.com>"),
        ("letters@ledger.example", "<mine@example.com>"),
    ] {
        let raw = format!(
            "From: Test User <test@example.com>\r\nTo: {to}\r\nMessage-ID: {message_id}\r\n\
             Subject: From me\r\n\r\nHello.\r\n"
        );
        let mut copy = postio_model::mime::parse(raw.as_bytes()).into_message(
            account.id,
            sent.id,
            jiff::Timestamp::now(),
        );
        let id = MessageRepository::new(&connection)
            .create(&mut copy)
            .await
            .expect("a sent copy");
        ThreadingRepository::new(&connection, account.id)
            .thread(&copy)
            .await
            .expect("threaded");
        CorrespondentRepository::new(&connection)
            .record_sent(account.id, &[id])
            .await
            .expect("counted");
    }
    let mut work = Identity::new(
        account.id,
        EmailAddress::new(Some("Test User"), "test@firm.example"),
    );
    IdentityRepository::new(&connection)
        .create(&mut work)
        .await
        .expect("an identity");
    let config =
        postio_config::Config::from_toml_str("[focus.filter]\nnever = [\"@pinned.example\"]\n")
            .expect("a config");

    let corpus = corpus();
    for (n, case) in corpus.iter().enumerate() {
        let mut arrival = AppendMessage::new(raw(n, case));
        if case.junk {
            arrival = arrival.with_flags(FlagSet::from_iter([Flag::Junk]));
        }
        backend.append(INBOX, &arrival).await.expect("deliver");
    }

    let outcome = resync_mailbox_filing(
        &connection,
        &backend,
        &inbox,
        Some(&FocusFiling::from_config(&config.focus)),
        &CancelToken::new(),
        |_| {},
    )
    .await
    .expect("an incremental pass");
    let Outcome::Incremental { arrived, .. } = outcome else {
        panic!("expected an incremental pass, got {outcome:?}");
    };
    assert_eq!(arrived.len(), corpus.len(), "every message arrived");

    let messages = MessageRepository::new(&connection);
    let now = jiff::Timestamp::now();
    let pending: Vec<MessageId> = postio_storage::sql::all(
        &connection,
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
    let mut stored_rows = Vec::new();
    for id in messages
        .pending_validation_filings(500)
        .await
        .expect("pending")
    {
        stored_rows.push(messages.get(id).await.expect("a read").expect("stored"));
    }
    let rows: Vec<postio_sync::FiledMessage<'_>> = stored_rows
        .iter()
        .map(|stored| postio_sync::FiledMessage {
            message: stored,
            thread: stored.thread_id,
            role: MailboxRole::Inbox,
        })
        .collect();
    let filing = FocusFiling::from_config(&config.focus);
    postio_storage::transaction(&connection, |transaction| async move {
        postio_sync::FilingPass::resume_deferred(&filing, &transaction, &rows).await
    })
    .await
    .expect("resumed");

    let mailboxes = MailboxRepository::new(&connection);
    let decisions = FilterDecisionRepository::new(&connection);
    let mut wrong = Vec::new();
    for case in &corpus {
        let id: i64 = postio_storage::sql::first(
            &connection,
            "SELECT id FROM messages WHERE subject = ?1",
            [case.subject],
            |row| postio_storage::sql::RowExt::col(row, 0),
        )
        .await
        .expect("a read")
        .unwrap_or_else(|| panic!("`{}` was not stored", case.subject));
        let message = MessageRepository::new(&connection)
            .get(MessageId::new(id))
            .await
            .expect("a read")
            .expect("the message");
        let role = mailboxes
            .get(message.mailbox_id)
            .await
            .expect("a read")
            .expect("its folder")
            .role;
        let decision = decisions.get(message.id).await.expect("a read");
        let fate = match (role, &decision) {
            (MailboxRole::Inbox, None) => Some(Fate::Inbox),
            (MailboxRole::Archive, Some(decision)) => {
                let source = decision.source.as_deref().unwrap_or("");
                corpus_source(&corpus, source)
                    .map(|source| Fate::Filtered(decision.reason, decision.layer, source))
            }
            _ => None,
        };
        if fate != Some(case.fate) {
            wrong.push(format!(
                "{:<32} expected {:?}, found {role:?} with {decision:?}",
                case.subject, case.fate
            ));
        }
        if case.guarded {
            assert_eq!(
                (role, decision.is_none()),
                (MailboxRole::Inbox, true),
                "`{}` is guarded and was filtered",
                case.subject
            );
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
    assert_eq!(archive.role, MailboxRole::Archive);
}

fn corpus_source(corpus: &[Case], source: &str) -> Option<&'static str> {
    corpus.iter().find_map(|case| match case.fate {
        Fate::Filtered(_, _, named) if named == source => Some(named),
        _ => None,
    })
}

fn invitation() -> MockMessage {
    use postio_account::backend::{BodyStructure, PartNode};
    MockMessage::new(
        b"From: Ledger <news@ledger.example>\r\nTo: Test User <test@example.com>\r\n\
          Message-ID: <reader-evening@ledger.example>\r\nSubject: Readers' evening\r\n\
          List-Unsubscribe: <https://ledger.example/u>\r\nPrecedence: bulk\r\n\
          Content-Type: multipart/alternative; boundary=b\r\n\r\n\
          --b\r\nContent-Type: text/plain\r\n\r\nJoin us.\r\n\
          --b\r\nContent-Type: text/calendar; method=REQUEST\r\n\r\nBEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n\
          --b--\r\n"
            .to_vec(),
    )
    .with_structure(BodyStructure::from_parts(
        "multipart/alternative",
        [
            PartNode::new("1", "text/plain", 9).with_charset("utf-8"),
            PartNode::new("2", "text/calendar", 30),
        ],
    ))
}

#[tokio::test]
async fn a_digest_rule_holds_its_sender_s_mail_and_never_an_invitation() {
    const STAGING: &str = "Staging";
    let backend = MockBackend::builder()
        .mailbox(
            MockMailbox::new(INBOX)
                .uid_validity(UidValidity::new(VALIDITY))
                .message(MockMessage::new(
                    b"From: Old <old@example.org>\r\nSubject: Old\r\n\r\nOld.\r\n".to_vec(),
                )),
        )
        .mailbox(
            MockMailbox::new(STAGING)
                .uid_validity(UidValidity::new(VALIDITY + 1))
                .message(invitation()),
        )
        .build();
    backend.connect().await.expect("connect");
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let account = test_support::account(&connection).await;
    let inbox = test_support::mailbox(&connection, &account, INBOX).await;
    test_support::mailbox(&connection, &account, "Archive").await;
    sync_mailbox(&connection, &backend, &inbox, &CancelToken::new(), |_| {})
        .await
        .expect("the first sync");
    let threads = postio_storage::repository::ThreadRepository::new(&connection);
    let inboxes = [(account.id, inbox.id)];
    let before = threads.focus_count(&inboxes).await.expect("a count");

    backend
        .append(
            INBOX,
            &AppendMessage::new(raw(
                0,
                &case(
                    "The weekly numbers",
                    "Ledger <news@ledger.example>",
                    BULK,
                    Fate::Inbox,
                ),
            )),
        )
        .await
        .expect("deliver");
    backend
        .append(
            INBOX,
            &AppendMessage::new(raw(
                1,
                &case(
                    "Lunch on Thursday?",
                    "Tove <tove@example.org>",
                    "",
                    Fate::Inbox,
                ),
            )),
        )
        .await
        .expect("deliver");
    backend
        .copy_messages(
            STAGING,
            &[postio_model::RemoteId::new(format!("{}:1", VALIDITY + 1))],
            INBOX,
        )
        .await
        .expect("the invitation arrives");

    let config = postio_config::Config::from_toml_str(
        r#"[[focus.digests]]
name    = "Newsletters"
match   = ["from:news@ledger.example"]
cadence = "weekly"
day     = "sunday"
at      = "09:00"
"#,
    )
    .expect("a config");
    let outcome = resync_mailbox_filing(
        &connection,
        &backend,
        &inbox,
        Some(&FocusFiling::from_config(&config.focus)),
        &CancelToken::new(),
        |_| {},
    )
    .await
    .expect("an incremental pass");
    assert!(matches!(outcome, Outcome::Incremental { ref arrived, .. } if arrived.len() == 3));

    let fate = |subject: &'static str| {
        let connection = &connection;
        async move {
            let (id, mailbox): (i64, i64) = postio_storage::sql::first(
                connection,
                "SELECT id, mailbox_id FROM messages WHERE subject = ?1",
                [subject],
                |row| {
                    Ok((
                        postio_storage::sql::RowExt::col(row, 0)?,
                        postio_storage::sql::RowExt::col(row, 1)?,
                    ))
                },
            )
            .await
            .expect("a read")
            .unwrap_or_else(|| panic!("`{subject}` was not stored"));
            let held: Option<String> = postio_storage::sql::first(
                connection,
                "SELECT rule FROM digest_holds WHERE message_id = ?1",
                [id],
                |row| postio_storage::sql::RowExt::col(row, 0),
            )
            .await
            .expect("a read");
            let decided = FilterDecisionRepository::new(connection)
                .get(MessageId::new(id))
                .await
                .expect("a read")
                .is_some();
            (postio_model::MailboxId::new(mailbox), held, decided)
        }
    };

    assert_eq!(
        fate("The weekly numbers").await,
        (inbox.id, Some("Newsletters".to_owned()), false),
        "held under its rule, still filed in the inbox, and not filtered"
    );
    assert_eq!(
        fate("Readers' evening").await,
        (inbox.id, None, false),
        "the rule's sender's invitation is neither held nor filtered"
    );
    assert_eq!(fate("Lunch on Thursday?").await, (inbox.id, None, false));
    assert_eq!(
        threads.focus_count(&inboxes).await.expect("a count"),
        before + 2,
        "Focus's inbox gained the letter and the invitation, not the held newsletter"
    );
}

#[tokio::test]
async fn a_blocked_sender_s_mail_goes_to_blocked_made_offline_never_counted_or_announced() {
    let backend = MockBackend::builder()
        .mailbox(MockMailbox::new(INBOX).uid_validity(UidValidity::new(VALIDITY)))
        .build();
    backend.connect().await.expect("connect");
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let account = test_support::account(&connection).await;
    let inbox = test_support::mailbox(&connection, &account, INBOX).await;
    sync_mailbox(&connection, &backend, &inbox, &CancelToken::new(), |_| {})
        .await
        .expect("the first sync");
    let threads = postio_storage::repository::ThreadRepository::new(&connection);
    let inboxes = [(account.id, inbox.id)];
    let before = threads.focus_count(&inboxes).await.expect("a count");
    for (n, subject, from) in [
        (0, "Buy now", "Pest <Pest@Example.org>"),
        (1, "Lunch on Thursday?", "Tove <tove@example.org>"),
    ] {
        backend
            .append(
                INBOX,
                &AppendMessage::new(raw(n, &case(subject, from, "", Fate::Inbox))),
            )
            .await
            .expect("deliver");
    }

    let config = postio_config::Config::from_toml_str("[focus]\nfiltering = false\n")
        .expect("a config")
        .focus;
    assert!(!config.filtering, "a block holds with filtering off");
    let config = config.with_contacts(&[postio_config::ContactRule {
        contact: 1,
        name: "Pest".into(),
        addresses: vec!["pest@example.org".into()],
        settings: postio_model::ContactSettings {
            arrival: Some(postio_model::ContactArrival::Blocked),
            ..postio_model::ContactSettings::default()
        },
    }]);
    let outcome = resync_mailbox_filing(
        &connection,
        &backend,
        &inbox,
        Some(&FocusFiling::from_config(&config)),
        &CancelToken::new(),
        |_| {},
    )
    .await
    .expect("an incremental pass");

    let place = |subject: &'static str| {
        let connection = &connection;
        async move {
            postio_storage::sql::first(
                connection,
                "SELECT m.id, b.path, b.pending_create FROM messages m
                   JOIN mailboxes b ON b.id = m.mailbox_id WHERE m.subject = ?1",
                [subject],
                |row| {
                    use postio_storage::sql::RowExt as _;
                    Ok((row.int(0)?, row.text(1)?, row.int(2)? != 0))
                },
            )
            .await
            .expect("a read")
            .unwrap_or_else(|| panic!("`{subject}` was not stored"))
        }
    };
    let (blocked, folder, pending) = place("Buy now").await;
    assert_eq!(
        (folder.as_str(), pending),
        ("Blocked", true),
        "made locally first, so it works offline"
    );
    assert_eq!(place("Lunch on Thursday?").await.1, INBOX);
    let Outcome::Incremental { filed_away, .. } = outcome else {
        panic!("an incremental pass");
    };
    assert_eq!(filed_away, [MessageId::new(blocked)], "never announced");
    assert_eq!(
        threads.focus_count(&inboxes).await.expect("a count"),
        before + 1,
        "never counted"
    );
    let queued: Vec<String> = postio_storage::sql::all_unbounded(
        &connection,
        "SELECT op_type FROM operation_queue ORDER BY id",
        (),
        |row| postio_storage::sql::RowExt::text(row, 0),
    )
    .await
    .expect("a read");
    assert_eq!(
        queued.first().map(String::as_str),
        Some("create_mailbox"),
        "the folder is made on the server before the move reaches it: {queued:?}"
    );
}

#[tokio::test]
async fn a_correspondent_set_to_filtered_out_is_filed_to_filtered_as_their_choice() {
    let backend = MockBackend::builder()
        .mailbox(MockMailbox::new(INBOX).uid_validity(UidValidity::new(VALIDITY)))
        .build();
    backend.connect().await.expect("connect");
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let account = test_support::account(&connection).await;
    let inbox = test_support::mailbox(&connection, &account, INBOX).await;
    let archive = test_support::mailbox(&connection, &account, "Archive").await;
    sync_mailbox(&connection, &backend, &inbox, &CancelToken::new(), |_| {})
        .await
        .expect("the first sync");
    for (n, subject, from) in [
        (0, "Lunch on Thursday?", "Tove <Tove@Example.org>"),
        (1, "Lunch on Friday?", "Ada <ada@example.org>"),
    ] {
        backend
            .append(
                INBOX,
                &AppendMessage::new(raw(n, &case(subject, from, "", Fate::Inbox))),
            )
            .await
            .expect("deliver");
    }

    let config = postio_config::Config::from_toml_str("[focus]\nfiltering = false\n")
        .expect("a config")
        .focus
        .with_contacts(&[postio_config::ContactRule {
            contact: 1,
            name: "Tove Jansson".into(),
            addresses: vec!["tove@example.org".into()],
            settings: postio_model::ContactSettings {
                arrival: Some(postio_model::ContactArrival::Filtered),
                ..postio_model::ContactSettings::default()
            },
        }]);
    let outcome = resync_mailbox_filing(
        &connection,
        &backend,
        &inbox,
        Some(&FocusFiling::from_config(&config)),
        &CancelToken::new(),
        |_| {},
    )
    .await
    .expect("an incremental pass");

    let stored = |subject: &'static str| {
        let connection = &connection;
        async move {
            postio_storage::sql::first(
                connection,
                "SELECT id, mailbox_id FROM messages WHERE subject = ?1",
                [subject],
                |row| {
                    use postio_storage::sql::RowExt as _;
                    Ok((row.int(0)?, row.int(1)?))
                },
            )
            .await
            .expect("a read")
            .unwrap_or_else(|| panic!("`{subject}` was not stored"))
        }
    };
    let (tove, place) = stored("Lunch on Thursday?").await;
    assert_eq!(
        place,
        archive.id.get(),
        "filed even with filtering off: the person chose it"
    );
    assert_eq!(stored("Lunch on Friday?").await.1, inbox.id.get());
    let decision = FilterDecisionRepository::new(&connection)
        .get(MessageId::new(tove))
        .await
        .expect("a read")
        .expect("a decision the Filtered view can show");
    assert_eq!(
        (
            decision.reason,
            decision.layer.as_str(),
            decision.source.as_deref()
        ),
        (FilterReason::Chosen, "contact", Some("Tove Jansson")),
        "the person's own choice, not a Notification, named for the correspondent"
    );
    let Outcome::Incremental { filed_away, .. } = outcome else {
        panic!("an incremental pass");
    };
    assert_eq!(filed_away, [MessageId::new(tove)], "never announced");
}
