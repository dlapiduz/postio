use postio_ffi::{RouteFfi, Session, SessionOptions, provider_hint};
use postio_storage::repository::AccountRepository;
use postio_storage::test_support;

async fn a_session() -> (std::sync::Arc<Session>, postio_storage::Store) {
    let database = test_support::memory().await;
    // A keyring of its own, or the suite writes into the developer's login keychain.
    let secrets = std::sync::Arc::new(postio_account::secret::MemorySecretStore::default());
    let session =
        Session::open(SessionOptions::in_memory_with(database.clone()).with_secrets(secrets))
            .expect("a session over the store");
    (session, database)
}

/// Read from the preset table: a test naming a provider is the mistake the code is forbidden to
/// make.
async fn an_address_at_a_known_provider() -> (String, String) {
    let preset = postio_account::discovery::presets()
        .first()
        .expect("the preset table ships at least one provider");
    let domain = preset
        .domains()
        .first()
        .expect("a preset claims at least one domain")
        .clone();
    (
        format!("someone@{domain}"),
        preset.display_name().to_owned(),
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn an_address_at_a_known_provider_is_recognised_and_says_which() {
    let (address, provider) = an_address_at_a_known_provider().await;
    let hint = provider_hint(address);

    assert_eq!(hint.provider, provider, "the strip names what it found");
    assert!(
        hint.verdict.contains(&provider),
        "and says so in a sentence: {}",
        hint.verdict
    );
    assert!(!hint.imap.host.is_empty(), "and it knows where to connect");
}

#[test]
fn an_account_suggestion_preserves_each_servers_connection_method() {
    for preset in postio_account::discovery::presets() {
        let Some(domain) = preset.domains().first() else {
            continue;
        };
        let address = format!("ada@{domain}");
        let shown = postio_session::onboarding::shown(&preset.settings_for(&address));
        let pasted = provider_hint(format!(" {address}\n"));
        let hint = provider_hint(address);
        assert_eq!(pasted, hint);
        assert_eq!(hint.route == RouteFfi::Browser, preset.oauth().is_some());
        assert_eq!(hint.imap, (&shown.imap).into());
        assert_eq!(hint.smtp, (&shown.smtp).into());
        assert_eq!(hint.login, shown.login);
    }
}

#[test]
fn an_address_nobody_recognises_falls_to_imap_and_says_so() {
    // A self-hosted domain is not a failure, and must not guess `imap.<domain>`, which dials
    // somebody else's server.
    let hint = provider_hint("ada@ostwald.invalid".to_owned());

    assert_eq!(hint.route, RouteFfi::Imap);
    assert!(
        hint.imap.host.is_empty(),
        "no host is guessed from the domain"
    );
    assert!(
        !hint.verdict.is_empty(),
        "a strip that says nothing leaves the user with no idea what happens next"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn signing_in_without_a_client_id_says_why_rather_than_failing_obscurely() {
    // ADR 0006 Q1: a client id inside an open-source application is shared by every user and
    // revoked for all at once.
    let (session, _) = a_session().await;

    let complaint = session
        .sign_in_with_browser("mara@example.com".to_owned(), "  ".to_owned(), None)
        .await
        .expect("a refusal");

    assert!(complaint.contains("client id"), "{complaint}");
    assert!(
        complaint.contains("shares") || complaint.contains("ships none"),
        "and says why: {complaint}"
    );
}

#[test]
fn a_provider_that_offers_a_browser_sign_in_reports_the_scopes_its_row_asks_for() {
    // From the provider's table row, not a Swift list, so there is one answer to what was consented
    // to.
    let Some((domain, expected)) = postio_account::discovery::presets()
        .iter()
        .find_map(|preset| {
            let offer = preset.oauth()?;
            let domain = preset.domains().first()?.clone();
            (!offer.scopes.is_empty()).then(|| (domain, offer.scopes.clone()))
        })
    else {
        panic!("the preset table ships no provider with OAuth scopes");
    };

    let scopes = postio_ffi::sign_in_scopes(format!("someone@{domain}"));
    assert_eq!(scopes.requested, expected);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_account_with_mail_says_how_much_of_it_is_on_this_disk() {
    use postio_model::Message;
    use postio_storage::repository::MessageRepository;

    let database = postio_storage::test_support::memory().await;
    let account = {
        let connection = database.connect().await.expect("a connection");
        let (account, inbox) = postio_storage::test_support::account_with_inbox(&connection).await;
        let repository = MessageRepository::new(&connection);
        for _ in 0..3 {
            let mut message = Message::new(account.id, inbox, jiff::Timestamp::now());
            message.size = 400_000;
            message.sync.body_state = postio_model::message::BodyState::Full;
            repository.create(&mut message).await.expect("a message");
        }
        account.id.get()
    };
    let session = Session::open(SessionOptions::in_memory_with(database).with_secrets(
        std::sync::Arc::new(postio_account::secret::MemorySecretStore::default()),
    ))
    .expect("a session");

    let said = session
        .account_weight(account)
        .await
        .expect("three messages weigh something");

    assert!(said.contains("downloaded"), "{said}");
    assert!(said.contains("MB") || said.contains("KB"), "{said}");
}

fn a_maildir() -> tempfile::TempDir {
    let tree = tempfile::tempdir().expect("a temporary directory");
    for subdir in ["cur", "new", "tmp"] {
        std::fs::create_dir_all(tree.path().join(subdir)).expect("a maildir subdirectory");
    }
    std::fs::write(
        tree.path().join("cur").join("1770000000.host:2,S"),
        "Subject: already here\r\n\r\nbody\r\n",
    )
    .expect("a delivered message");
    tree
}

#[tokio::test(flavor = "multi_thread")]
async fn a_directory_that_is_not_a_mail_store_is_refused_before_anything_is_written() {
    let (session, database) = a_session().await;
    let tree = tempfile::tempdir().expect("a temporary directory");
    std::fs::write(tree.path().join("holiday.jpg"), "not mail").expect("a file");
    let path = tree.path().display().to_string();

    let complaint = session
        .inspect_local_store(path.clone())
        .expect("that is not a mail store");
    assert!(
        complaint.contains(&path),
        "the complaint names the directory: {complaint}"
    );

    assert!(
        session
            .add_local_account("ada@example.com".to_owned(), path)
            .await
            .is_some()
    );
    let connection = database.connect().await.expect("checkout");
    assert!(
        AccountRepository::new(&connection)
            .list_enabled()
            .await
            .expect("read")
            .is_empty(),
        "nothing was written"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_maildir_becomes_an_account_with_no_credential_anywhere() {
    let (session, database) = a_session().await;
    let tree = a_maildir();
    let path = tree.path().display().to_string();

    assert_eq!(
        session.inspect_local_store(path.clone()),
        None,
        "a maildir is a store Postio can open"
    );
    assert_eq!(
        session
            .add_local_account("ada@example.com".to_owned(), path.clone())
            .await,
        None,
        "and adding it needs nothing else — no password, no server"
    );

    let connection = database.connect().await.expect("checkout");
    let accounts = AccountRepository::new(&connection)
        .list_enabled()
        .await
        .expect("read");
    assert_eq!(accounts.len(), 1);
    assert_eq!(
        accounts[0].backend,
        postio_model::account::Backend::Maildir { root: path },
        "the account is the directory"
    );
}
