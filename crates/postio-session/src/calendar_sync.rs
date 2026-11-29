use std::collections::HashMap;
use std::sync::Arc;

use chrono::{DateTime, TimeZone, Utc};
use postio_account::secret::{AccountKey, SecretStore};
use postio_dav::{CalendarBackend, DavResult, WebdavBackend};
use postio_model::Account;
use postio_model::calendar::{
    Calendar, CalendarAccount, CalendarChoice, CalendarSetting, CalendarSettings,
};
use postio_model::ids::AccountId;
use postio_model::listing::StoreError;
use postio_storage::Store;
use postio_storage::repository::{AccountRepository, CalendarRepository};
use postio_sync::caldav::{Synced, sync_account};
use postio_sync::calendar::failed;

pub trait Connector: Send + Sync {
    fn connect(&self, url: &str, user: &str, secret: &str) -> DavResult<Arc<dyn CalendarBackend>>;
}

#[derive(Debug, Default)]
pub struct Webdav;

impl Connector for Webdav {
    fn connect(&self, url: &str, user: &str, secret: &str) -> DavResult<Arc<dyn CalendarBackend>> {
        Ok(Arc::new(WebdavBackend::new(url, user, secret)?))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Target {
    account: AccountId,
    url: String,
    user: String,
    key: AccountKey,
}
async fn targets(database: &Store) -> Vec<Target> {
    let Ok(connection) = database.connect().await else {
        return Vec::new();
    };
    let turned_on = match CalendarRepository::new(&connection).synced_accounts().await {
        Ok(turned_on) => turned_on,
        Err(error) => {
            tracing::warn!(%error, "could not read which calendars sync");
            return Vec::new();
        }
    };
    let accounts = AccountRepository::new(&connection);
    let mut targets = Vec::new();
    for (id, typed) in turned_on {
        let Ok(Some(account)) = accounts.get(id).await else {
            continue;
        };
        if account.oauth.is_some() {
            tracing::debug!(
                account = id.get(),
                "calendars wait for a browser sign-in's token (#2255)"
            );
            continue;
        }
        let Some(url) = typed.or_else(|| preset_address(&account)) else {
            tracing::debug!(
                account = id.get(),
                "no calendar address for this account (#2256)"
            );
            continue;
        };
        targets.push(Target {
            account: id,
            url,
            user: account.incoming.username.clone(),
            key: AccountKey::new(account.address.address.clone()),
        });
    }
    targets
}
pub async fn sync_all<Z: TimeZone + Sync>(
    database: &Store,
    secrets: &dyn SecretStore,
    connector: &dyn Connector,
    now: DateTime<Utc>,
    zone: &Z,
) -> Synced {
    let mut total = Synced::default();
    for target in targets(database).await {
        let secret = match secrets.retrieve(&target.key).await {
            Ok(secret) => secret,
            Err(error) => {
                tracing::warn!(account = target.account.get(), %error, "no password for calendars");
                continue;
            }
        };
        let backend = match connector.connect(&target.url, &target.user, secret.expose()) {
            Ok(backend) => backend,
            Err(error) => {
                tracing::warn!(account = target.account.get(), %error, "calendar address refused");
                continue;
            }
        };
        if let Ok(synced) =
            sync_account(database, backend.as_ref(), target.account, now, zone).await
        {
            total.fetched += synced.fetched;
            total.removed += synced.removed;
            total.sent += synced.sent;
            total.conflicts += synced.conflicts;
            total.failed += synced.failed;
        }
    }
    total
}

fn preset_address(account: &Account) -> Option<String> {
    postio_account::discovery::preset_for_imap_host(&account.incoming.host)
        .and_then(|preset| preset.caldav())
        .and_then(|caldav| caldav.url.clone())
}

fn choice(calendar: &Calendar) -> CalendarChoice {
    CalendarChoice {
        id: calendar.id,
        name: calendar.name.clone(),
        shown: calendar.shown,
        minutes_before: calendar.default_alarm_minutes,
        error: calendar.error.clone(),
    }
}

pub const HTTPS_ONLY: &str = "A calendar address starts with https://";

pub async fn calendar_settings(database: &Store) -> Result<CalendarSettings, StoreError> {
    let connection = database.connect().await.map_err(failed)?;
    let calendars = CalendarRepository::new(&connection);
    let turned_on: HashMap<AccountId, Option<String>> = calendars
        .synced_accounts()
        .await
        .map_err(failed)?
        .into_iter()
        .collect();
    let all = calendars.list().await.map_err(failed)?;
    let local = all
        .iter()
        .find(|calendar| calendar.account.is_none())
        .map(choice)
        .ok_or_else(|| failed("no On this computer"))?;
    let accounts = AccountRepository::new(&connection)
        .list()
        .await
        .map_err(failed)?
        .into_iter()
        .map(|account| CalendarAccount {
            account: account.id,
            address: account.address.address.clone(),
            on: turned_on.contains_key(&account.id),
            typed: turned_on.get(&account.id).cloned().flatten(),
            preset_address: preset_address(&account).is_some(),
            waits_for_browser_sign_in: account.oauth.is_some(),
            calendars: all
                .iter()
                .filter(|calendar| calendar.account == Some(account.id))
                .map(choice)
                .collect(),
        })
        .collect();
    Ok(CalendarSettings { local, accounts })
}

pub async fn set_calendar(
    database: &Store,
    setting: CalendarSetting,
) -> Result<CalendarSettings, StoreError> {
    {
        let connection = database.connect().await.map_err(failed)?;
        let calendars = CalendarRepository::new(&connection);
        match &setting {
            CalendarSetting::TurnOn { account, typed } => {
                let typed = typed
                    .as_deref()
                    .map(str::trim)
                    .filter(|typed| !typed.is_empty());
                if typed.is_some_and(|typed| {
                    url::Url::parse(typed).map_or(true, |url| url.scheme() != "https")
                }) {
                    return Err(StoreError::new(HTTPS_ONLY));
                }
                calendars.turn_on(*account, typed).await
            }
            CalendarSetting::TurnOff(account) => calendars.turn_off(*account).await,
            CalendarSetting::Show { calendar, shown } => {
                calendars.set_shown(*calendar, *shown).await
            }
            CalendarSetting::Remind { calendar, minutes } => {
                calendars.set_default_alarm(*calendar, *minutes).await
            }
        }
        .map_err(failed)?;
    }
    calendar_settings(database).await
}

pub(crate) async fn server_of(
    connection: &postio_storage::Connection,
    calendar: postio_model::ids::CalendarId,
) -> Option<String> {
    let calendars = CalendarRepository::new(connection);
    let account = calendars
        .list()
        .await
        .ok()?
        .into_iter()
        .find(|each| each.id == calendar)?
        .account?;
    let typed = calendars
        .synced_accounts()
        .await
        .ok()?
        .into_iter()
        .find(|(id, _)| *id == account)
        .and_then(|(_, typed)| typed);
    let account = AccountRepository::new(connection)
        .get(account)
        .await
        .ok()??;
    let address = typed.or_else(|| preset_address(&account))?;
    url::Url::parse(&address)
        .ok()?
        .host_str()
        .map(str::to_owned)
}
