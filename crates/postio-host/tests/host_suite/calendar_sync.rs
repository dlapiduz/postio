use std::sync::{Arc, Mutex};

use chrono::{DateTime, TimeZone, Utc};
use postio_account::secret::{AccountKey, MemorySecretStore, Password, SecretStore};
use postio_dav::{CalendarBackend, DavResult, FakeCalendars};
use postio_model::calendar::AgendaAnchor;
use postio_model::egress::EgressSubsystem;
use postio_model::{Account, EmailAddress};
use postio_session::calendar_sync::{Connector, sync_all};
use postio_storage::Store;
use postio_storage::repository::{AccountRepository, CalendarRepository, EgressLogRepository};
use postio_storage::test_support;

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 23, 9, 0, 0).unwrap()
}

const STANDUP: &[u8] = b"BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//t//EN\r\nBEGIN:VEVENT\r\n\
UID:standup@example.com\r\nDTSTAMP:20260101T000000Z\r\nDTSTART:20261123T100000Z\r\n\
DURATION:PT30M\r\nSUMMARY:Standup\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

#[derive(Default)]
struct Dialled {
    fake: Arc<FakeCalendars>,
    asked: Mutex<Vec<(String, String, String)>>,
}

impl Connector for Dialled {
    fn connect(&self, url: &str, user: &str, secret: &str) -> DavResult<Arc<dyn CalendarBackend>> {
        self.asked
            .lock()
            .unwrap()
            .push((url.to_owned(), user.to_owned(), secret.to_owned()));
        Ok(self.fake.clone())
    }
}

async fn account(database: &Store, address: &str, oauth: bool) -> Account {
    let connection = database.connect().await.expect("checkout");
    let mut account = Account::new("Ada", EmailAddress::new(Some("Ada"), address));
    account.incoming.host = "imap.example.com".to_owned();
    account.incoming.username = address.to_owned();
    account.outgoing.host = "smtp.example.com".to_owned();
    if oauth {
        account.oauth = Some(postio_model::account::OAuthConfig {
            client_id: "client".to_owned(),
            token_url: "https://auth.example.com/token".to_owned(),
            authorize_url: "https://auth.example.com/authorize".to_owned(),
            scopes: "mail".to_owned(),
            refresh_token_lifetime_days: None,
        });
    }
    AccountRepository::new(&connection)
        .create(&mut account)
        .await
        .expect("an account");
    account
}

#[tokio::test]
async fn an_account_turned_on_syncs_its_calendars_with_its_own_password() {
    let database = test_support::memory().await;
    let typed = account(&database, "ada@example.com", false).await;
    let unaddressed = account(&database, "ines@example.com", false).await;
    let browser = account(&database, "lena@example.com", true).await;
    let secrets = MemorySecretStore::new();
    secrets
        .store(
            &AccountKey::new("ada@example.com".to_owned()),
            &Password::new("app-password"),
        )
        .await
        .expect("a password");
    {
        let connection = database.connect().await.expect("checkout");
        let calendars = CalendarRepository::new(&connection);
        calendars
            .turn_on(typed.id, Some("https://dav.example.com/"))
            .await
            .expect("on");
        calendars.turn_on(unaddressed.id, None).await.expect("on");
        calendars
            .turn_on(browser.id, Some("https://dav.example.com/"))
            .await
            .expect("on");
    }
    let dialled = Dialled::default();
    dialled.fake.calendar("work", "Work", true);
    dialled.fake.store("work", "standup.ics", STANDUP, None);

    let synced = sync_all(&database, &secrets, &dialled, now(), &Utc).await;

    assert_eq!(
        *dialled.asked.lock().unwrap(),
        vec![(
            "https://dav.example.com/".to_owned(),
            "ada@example.com".to_owned(),
            "app-password".to_owned()
        )],
        "only the account with an address and a password dials; one signing in through the \
         browser waits for its own token"
    );
    assert_eq!(synced.fetched, 1);
    let connection = database.connect().await.expect("checkout");
    let agenda = CalendarRepository::new(&connection)
        .agenda(AgendaAnchor::From(now()), 10)
        .await
        .expect("agenda");
    assert_eq!(
        agenda
            .iter()
            .map(|entry| entry.title.as_str())
            .collect::<Vec<_>>(),
        ["Standup"]
    );
    let logged = EgressLogRepository::new(&connection)
        .recent(10)
        .await
        .expect("the log");
    assert!(
        !logged.is_empty()
            && logged.iter().all(
                |row| row.subsystem == EgressSubsystem::Caldav && row.account == Some(typed.id)
            ),
        "{logged:?}"
    );
}

fn soon(uid: &str, title: &str, hours: i64) -> Vec<u8> {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//t//EN\r\nBEGIN:VEVENT\r\nUID:{uid}\r\n\
         DTSTAMP:20260101T000000Z\r\nDTSTART:{}\r\nDURATION:PT30M\r\nSUMMARY:{title}\r\n\
         END:VEVENT\r\nEND:VCALENDAR\r\n",
        (Utc::now() + chrono::Duration::hours(hours)).format("%Y%m%dT%H%M%SZ")
    )
    .into_bytes()
}

fn titles(rt: &tokio::runtime::Runtime, database: &Store) -> Vec<String> {
    rt.block_on(async {
        let connection = database.connect().await.expect("checkout");
        CalendarRepository::new(&connection)
            .agenda(
                AgendaAnchor::From(Utc::now() - chrono::Duration::hours(1)),
                10,
            )
            .await
            .expect("agenda")
            .into_iter()
            .map(|entry| entry.title)
            .collect()
    })
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline =
        std::time::Instant::now() + postio_test_support::scaled(std::time::Duration::from_secs(30));
    while !done() {
        assert!(std::time::Instant::now() < deadline, "{what}");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn the_idle_passes_sync_turned_on_calendars_and_a_change_syncs_again() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let database = rt.block_on(test_support::memory());
    let secrets = Arc::new(MemorySecretStore::new());
    rt.block_on(async {
        let ada = account(&database, "ada@example.com", false).await;
        secrets
            .store(
                &AccountKey::new("ada@example.com".to_owned()),
                &Password::new("app-password"),
            )
            .await
            .expect("a password");
        let connection = database.connect().await.expect("checkout");
        CalendarRepository::new(&connection)
            .turn_on(ada.id, Some("https://dav.example.com/"))
            .await
            .expect("on");
    });
    let dialled = Arc::new(Dialled::default());
    dialled.fake.calendar("work", "Work", true);
    dialled
        .fake
        .store("work", "standup.ics", &soon("standup", "Standup", 2), None);
    let directory = tempfile::tempdir().expect("a blob directory");
    let blobs =
        postio_storage::BlobStore::open(directory.path().to_path_buf(), &test_support::blob_keys())
            .expect("blobs");
    let host = postio_host::Host::start(database.clone(), blobs, {
        let (secrets, dialled) = (secrets.clone(), dialled.clone());
        move |wiring| postio_session::Wiring {
            secrets,
            calendars: dialled,
            ..wiring
        }
    })
    .expect("a host");

    host.start_idle_passes();
    until("the first pass never brought the server's event", || {
        titles(&rt, &database) == ["Standup"]
    });

    dialled
        .fake
        .store("work", "review.ics", &soon("review", "Review", 3), None);
    host.wiring()
        .events
        .emit(postio_core::Event::CalendarChanged);
    until("a calendar change did not sync again", || {
        titles(&rt, &database) == ["Standup", "Review"]
    });
}
