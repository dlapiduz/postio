use postio_model::embedding::EmbeddingProgress;
use postio_model::ids::{AccountId, MessageId};

use crate::error::Result;
use crate::sql::{self, RowExt as _, bind};
use crate::store::Connection;

/// What the settings keep: one model id exactly, or every id that begins with a family prefix
/// (one model per language, `macos27-sentence-` and a language).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept<'a> {
    Model(&'a str),
    Family(&'a str),
}

const SKIPPED: &str = "\u{1f}skipped";

impl Kept<'_> {
    fn prefix(&self) -> &str {
        match self {
            Kept::Model(model) | Kept::Family(model) => model,
        }
    }

    fn exact(&self) -> bool {
        matches!(self, Kept::Model(_))
    }
}

#[derive(Debug)]
pub struct EmbeddingRepository<'a> {
    connection: &'a Connection,
}

fn literal(vector: &[f32]) -> String {
    let numbers: Vec<String> = vector.iter().map(f32::to_string).collect();
    format!("[{}]", numbers.join(","))
}

impl<'a> EmbeddingRepository<'a> {
    pub fn new(connection: &'a Connection) -> Self {
        Self { connection }
    }

    pub async fn store(&self, message: MessageId, model: &str, vector: &[f32]) -> Result<()> {
        sql::execute(
            self.connection,
            "INSERT INTO message_embeddings (message_id, model, embedding)
                  VALUES (?1, ?2, vector8(?3))
             ON CONFLICT (message_id)
               DO UPDATE SET model = excluded.model, embedding = excluded.embedding",
            bind![message.get(), model, literal(vector)],
        )
        .await?;
        Ok(())
    }

    pub async fn store_skipped(&self, message: MessageId, kept: Kept<'_>) -> Result<()> {
        sql::execute(
            self.connection,
            "INSERT INTO message_embeddings (message_id, model, embedding)
                  VALUES (?1, ?2, x'')
             ON CONFLICT (message_id)
               DO UPDATE SET model = excluded.model, embedding = excluded.embedding",
            bind![message.get(), format!("{}{SKIPPED}", kept.prefix())],
        )
        .await?;
        Ok(())
    }

    /// Nearest first. The scan costs the whole table (R3), so the caller gates it by
    /// [`count`](Self::count).
    pub async fn nearest(&self, query: &[f32], model: &str, limit: u32) -> Result<Vec<MessageId>> {
        sql::all(
            self.connection,
            "SELECT message_id FROM message_embeddings WHERE model = ?2
              ORDER BY vector_distance_cos(embedding, vector8(?1)) LIMIT ?3",
            bind![literal(query), model, i64::from(limit)],
            |row| Ok(MessageId::new(row.col(0)?)),
        )
        .await
    }

    /// The nearest message of each other thread, nearest thread first, by the vector this message
    /// already has. Empty when it has none. Costs the whole table, so the caller gates it as for
    /// [`nearest`](Self::nearest).
    pub async fn nearest_threads(&self, message: MessageId, limit: u32) -> Result<Vec<MessageId>> {
        let reach = i64::from(limit).saturating_mul(4);
        let rows: Vec<(MessageId, Option<i64>)> = sql::all(
            self.connection,
            "SELECT e.message_id, m.thread_id
               FROM message_embeddings e JOIN messages m ON m.id = e.message_id
              WHERE e.model = (SELECT model FROM message_embeddings WHERE message_id = ?1)
                AND e.message_id <> ?1 AND m.deleted_locally = 0
                AND e.model NOT LIKE '%' || ?3
                AND m.thread_id IS NOT (SELECT thread_id FROM messages WHERE id = ?1)
              ORDER BY vector_distance_cos(e.embedding,
                         (SELECT embedding FROM message_embeddings WHERE message_id = ?1))
              LIMIT ?2",
            bind![message.get(), reach, SKIPPED],
            |row| Ok((MessageId::new(row.col(0)?), row.col(1)?)),
        )
        .await?;
        let mut seen = std::collections::HashSet::new();
        Ok(rows
            .into_iter()
            .filter(|(_, thread)| thread.is_none_or(|thread| seen.insert(thread)))
            .map(|(id, _)| id)
            .take(limit as usize)
            .collect())
    }

    pub async fn model_of(&self, message: MessageId) -> Result<Option<String>> {
        sql::first(
            self.connection,
            "SELECT model FROM message_embeddings WHERE message_id = ?1",
            [message.get()],
            |row| row.col(0),
        )
        .await
    }

    pub async fn count(&self, model: &str) -> Result<u64> {
        let count: i64 = sql::scalar(
            self.connection,
            "SELECT count(*) FROM message_embeddings WHERE model = ?1",
            [model],
        )
        .await?;
        Ok(u64::try_from(count).unwrap_or_default())
    }

    pub async fn holds_at_most(&self, model: &str, cap: u64) -> Result<bool> {
        let counted: i64 = sql::scalar(
            self.connection,
            "SELECT count(*) FROM (SELECT 1 FROM message_embeddings WHERE model = ?1 LIMIT ?2)",
            bind![
                model,
                i64::try_from(cap.saturating_add(1)).unwrap_or(i64::MAX)
            ],
        )
        .await?;
        Ok(u64::try_from(counted).unwrap_or_default() <= cap)
    }

    /// Messages whose body is here and that have no vector, newest first.
    pub async fn unembedded(&self, account: AccountId, limit: u32) -> Result<Vec<MessageId>> {
        sql::all(
            self.connection,
            "SELECT m.id FROM messages m
              WHERE m.account_id = ?1 AND m.body_state = 'full' AND m.deleted_locally = 0
                AND NOT EXISTS (SELECT 1 FROM message_embeddings e WHERE e.message_id = m.id)
              ORDER BY m.sort_at DESC, m.id DESC LIMIT ?2",
            bind![account.get(), i64::from(limit)],
            |row| Ok(MessageId::new(row.col(0)?)),
        )
        .await
    }

    pub async fn progress(&self, account: AccountId) -> Result<EmbeddingProgress> {
        let embedded: i64 = sql::scalar(
            self.connection,
            "SELECT count(*) FROM message_embeddings e
               JOIN messages m ON m.id = e.message_id WHERE m.account_id = ?1",
            [account.get()],
        )
        .await?;
        let total: i64 = sql::scalar(
            self.connection,
            "SELECT coalesce(sum(total_count), 0) FROM mailboxes WHERE account_id = ?1",
            [account.get()],
        )
        .await?;
        Ok(EmbeddingProgress {
            embedded: u64::try_from(embedded).unwrap_or_default(),
            total: u64::try_from(total).unwrap_or_default(),
        })
    }

    /// `None` asks whether any vector exists at all.
    pub async fn any_stale(&self, kept: Option<Kept<'_>>) -> Result<bool> {
        let found: Option<i64> = sql::first(
            self.connection,
            &format!("SELECT 1 FROM message_embeddings WHERE {} LIMIT 1", stale()),
            bind![
                kept.map(|kept| kept.prefix().to_owned()),
                i64::from(kept.is_some_and(|kept| kept.exact()))
            ],
            |row| row.col(0),
        )
        .await?;
        Ok(found.is_some())
    }

    /// `None` deletes every vector (the switch is off).
    pub async fn delete_stale(&self, kept: Option<Kept<'_>>) -> Result<u64> {
        let gone = sql::execute(
            self.connection,
            &format!("DELETE FROM message_embeddings WHERE {}", stale()),
            bind![
                kept.map(|kept| kept.prefix().to_owned()),
                i64::from(kept.is_some_and(|kept| kept.exact()))
            ],
        )
        .await?;
        Ok(gone)
    }
}

fn stale() -> String {
    format!(
        "(?1 IS NULL
          OR CASE WHEN ?2 THEN model <> ?1 AND model <> ?1 || '{SKIPPED}'
                  ELSE substr(model, 1, length(?1)) <> ?1 END)"
    )
}
