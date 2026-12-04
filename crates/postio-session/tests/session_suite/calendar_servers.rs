use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use postio_account::discovery::{
    AutoconfigEndpoint, CancelToken, DiscoveryAutoconfig, DiscoverySrvReport, DiscoveryTransport,
    TransportError,
};
use postio_account::secret::{AccountKey, MemorySecretStore, Password, SecretStore};
use postio_dav::{CalendarBackend, FakeCalendars, Fault};
use postio_model::calendar::{CalendarServer, OfferKind, TurnOn, TurnOnRefusal};
use postio_model::{Account, AuthMethod, EmailAddress};
use postio_session::calendar_servers::{self, CalendarServers};
use postio_session::calendar_sync;
use postio_storage::Store;
use postio_storage::repository::{AccountRepository, CalendarRepository};
use postio_storage::test_support;

struct Finds {
    url: Option<&'static str>,
    asked: AtomicUsize,
}

fn finds(url: Option<&'static str>) -> Finds {
    Finds {
        url,
        asked: AtomicUsize::new(0),
    }
}

#[async_trait]
impl DiscoveryTransport for Finds {
    async fn autoconfig(
        &self,
        _: AutoconfigEndpoint<'_>,
        _: &CancelToken,
    ) -> Result<DiscoveryAutoconfig, TransportError> {
        Err(TransportError::new("offline"))
    }

    async fn srv(&self, _: &str, _: &CancelToken) -> Result<DiscoverySrvReport, TransportError> {
        Err(TransportError::new("offline"))
    }

    async fn mx(&self, _: &str, _: &CancelToken) -> Result<Vec<String>, TransportError> {
        Ok(Vec::new())
    }

    async fn caldav(&self, _: &str, _: &CancelToken) -> Result<Option<url::Url>, TransportError> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        Ok(self.url.map(|url| url::Url::parse(url).expect("a url")))
    }
}

struct World {
    database: Store,
    secrets: MemorySecretStore,
    fake: Arc<FakeCalendars>,
    asked: Arc<Mutex<Vec<(CalendarServer, String)>>>,
    servers: CalendarServers,
}

async fn world() -> World {
    let fake = Arc::new(FakeCalendars::new());
    fake.calendar("home", "Home", true);
    fake.calendar("work", "Work", true);
    let asked = Arc::new(Mutex::new(Vec::new()));
    let servers = CalendarServers::new(Arc::new({
        let (fake, asked) = (Arc::clone(&fake), Arc::clone(&asked));
        move |server: &CalendarServer, password: &Password| {
            asked
                .lock()
                .expect("never poisoned")
                .push((server.clone(), password.expose().to_owned()));
            Ok(Arc::clone(&fake) as Arc<dyn CalendarBackend>)
        }
    }));
    World {
        database: test_support::memory().await,
        secrets: MemorySecretStore::new(),
        fake,
        asked,
        servers,
    }
}

async fn mail_account(database: &Store, address: &str, imap_host: &str) -> Account {
    let connection = database.connect().await.expect("checkout");
    let mut account = Account::new("Ada", EmailAddress::new(Some("Ada"), address));
    account.incoming.host = imap_host.to_owned();
    account.auth = AuthMethod::AppPassword;
    AccountRepository::new(&connection)
        .create(&mut account)
        .await
        .expect("an account");
    account
}

fn turn_on(account: &Account) -> TurnOn {
    TurnOn {
        account: account.id,
        address: None,
        username: None,
        password: None,
    }
}

async fn servers(database: &Store) -> Vec<CalendarServer> {
    let connection = database.connect().await.expect("checkout");
    CalendarRepository::new(&connection)
        .servers()
        .await
        .expect("servers")
}

#[tokio::test]
async fn an_icloud_account_turns_on_with_its_preset_server_and_its_mail_app_password() {
    let world = world().await;
    let account = mail_account(&world.database, "ada@example.net", "imap.mail.me.com").await;
    world
        .secrets
        .store(
            &AccountKey::new("ada@example.net"),
            &Password::new("abcd-efgh-ijkl-mnop"),
        )
        .await
        .expect("the mail password");

    let offer = calendar_servers::offers(&world.database)
        .await
        .expect("offers")
        .into_iter()
        .find(|offer| offer.account == account.id)
        .expect("the account is offered");
    assert_eq!(offer.provider.as_deref(), Some("iCloud"));
    assert_eq!(offer.kind, OfferKind::KnownServer);
    assert!(offer.mail_password_serves && !offer.on);

    let found = world
        .servers
        .turn_on(
            &world.database,
            &world.secrets,
            &finds(None),
            turn_on(&account),
        )
        .await;

    assert_eq!(found, Ok(2), "it asked the server for its calendars");
    let server = CalendarServer {
        account: account.id,
        url: "https://caldav.icloud.com/".to_owned(),
        username: "ada@example.net".to_owned(),
    };
    assert_eq!(
        *world.asked.lock().expect("never poisoned"),
        vec![(server.clone(), "abcd-efgh-ijkl-mnop".to_owned())]
    );
    assert_eq!(servers(&world.database).await, vec![server]);
    assert_eq!(world.secrets.len(), 1, "no second copy of the password");
    let poller = Arc::new(world.servers).backends();
    assert!(poller(account.id).is_some(), "the poller now syncs it");
    let restarted = CalendarServers::new(Arc::new({
        let fake = Arc::clone(&world.fake);
        move |_: &CalendarServer, _: &Password| Ok(Arc::clone(&fake) as Arc<dyn CalendarBackend>)
    }));
    assert_eq!(
        restarted.load(&world.database, &world.secrets).await,
        1,
        "the next start connects it again"
    );
    assert!(
        calendar_servers::offers(&world.database)
            .await
            .expect("offers")
            .iter()
            .any(|offer| offer.account == account.id && offer.on)
    );
}

#[tokio::test]
async fn a_refused_password_keeps_nothing_and_a_typed_one_goes_only_to_the_keyring() {
    let world = world().await;
    let account = mail_account(&world.database, "ada@example.com", "imap.example.com").await;
    world.fake.fail_next(Fault::Unauthorized);
    let typed = TurnOn {
        address: Some("https://dav.example.com/".to_owned()),
        password: Some("app-secret".to_owned()),
        ..turn_on(&account)
    };

    let refused = world
        .servers
        .turn_on(&world.database, &world.secrets, &finds(None), typed.clone())
        .await;

    assert_eq!(refused, Err(TurnOnRefusal::Password));
    assert!(servers(&world.database).await.is_empty());
    assert!(world.secrets.is_empty(), "a refused password is not kept");

    world
        .servers
        .turn_on(&world.database, &world.secrets, &finds(None), typed)
        .await
        .expect("turned on");
    assert_eq!(
        world
            .secrets
            .retrieve(&AccountKey::new("ada@example.com#calendar"))
            .await
            .expect("kept")
            .expose(),
        "app-secret"
    );
    assert_eq!(
        servers(&world.database).await[0].url,
        "https://dav.example.com/"
    );
}

#[tokio::test]
async fn an_unknown_provider_is_found_by_discovery_and_a_plain_http_address_is_refused() {
    let world = world().await;
    let account = mail_account(&world.database, "ada@example.org", "mail.example.org").await;
    world
        .secrets
        .store(
            &AccountKey::new("ada@example.org"),
            &Password::new("secret"),
        )
        .await
        .expect("the mail password");
    let plain = TurnOn {
        address: Some("http://dav.example.org/".to_owned()),
        ..turn_on(&account)
    };

    assert_eq!(
        world
            .servers
            .turn_on(&world.database, &world.secrets, &finds(None), plain)
            .await,
        Err(TurnOnRefusal::NotHttps)
    );
    assert_eq!(
        world
            .servers
            .turn_on(
                &world.database,
                &world.secrets,
                &finds(None),
                turn_on(&account)
            )
            .await,
        Err(TurnOnRefusal::NoServer)
    );
    world
        .servers
        .turn_on(
            &world.database,
            &world.secrets,
            &finds(Some("https://dav.example.org/caldav/")),
            turn_on(&account),
        )
        .await
        .expect("found");
    assert_eq!(
        servers(&world.database).await[0].url,
        "https://dav.example.org/caldav/"
    );
}

#[tokio::test(start_paused = true)]
async fn an_account_with_no_preset_and_no_typed_address_syncs_from_discovery() {
    let world = world().await;
    let account = mail_account(&world.database, "ada@example.org", "mail.example.org").await;
    world
        .secrets
        .store(
            &AccountKey::new("ada@example.org"),
            &Password::new("secret"),
        )
        .await
        .expect("the mail password");
    let discovery = finds(Some("https://dav.example.org/caldav/"));

    world
        .servers
        .turn_on(
            &world.database,
            &world.secrets,
            &discovery,
            turn_on(&account),
        )
        .await
        .expect("found");
    let (sink, _events) = postio_core::bridge::event_channel();
    let _polling = calendar_sync::spawn(
        world.database.clone(),
        Arc::new(world.servers).backends(),
        sink,
        true,
        Arc::new(|| jiff::Timestamp::UNIX_EPOCH),
        &tokio::runtime::Handle::current(),
    );
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;

    assert_eq!(discovery.asked.load(Ordering::SeqCst), 1);
    let connection = world.database.connect().await.expect("checkout");
    let mut synced: Vec<String> = CalendarRepository::new(&connection)
        .list()
        .await
        .expect("calendars")
        .into_iter()
        .filter(|calendar| calendar.account == Some(account.id))
        .map(|calendar| calendar.name)
        .collect();
    synced.sort();
    assert_eq!(synced, ["Home", "Work"], "the first round synced them");
}

#[tokio::test]
async fn a_typed_address_wins_over_discovery_which_is_not_asked() {
    let world = world().await;
    let account = mail_account(&world.database, "ada@example.org", "mail.example.org").await;
    let discovery = finds(Some("https://found.example.org/"));
    let typed = TurnOn {
        address: Some("https://typed.example.org/dav/".to_owned()),
        password: Some("secret".to_owned()),
        ..turn_on(&account)
    };

    world
        .servers
        .turn_on(&world.database, &world.secrets, &discovery, typed)
        .await
        .expect("turned on");

    assert_eq!(
        servers(&world.database).await[0].url,
        "https://typed.example.org/dav/"
    );
    assert_eq!(
        discovery.asked.load(Ordering::SeqCst),
        0,
        "nothing leaves the machine for an address the person gave"
    );
}

#[tokio::test]
async fn turning_off_forgets_the_server_its_calendars_and_their_password_but_not_the_mail_s() {
    let world = world().await;
    let account = mail_account(&world.database, "ada@example.com", "imap.example.com").await;
    let mail = AccountKey::new("ada@example.com");
    world
        .secrets
        .store(&mail, &Password::new("mail-secret"))
        .await
        .expect("the mail password");
    world
        .servers
        .turn_on(
            &world.database,
            &world.secrets,
            &finds(None),
            TurnOn {
                address: Some("https://dav.example.com/".to_owned()),
                password: Some("app-secret".to_owned()),
                ..turn_on(&account)
            },
        )
        .await
        .expect("turned on");
    {
        let connection = world.database.connect().await.expect("checkout");
        CalendarRepository::new(&connection)
            .create(&postio_model::calendar::NewCalendar {
                account: Some(account.id),
                href: Some("/home/".to_owned()),
                name: "Home".to_owned(),
                colour: None,
                writable: true,
                schedules: false,
            })
            .await
            .expect("a synced calendar");
    }

    world
        .servers
        .turn_off(&world.database, &world.secrets, account.id)
        .await
        .expect("turned off");

    assert!(servers(&world.database).await.is_empty());
    let connection = world.database.connect().await.expect("checkout");
    let left: Vec<_> = CalendarRepository::new(&connection)
        .list()
        .await
        .expect("calendars")
        .into_iter()
        .filter(|calendar| calendar.account == Some(account.id))
        .collect();
    assert!(left.is_empty(), "{left:?}");
    assert!(
        world
            .secrets
            .retrieve(&AccountKey::new("ada@example.com#calendar"))
            .await
            .is_err(),
        "the calendar password leaves the keyring"
    );
    assert_eq!(
        world.secrets.retrieve(&mail).await.expect("kept").expose(),
        "mail-secret"
    );
    let offer = calendar_servers::offers(&world.database)
        .await
        .expect("offers")
        .into_iter()
        .find(|offer| offer.account == account.id)
        .expect("offered again");
    assert!(!offer.on);
}
