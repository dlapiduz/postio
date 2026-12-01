//! Where Focus's list was at quit (#2424): one settings key, checked against the store on read.

use postio_model::listing::StoreError;
use postio_model::{FocusScope, LastPlace, ListScope, Resumed};
use postio_storage::Store;
use postio_storage::repository::{
    AccountRepository, LabelRepository, MailboxRepository, SettingsRepository,
};
use postio_storage::store::Connection;

const KEY: &str = "focus.place";

fn failed(error: impl std::fmt::Display) -> StoreError {
    tracing::warn!(%error, "the last place could not be read or kept");
    StoreError::new("Could not read where Focus was left")
}

/// `None` when nothing was kept or what was kept is gone: the caller opens the Inbox.
pub async fn last_place(database: &Store) -> Result<Option<Resumed>, StoreError> {
    let connection = database.read().await.map_err(failed)?;
    let stored = SettingsRepository::new(&connection)
        .get(KEY)
        .await
        .map_err(failed)?;
    let Some(place) = stored.and_then(|text| serde_json::from_str::<LastPlace>(&text).ok()) else {
        return Ok(None);
    };
    resolve(&connection, place).await.map_err(failed)
}

async fn resolve(
    connection: &Connection,
    place: LastPlace,
) -> postio_storage::Result<Option<Resumed>> {
    let scope = match place {
        LastPlace::SavedSearch(key) => return Ok(Some(Resumed::SavedSearch(key))),
        LastPlace::Label(id) => {
            return Ok(LabelRepository::new(connection)
                .get(id)
                .await?
                .map(|label| Resumed::Label {
                    id,
                    name: label.name,
                }));
        }
        LastPlace::Scope(scope) => scope,
    };
    let name = match scope {
        ListScope::Focus(FocusScope::Inbox) => Some("Inbox".to_owned()),
        ListScope::Focus(FocusScope::Flagged) => Some("Flagged".to_owned()),
        ListScope::Focus(FocusScope::Snoozed) => Some("Snoozed".to_owned()),
        ListScope::Mailbox(id) => match MailboxRepository::new(connection).get(id).await? {
            Some(mailbox) if enabled(connection, mailbox.account_id).await? => {
                Some(postio_ui::places::place_name(&mailbox))
            }
            _ => None,
        },
        ListScope::Outbox(account) => enabled(connection, account)
            .await?
            .then(|| postio_ui::places::OUTBOX.to_owned()),
        _ => None,
    };
    Ok(name.map(|name| Resumed::Scope { scope, name }))
}

async fn enabled(
    connection: &Connection,
    account: postio_model::AccountId,
) -> postio_storage::Result<bool> {
    Ok(AccountRepository::new(connection)
        .get(account)
        .await?
        .is_some_and(|account| account.enabled))
}

pub async fn set_last_place(database: &Store, place: LastPlace) -> Result<(), StoreError> {
    let connection = database.connect().await.map_err(failed)?;
    let text = serde_json::to_string(&place).map_err(failed)?;
    SettingsRepository::new(&connection)
        .set(KEY, &text)
        .await
        .map_err(failed)
}
