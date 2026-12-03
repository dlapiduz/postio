use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use postio_account::discovery::{
    CalendarProtocol, CalendarRow, CancelToken, DiscoveryTransport, Preset,
};
use postio_account::secret::{AccountKey, Password, SecretError, SecretStore};
use postio_dav::{CalendarBackend, DavError, DavResult, WebdavBackend};
use postio_model::calendar::{CalendarOffer, CalendarServer, OfferKind, TurnOn, TurnOnRefusal};
use postio_model::ids::AccountId;
use postio_model::{Account, AuthMethod};
use postio_storage::Store;
use postio_storage::repository::{AccountRepository, CalendarRepository};

use crate::calendar_sync::Backends;

pub type Connector =
    Arc<dyn Fn(&CalendarServer, &Password) -> DavResult<Arc<dyn CalendarBackend>> + Send + Sync>;

pub fn webdav(server: &CalendarServer, password: &Password) -> DavResult<Arc<dyn CalendarBackend>> {
    Ok(Arc::new(WebdavBackend::new(
        &server.url,
        &server.username,
        password.expose(),
    )?))
}

pub struct CalendarServers {
    connect: Connector,
    held: Mutex<HashMap<AccountId, Arc<dyn CalendarBackend>>>,
}

impl std::fmt::Debug for CalendarServers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CalendarServers").finish_non_exhaustive()
    }
}

impl CalendarServers {
    pub fn new(connect: Connector) -> Self {
        CalendarServers {
            connect,
            held: Mutex::default(),
        }
    }

    pub fn hold(&self, account: AccountId, backend: Arc<dyn CalendarBackend>) {
        self.held
            .lock()
            .expect("never poisoned")
            .insert(account, backend);
    }

    pub fn backends(self: &Arc<Self>) -> Backends {
        let servers = Arc::clone(self);
        Arc::new(move |account| {
            servers
                .held
                .lock()
                .expect("never poisoned")
                .get(&account)
                .cloned()
        })
    }

    pub async fn load(&self, database: &Store, secrets: &dyn SecretStore) -> usize {
        let servers = match database.read().await {
            Ok(connection) => CalendarRepository::new(&connection).servers().await,
            Err(error) => Err(error),
        };
        let servers = match servers {
            Ok(servers) => servers,
            Err(error) => {
                tracing::warn!(%error, "the calendar servers were not read");
                return 0;
            }
        };
        let mut connected = 0;
        for server in servers {
            let Some(account) = account(database, server.account).await else {
                continue;
            };
            let password = match password(secrets, &account).await {
                Ok(password) => password,
                Err(_) => {
                    tracing::warn!(account = server.account.get(), "no calendar password");
                    continue;
                }
            };
            match (self.connect)(&server, &password) {
                Ok(backend) => {
                    self.hold(server.account, backend);
                    connected += 1;
                }
                Err(error) => {
                    tracing::warn!(account = server.account.get(), %error, "calendar server refused");
                }
            }
        }
        connected
    }

    pub async fn turn_on(
        &self,
        database: &Store,
        secrets: &dyn SecretStore,
        discovery: &dyn DiscoveryTransport,
        asked: TurnOn,
    ) -> Result<usize, TurnOnRefusal> {
        let account = account(database, asked.account)
            .await
            .ok_or_else(|| TurnOnRefusal::Store("the account is gone".to_owned()))?;
        let row = preset(&account).and_then(Preset::calendar);
        if row.is_some_and(|row| row.protocol == CalendarProtocol::Google) {
            return Err(TurnOnRefusal::Google);
        }
        let url = server_url(&account, row, asked.address.as_deref(), discovery).await?;
        let server = CalendarServer {
            account: account.id,
            url,
            username: asked
                .username
                .filter(|username| !username.trim().is_empty())
                .unwrap_or_else(|| account.incoming.username.clone()),
        };
        let typed = asked
            .password
            .filter(|password| !password.is_empty())
            .map(Password::new);
        let password = match &typed {
            Some(password) => password.clone(),
            None => password(secrets, &account)
                .await
                .map_err(|_| TurnOnRefusal::NeedsPassword)?,
        };
        let backend = (self.connect)(&server, &password).map_err(refusal)?;
        let found = backend.calendars().await.map_err(refusal)?.len();
        if let Some(typed) = &typed {
            secrets
                .store(&calendar_key(&account), typed)
                .await
                .map_err(|error| TurnOnRefusal::Store(error.to_string()))?;
        }
        let connection = database
            .connect()
            .await
            .map_err(|error| TurnOnRefusal::Store(error.to_string()))?;
        CalendarRepository::new(&connection)
            .set_server(&server)
            .await
            .map_err(|error| TurnOnRefusal::Store(error.to_string()))?;
        self.hold(account.id, backend);
        tracing::info!(account = account.id.get(), found, "calendars turned on");
        Ok(found)
    }
}

impl CalendarServers {
    pub async fn turn_off(
        &self,
        database: &Store,
        secrets: &dyn SecretStore,
        account: AccountId,
    ) -> Result<(), postio_model::listing::StoreError> {
        let failed = |error: postio_storage::Error| {
            postio_model::listing::StoreError::new(error.to_string())
        };
        self.held.lock().expect("never poisoned").remove(&account);
        let connection = database.connect().await.map_err(failed)?;
        CalendarRepository::new(&connection)
            .turn_off(account)
            .await
            .map_err(failed)?;
        if let Some(found) = self::account(database, account).await {
            match secrets.delete(&calendar_key(&found)).await {
                Ok(()) | Err(SecretError::NotFound { .. }) => {}
                Err(error) => {
                    tracing::warn!(account = account.get(), %error, "the calendar password stayed in the keyring")
                }
            }
        }
        tracing::info!(account = account.get(), "calendars turned off");
        Ok(())
    }
}

async fn server_url(
    account: &Account,
    row: Option<&CalendarRow>,
    typed: Option<&str>,
    discovery: &dyn DiscoveryTransport,
) -> Result<String, TurnOnRefusal> {
    if let Some(typed) = typed.map(str::trim).filter(|typed| !typed.is_empty()) {
        return if typed.starts_with("https://") {
            Ok(typed.to_owned())
        } else {
            Err(TurnOnRefusal::NotHttps)
        };
    }
    if let Some(url) = row.and_then(|row| row.url.clone()) {
        return Ok(url);
    }
    let found = discovery
        .caldav(domain(account), &CancelToken::new())
        .await
        .map_err(|_| TurnOnRefusal::Unreachable)?;
    found
        .map(String::from)
        .filter(|url| url.starts_with("https://"))
        .ok_or(TurnOnRefusal::NoServer)
}

fn refusal(error: DavError) -> TurnOnRefusal {
    match error {
        DavError::Unauthorized => TurnOnRefusal::Password,
        DavError::Unreachable(_) => TurnOnRefusal::Unreachable,
        _ => TurnOnRefusal::Refused,
    }
}

fn domain(account: &Account) -> &str {
    account
        .address
        .address
        .rsplit_once('@')
        .map_or("", |(_, domain)| domain)
}

fn preset(account: &Account) -> Option<&'static Preset> {
    postio_account::discovery::preset_for_imap_host(&account.incoming.host)
        .or_else(|| postio_account::discovery::preset_for_domain(domain(account)))
}

fn calendar_key(account: &Account) -> AccountKey {
    AccountKey::new(format!("{}#calendar", account.address.address))
}

fn mail_password_serves(account: &Account) -> bool {
    matches!(account.auth, AuthMethod::Password | AuthMethod::AppPassword)
}

async fn password(secrets: &dyn SecretStore, account: &Account) -> Result<Password, SecretError> {
    match secrets.retrieve(&calendar_key(account)).await {
        Err(SecretError::NotFound { .. }) if mail_password_serves(account) => {
            secrets
                .retrieve(&AccountKey::new(account.address.address.clone()))
                .await
        }
        found => found,
    }
}

async fn account(database: &Store, id: AccountId) -> Option<Account> {
    let connection = database.read().await.ok()?;
    AccountRepository::new(&connection).get(id).await.ok()?
}

pub async fn offers(database: &Store) -> Result<Vec<CalendarOffer>, postio_storage::Error> {
    let connection = database.read().await?;
    let calendars = CalendarRepository::new(&connection);
    let mut on: Vec<AccountId> = calendars
        .servers()
        .await?
        .into_iter()
        .map(|server| server.account)
        .collect();
    on.extend(
        calendars
            .list()
            .await?
            .into_iter()
            .filter_map(|calendar| calendar.account),
    );
    let accounts = AccountRepository::new(&connection).list_enabled().await?;
    Ok(accounts
        .into_iter()
        .map(|account| {
            let preset = preset(&account);
            let row = preset.and_then(Preset::calendar);
            CalendarOffer {
                account: account.id,
                address: account.address.address.clone(),
                username: account.incoming.username.clone(),
                provider: preset.map(|preset| preset.display_name().to_owned()),
                kind: match row {
                    Some(row) if row.protocol == CalendarProtocol::Google => OfferKind::Google,
                    Some(row) if row.url.is_some() => OfferKind::KnownServer,
                    _ => OfferKind::Discovered,
                },
                password_help: preset
                    .filter(|preset| preset.requires_app_password())
                    .and_then(|preset| preset.password_help_url().map(str::to_owned)),
                mail_password_serves: mail_password_serves(&account),
                on: on.contains(&account.id),
            }
        })
        .collect())
}
