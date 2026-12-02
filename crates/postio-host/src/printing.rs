//! What a printed conversation holds, read from the store only (#2425).

use postio_model::MessageId;
use postio_model::listing::StoreError;
use postio_storage::Store;
use postio_storage::repository::{MessageRepository, ThreadOrder, ThreadRepository};

pub use postio_client::protocol::PrintMessages;

pub async fn messages(database: &Store, message: MessageId) -> Result<PrintMessages, StoreError> {
    let connection = database.connect().await.map_err(StoreError::from)?;
    let Some(stored) = MessageRepository::new(&connection)
        .get(message)
        .await
        .map_err(StoreError::from)?
    else {
        return Ok(PrintMessages::default());
    };
    let rows: Vec<(MessageId, bool)> = match stored.thread_id {
        Some(thread) => ThreadRepository::new(&connection)
            .messages(thread, ThreadOrder::Oldest)
            .await
            .map_err(StoreError::from)?
            .into_iter()
            .map(|row| (row.id, row.is_draft()))
            .collect(),
        None => vec![(message, false)],
    };
    let gathered = postio_session::thread_messages::gather(
        &connection,
        &rows,
        false,
        jiff::ZonedDateTime::now(),
    )
    .await;
    Ok(PrintMessages {
        subject: stored.subject.unwrap_or_default(),
        messages: gathered.messages,
    })
}
