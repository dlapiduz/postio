use std::sync::Arc;

use postio_account::backend::{BackendError, MailBackend, MailboxFilter, MailboxSummary};
use postio_account::imap::{
    ConnectionPool, ConnectionSettings, IMAPS_PORT, ImapBackend, ImapScript, PoolConfig, Priority,
    RustlsConnector, ScriptedConnector, list_mailboxes,
};
use postio_account::secret::{AccountKey, MemorySecretStore, Password, SecretStore};
use postio_account::test_server::{TestMailbox, TestServer};
use postio_model::{MailboxRole, TransportSecurity};

const ACCOUNT: &str = "someone@example.com";

async fn pool_over(connector: ScriptedConnector) -> ConnectionPool {
    let store = MemorySecretStore::new();
    let key = AccountKey::new(ACCOUNT);
    store
        .store(&key, &Password::new("app-specific-password"))
        .await
        .expect("seed the keyring");

    ConnectionPool::new(
        ConnectionSettings::new(
            "imap.example.com",
            IMAPS_PORT,
            TransportSecurity::Tls,
            ACCOUNT,
        ),
        key,
        Arc::new(store),
        Arc::new(connector),
        PoolConfig::default(),
    )
}

fn listing(rows: &[(&str, &str)]) -> String {
    let mut reply = String::new();
    for (attributes, path) in rows {
        reply.push_str(&format!("* LIST ({attributes}) \"/\" \"{path}\"\n"));
    }
    reply.push_str("{tag} OK LIST completed");
    reply
}

fn role_of(mailboxes: &[MailboxSummary], path: &str) -> MailboxRole {
    mailboxes
        .iter()
        .find(|mailbox| mailbox.path == path)
        .unwrap_or_else(|| panic!("{path} was not listed"))
        .role
}

/// No role attributes and its own names for sent and trash, like at least one mainstream provider.
fn listing_without_special_use() -> String {
    listing(&[
        ("\\HasNoChildren", "INBOX"),
        ("\\HasNoChildren", "Archive"),
        ("\\HasNoChildren", "Drafts"),
        ("\\HasNoChildren", "Sent Messages"),
        ("\\HasNoChildren", "Deleted Messages"),
        ("\\HasNoChildren", "Junk"),
        ("\\HasChildren", "Projects"),
        ("\\HasNoChildren", "Projects/Postio"),
    ])
}

#[tokio::test]
async fn folders_map_to_roles_when_the_server_advertises_no_special_use() {
    let connector = ScriptedConnector::new(
        ImapScript::extensions_hidden_until_login()
            .on("LIST", listing_without_special_use().as_str()),
    );
    let pool = pool_over(connector).await;

    let mailboxes = list_mailboxes(&pool, &MailboxFilter::all(), Priority::Interactive)
        .await
        .unwrap();

    assert_eq!(role_of(&mailboxes, "INBOX"), MailboxRole::Inbox);
    assert_eq!(role_of(&mailboxes, "Archive"), MailboxRole::Archive);
    assert_eq!(role_of(&mailboxes, "Drafts"), MailboxRole::Drafts);
    assert_eq!(role_of(&mailboxes, "Sent Messages"), MailboxRole::Sent);
    assert_eq!(role_of(&mailboxes, "Deleted Messages"), MailboxRole::Trash);
    assert_eq!(role_of(&mailboxes, "Junk"), MailboxRole::Junk);
    assert_eq!(role_of(&mailboxes, "Projects"), MailboxRole::Regular);
    assert_eq!(role_of(&mailboxes, "Projects/Postio"), MailboxRole::Regular);
}

#[tokio::test]
async fn the_inbox_comes_first_and_the_rest_are_ordered_predictably() {
    let connector = ScriptedConnector::new(
        ImapScript::extensions_hidden_until_login()
            .on("LIST", listing_without_special_use().as_str()),
    );
    let pool = pool_over(connector).await;

    let paths: Vec<String> = list_mailboxes(&pool, &MailboxFilter::all(), Priority::Interactive)
        .await
        .unwrap()
        .into_iter()
        .map(|mailbox| mailbox.path)
        .collect();

    assert_eq!(paths[0], "INBOX");
    assert_eq!(
        paths,
        [
            "INBOX",
            "Archive",
            "Deleted Messages",
            "Drafts",
            "Junk",
            "Projects",
            "Projects/Postio",
            "Sent Messages",
        ]
    );
}

#[tokio::test]
async fn nested_folders_keep_their_hierarchy() {
    let deep = listing(&[
        ("\\HasNoChildren", "INBOX"),
        ("\\HasChildren", "Projects"),
        ("\\HasChildren", "Projects/Postio"),
        ("\\HasNoChildren", "Projects/Postio/Design"),
    ]);
    let pool = pool_over(ScriptedConnector::new(
        ImapScript::extensions_hidden_until_login().on("LIST", deep.as_str()),
    ))
    .await;

    let mailboxes = list_mailboxes(&pool, &MailboxFilter::all(), Priority::Interactive)
        .await
        .unwrap();
    let find = |path: &str| {
        mailboxes
            .iter()
            .find(|mailbox| mailbox.path == path)
            .unwrap_or_else(|| panic!("{path} was not listed"))
            .clone()
    };

    let leaf = find("Projects/Postio/Design");
    assert_eq!(leaf.name(), "Design");
    assert_eq!(leaf.depth(), 2);
    assert_eq!(leaf.parent_path().as_deref(), Some("Projects/Postio"));
    assert_eq!(leaf.delimiter, Some('/'));

    let middle = find("Projects/Postio");
    assert_eq!(middle.parent_path().as_deref(), Some("Projects"));
    assert!(middle.has_children());

    let root = find("Projects");
    assert_eq!(root.parent_path(), None);
    assert_eq!(root.depth(), 0);
}

#[tokio::test]
async fn a_noselect_folder_is_reported_as_unable_to_hold_messages() {
    let rows = listing(&[
        ("\\HasNoChildren", "INBOX"),
        ("\\Noselect \\HasChildren", "Projects"),
        ("\\HasNoChildren", "Projects/Postio"),
    ]);
    let pool = pool_over(ScriptedConnector::new(
        ImapScript::extensions_hidden_until_login().on("LIST", rows.as_str()),
    ))
    .await;

    let mailboxes = list_mailboxes(&pool, &MailboxFilter::all(), Priority::Interactive)
        .await
        .unwrap();

    let container = mailboxes
        .iter()
        .find(|mailbox| mailbox.path == "Projects")
        .unwrap();
    assert!(!container.selectable);
    assert!(mailboxes.iter().all(|mailbox| mailbox.path != "Nowhere"));
}

#[tokio::test]
async fn roles_come_from_the_attributes_a_server_does_advertise() {
    let rows = listing(&[
        ("\\HasNoChildren", "INBOX"),
        ("\\Noselect \\HasChildren", "[Container]"),
        ("\\All \\HasNoChildren \\Archive", "[Container]/All Mail"),
        ("\\Drafts \\HasNoChildren", "[Container]/Drafts"),
        ("\\HasNoChildren \\Sent", "[Container]/Sent Mail"),
        ("\\HasNoChildren \\Junk", "[Container]/Spam"),
        ("\\Flagged \\HasNoChildren", "[Container]/Starred"),
        ("\\HasNoChildren \\Trash", "[Container]/Trash"),
    ]);
    let pool = pool_over(ScriptedConnector::new(
        ImapScript::extensions_hidden_until_login().on("LIST", rows.as_str()),
    ))
    .await;

    let mailboxes = list_mailboxes(&pool, &MailboxFilter::all(), Priority::Interactive)
        .await
        .unwrap();

    assert_eq!(role_of(&mailboxes, "INBOX"), MailboxRole::Inbox);
    assert_eq!(
        role_of(&mailboxes, "[Container]/All Mail"),
        MailboxRole::Archive
    );
    assert_eq!(
        role_of(&mailboxes, "[Container]/Sent Mail"),
        MailboxRole::Sent
    );
    assert_eq!(role_of(&mailboxes, "[Container]/Spam"), MailboxRole::Junk);
    assert_eq!(role_of(&mailboxes, "[Container]/Trash"), MailboxRole::Trash);
    assert_eq!(
        role_of(&mailboxes, "[Container]/Starred"),
        MailboxRole::Flagged
    );
    assert_eq!(
        role_of(&mailboxes, "[Container]/Drafts"),
        MailboxRole::Drafts
    );
    assert_eq!(role_of(&mailboxes, "[Container]"), MailboxRole::Regular);
}

#[tokio::test]
async fn names_and_attributes_agreeing_is_the_easy_case() {
    let rows = listing(&[
        ("\\HasNoChildren", "INBOX"),
        ("\\Archive \\HasNoChildren", "Archive"),
        ("\\Drafts \\HasNoChildren", "Drafts"),
        ("\\HasNoChildren \\Sent", "Sent"),
        ("\\HasNoChildren \\Junk", "Spam"),
        ("\\HasNoChildren \\Trash", "Trash"),
        ("\\HasNoChildren", "Notes"),
    ]);
    let pool = pool_over(ScriptedConnector::new(
        ImapScript::extensions_hidden_until_login().on("LIST", rows.as_str()),
    ))
    .await;

    let mailboxes = list_mailboxes(&pool, &MailboxFilter::all(), Priority::Interactive)
        .await
        .unwrap();

    assert_eq!(role_of(&mailboxes, "Archive"), MailboxRole::Archive);
    assert_eq!(role_of(&mailboxes, "Sent"), MailboxRole::Sent);
    assert_eq!(role_of(&mailboxes, "Spam"), MailboxRole::Junk);
    assert_eq!(role_of(&mailboxes, "Trash"), MailboxRole::Trash);
    assert_eq!(role_of(&mailboxes, "Notes"), MailboxRole::Regular);
}

#[tokio::test]
async fn a_user_folder_that_merely_looks_special_does_not_take_the_role() {
    let rows = listing(&[
        ("\\HasNoChildren", "INBOX"),
        ("\\HasNoChildren", "Sent Messages"),
        ("\\HasNoChildren", "Clients/Acme/Sent"),
        ("\\HasNoChildren", "Old/Trash"),
        ("\\HasNoChildren", "Deleted Messages"),
    ]);
    let pool = pool_over(ScriptedConnector::new(
        ImapScript::extensions_hidden_until_login().on("LIST", rows.as_str()),
    ))
    .await;

    let mailboxes = list_mailboxes(&pool, &MailboxFilter::all(), Priority::Interactive)
        .await
        .unwrap();

    assert_eq!(role_of(&mailboxes, "Sent Messages"), MailboxRole::Sent);
    assert_eq!(
        role_of(&mailboxes, "Clients/Acme/Sent"),
        MailboxRole::Regular
    );
    assert_eq!(role_of(&mailboxes, "Deleted Messages"), MailboxRole::Trash);
    assert_eq!(role_of(&mailboxes, "Old/Trash"), MailboxRole::Regular);

    for role in [MailboxRole::Sent, MailboxRole::Trash] {
        assert_eq!(
            mailboxes
                .iter()
                .filter(|mailbox| mailbox.role == role)
                .count(),
            1,
            "{role:?} was claimed more than once"
        );
    }
}

#[tokio::test]
async fn listing_everything_costs_one_round_trip_and_asks_no_lsub() {
    let connector = ScriptedConnector::new(
        ImapScript::extensions_hidden_until_login()
            .on("LIST", listing_without_special_use().as_str()),
    );
    let pool = pool_over(connector.clone()).await;

    let mailboxes = list_mailboxes(&pool, &MailboxFilter::all(), Priority::Interactive)
        .await
        .unwrap();

    assert!(mailboxes.iter().all(|mailbox| mailbox.subscribed));
    assert!(
        !connector
            .log()
            .commands()
            .iter()
            .any(|command| command.contains("LSUB")),
        "LSUB was sent for a listing that shows everything"
    );
}

#[tokio::test]
async fn asking_for_subscribed_folders_merges_lsub_and_drops_the_rest() {
    let script = ImapScript::extensions_hidden_until_login()
        .on(
            "LSUB",
            "* LSUB () \"/\" \"INBOX\"\n* LSUB () \"/\" \"Sent Messages\"\n{tag} OK LSUB completed",
        )
        .on("LIST", listing_without_special_use().as_str());
    let pool = pool_over(ScriptedConnector::new(script)).await;

    let subscribed = list_mailboxes(&pool, &MailboxFilter::subscribed(), Priority::Interactive)
        .await
        .unwrap();

    let paths: Vec<String> = subscribed
        .iter()
        .map(|mailbox| mailbox.path.clone())
        .collect();
    assert_eq!(paths, ["INBOX", "Sent Messages"]);
    assert!(subscribed.iter().all(|mailbox| mailbox.subscribed));
    assert_eq!(role_of(&subscribed, "Sent Messages"), MailboxRole::Sent);
}

#[tokio::test]
async fn a_rejected_list_is_reported_rather_than_returning_no_folders() {
    let connector = ScriptedConnector::new(
        ImapScript::extensions_hidden_until_login()
            .on("LIST", "{tag} NO [SERVERBUG] cannot list right now"),
    );
    let pool = pool_over(connector).await;

    let error = list_mailboxes(&pool, &MailboxFilter::all(), Priority::Interactive)
        .await
        .unwrap_err();

    assert!(error.to_string().contains("LIST"));
}

#[tokio::test]
#[ignore = "talks to a live IMAP server; set POSTIO_TEST_IMAP_USER and POSTIO_TEST_IMAP_PASSWORD"]
async fn live_server_folders_map_to_the_right_roles() {
    let user = std::env::var("POSTIO_TEST_IMAP_USER").expect("POSTIO_TEST_IMAP_USER");
    let secret = std::env::var("POSTIO_TEST_IMAP_PASSWORD").expect("POSTIO_TEST_IMAP_PASSWORD");

    let store = MemorySecretStore::new();
    let key = AccountKey::new(&user);
    store.store(&key, &Password::new(secret)).await.unwrap();

    let pool = ConnectionPool::new(
        ConnectionSettings::preset_for(&user).unwrap_or_else(|| {
            ConnectionSettings::new(
                std::env::var("POSTIO_TEST_IMAP_HOST").expect("POSTIO_TEST_IMAP_HOST"),
                IMAPS_PORT,
                TransportSecurity::Tls,
                &user,
            )
        }),
        key,
        Arc::new(store),
        Arc::new(RustlsConnector::new().expect("TLS configuration")),
        PoolConfig::default(),
    );

    let mailboxes = list_mailboxes(&pool, &MailboxFilter::all(), Priority::Interactive)
        .await
        .expect("live LIST");

    for mailbox in &mailboxes {
        println!("{:>10}  {}", format!("{:?}", mailbox.role), mailbox.path);
    }

    for role in [
        MailboxRole::Inbox,
        MailboxRole::Sent,
        MailboxRole::Trash,
        MailboxRole::Drafts,
    ] {
        assert_eq!(
            mailboxes
                .iter()
                .filter(|mailbox| mailbox.role == role)
                .count(),
            1,
            "expected exactly one {role:?} folder"
        );
    }

    pool.close();
}

async fn imap_backend_over(server: &TestServer) -> ImapBackend {
    let store = MemorySecretStore::new();
    let key = AccountKey::new(server.account());
    store
        .store(&key, &Password::new(server.password()))
        .await
        .expect("seed the keyring");
    let backend = ImapBackend::new(
        server.settings(),
        key,
        Arc::new(store),
        Arc::new(RustlsConnector::new().expect("a connector")),
        PoolConfig::default(),
    );
    backend.connect().await.expect("connect");
    backend
}

async fn listed_with_counts(backend: &ImapBackend) -> Vec<(String, u32)> {
    let mut listed = Vec::new();
    for summary in backend
        .list_mailboxes(&MailboxFilter::all())
        .await
        .expect("list")
    {
        let exists = backend.status(&summary.path).await.expect("status").exists;
        listed.push((summary.path, exists));
    }
    listed.sort();
    listed
}

#[tokio::test]
async fn an_imap_rename_moves_the_folder_its_mail_and_its_subfolders() {
    let server = TestServer::builder()
        .mailbox(TestMailbox::new("INBOX"))
        .mailbox(TestMailbox::new("Projects").corpus(["plain-text-simple"]))
        .mailbox(TestMailbox::new("Projects/Postio").corpus(["attachment-pdf", "html-newsletter"]))
        .mailbox(TestMailbox::new("Projects2"))
        .start()
        .await;
    let backend = imap_backend_over(&server).await;

    backend
        .rename_mailbox("Projects", "Work")
        .await
        .expect("rename");

    assert_eq!(
        listed_with_counts(&backend).await,
        [
            ("INBOX".to_owned(), 0),
            ("Projects2".to_owned(), 0),
            ("Work".to_owned(), 1),
            ("Work/Postio".to_owned(), 2),
        ]
    );
}

#[tokio::test]
async fn an_imap_rename_onto_a_taken_name_returns_the_servers_refusal() {
    let server = TestServer::builder()
        .mailbox(TestMailbox::new("INBOX"))
        .mailbox(TestMailbox::new("Projects"))
        .mailbox(TestMailbox::new("Archive"))
        .start()
        .await;
    let backend = imap_backend_over(&server).await;

    let error = backend
        .rename_mailbox("Projects", "Archive")
        .await
        .expect_err("the name is taken");

    assert!(
        matches!(&error, BackendError::Rejected { command, reason } if command == "RENAME" && reason.contains("exists")),
        "{error:?}"
    );
}
