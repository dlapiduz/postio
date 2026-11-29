use std::sync::Arc;

use chrono::{DateTime, TimeZone, Utc};
use postio_account::secret::{AccountKey, SecretStore};
use postio_dav::{CalendarBackend, DavResult, WebdavBackend};
use postio_model::ids::AccountId;
use postio_storage::Store;
use postio_storage::repository::{AccountRepository, CalendarRepository};
use postio_sync::caldav::{Synced, sync_account};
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
        let preset = postio_account::discovery::preset_for_imap_host(&account.incoming.host)
            .and_then(|preset| preset.caldav())
            .and_then(|caldav| caldav.url.clone());
        let Some(url) = typed.or(preset) else {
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
