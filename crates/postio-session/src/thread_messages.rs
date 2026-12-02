//! A conversation's messages as the reader draws them, read from the store only: a body not here is
//! said to be coming, never fetched. Shared by the Mac's thread document and print (#2425).

use postio_model::ids::{AccountId, MessageId};
use postio_storage::Checkout;
use postio_storage::repository::{AccountRepository, MessageRepository};
use postio_ui::reader::thread::ThreadMessage;

#[derive(Debug, Default)]
pub struct Gathered {
    pub messages: Vec<ThreadMessage>,
    /// Per message, what the reader says when its body did not decode cleanly.
    pub caveats: Vec<Option<String>>,
}

/// `rows` are oldest first, each with whether it is a draft; a row the store no longer has is left
/// out. Every message opens, except one whose body has not arrived unless it is the newest.
pub async fn gather(
    connection: &Checkout,
    rows: &[(MessageId, bool)],
    offline: bool,
    now: jiff::ZonedDateTime,
) -> Gathered {
    let repository = MessageRepository::new(connection);
    let accounts = AccountRepository::new(connection);
    let mut own: std::collections::HashMap<AccountId, Vec<String>> =
        std::collections::HashMap::new();
    let newest = rows.last().map(|(id, _)| *id);
    let many = rows.len() > 1;
    let mut gathered = Gathered::default();
    for &(id, draft) in rows {
        let Ok(Some(stored)) = repository.get(id).await else {
            continue;
        };
        if let std::collections::hash_map::Entry::Vacant(slot) = own.entry(stored.account_id) {
            let addresses = match accounts.get(stored.account_id).await {
                Ok(Some(account)) => std::iter::once(account.address.address.to_lowercase())
                    .chain(
                        account
                            .identities
                            .iter()
                            .map(|identity| identity.address.address.to_lowercase()),
                    )
                    .collect(),
                _ => Vec::new(),
            };
            slot.insert(addresses);
        }
        let from = stored.from.first();
        let address = from.map(|from| from.address.clone()).unwrap_or_default();
        let mine = own
            .get(&stored.account_id)
            .is_some_and(|own| own.contains(&address.to_lowercase()));
        let (body, broken) =
            match crate::reading::load_body_or_reason(connection, id, offline).await {
                crate::reading::Body::Ready {
                    body,
                    encoding_problems,
                    ..
                } => (Some(body), encoding_problems),
                _ => (None, false),
            };
        gathered
            .caveats
            .push(postio_ui::reader::document::decode_caveat(broken).map(str::to_owned));
        let absent = body.is_none();
        let latest = newest == Some(id);
        gathered.messages.push(ThreadMessage {
            scope: id.get().to_string(),
            sender: from.and_then(|from| from.name.clone()).unwrap_or_else(|| {
                if address.is_empty() {
                    "Unknown sender".to_owned()
                } else {
                    address.clone()
                }
            }),
            address,
            when: postio_ui::row::timestamp(stored.received_at, now.clone()),
            recipients: postio_ui::reader::header::recipient_line(&stored.to),
            cc: postio_ui::reader::header::recipient_line(&stored.cc),
            preview: stored.preview.clone().unwrap_or_default(),
            expanded: !absent || latest,
            absent,
            latest: latest && many,
            draft,
            mine,
            body: body.unwrap_or_default(),
        });
    }
    gathered
}
