use postio_model::ids::{MessageId, ThreadId};

use super::to_millis;

use crate::error::Result;
use crate::sql::{self, RowExt as _, bind};
use crate::store::Connection;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Watch {
    FollowUp,
    Scam,
    Gist,
}

impl Watch {
    const fn as_str(self) -> &'static str {
        match self {
            Watch::FollowUp => "follow_up",
            Watch::Scam => "scam",
            Watch::Gist => "gist",
        }
    }
}

const OWED_SENT: &str = "SELECT m.id FROM messages m JOIN mailboxes b ON b.id = m.mailbox_id
      WHERE b.role = 'sent' AND m.sort_at >= ?2 AND m.deleted_locally = 0
        AND NOT EXISTS (SELECT 1 FROM watch_checked c
                         WHERE c.message_id = m.id AND c.watch = ?1)
      ORDER BY m.sort_at DESC, m.id DESC
      LIMIT ?3";

const OWED_RECEIVED: &str = "SELECT m.id FROM messages m JOIN mailboxes b ON b.id = m.mailbox_id
      WHERE b.role = 'inbox' AND m.sort_at >= ?2 AND m.deleted_locally = 0
        AND m.body_state IN ('partial', 'full')
        AND NOT EXISTS (SELECT 1 FROM watch_checked c
                         WHERE c.message_id = m.id AND c.watch = ?1)
      ORDER BY m.sort_at DESC, m.id DESC
      LIMIT ?3";

#[derive(Debug)]
pub struct WatchRepository<'a> {
    connection: &'a Connection,
}

impl<'a> WatchRepository<'a> {
    pub fn new(connection: &'a Connection) -> Self {
        Self { connection }
    }

    /// Messages the background pass has not yet looked at for `watch`, newest first, from `since`
    /// on. One statement walking the mailbox's list index, each record a key lookup.
    pub async fn owed(
        &self,
        watch: Watch,
        since: jiff::Timestamp,
        limit: u32,
    ) -> Result<Vec<MessageId>> {
        sql::all(
            self.connection,
            Self::explain_owed(watch),
            bind![watch.as_str(), to_millis(since), i64::from(limit)],
            |row| Ok(MessageId::new(row.col(0)?)),
        )
        .await
    }

    pub fn explain_owed(watch: Watch) -> &'static str {
        match watch {
            Watch::FollowUp => OWED_SENT,
            Watch::Scam | Watch::Gist => OWED_RECEIVED,
        }
    }

    /// Whether someone else has written in `thread` since `message`: any mail past it that is not
    /// the person's own, a draft, junk or trash.
    pub async fn answered(&self, thread: ThreadId, message: MessageId) -> Result<bool> {
        let found: Option<i64> = sql::first(
            self.connection,
            "SELECT m.id FROM messages m JOIN mailboxes b ON b.id = m.mailbox_id
              WHERE m.thread_id = ?1 AND m.id > ?2 AND m.deleted_locally = 0
                AND b.role NOT IN ('sent', 'drafts', 'outbox', 'junk', 'trash')
              LIMIT 1",
            bind![thread.get(), message.get()],
            |row| row.col(0),
        )
        .await?;
        Ok(found.is_some())
    }

    pub async fn checked(
        &self,
        messages: &[MessageId],
        watch: Watch,
        at: jiff::Timestamp,
    ) -> Result<()> {
        for message in messages {
            sql::execute(
                self.connection,
                "INSERT INTO watch_checked (message_id, watch, checked_at) VALUES (?1, ?2, ?3)
                   ON CONFLICT (message_id, watch) DO NOTHING",
                bind![message.get(), watch.as_str(), to_millis(at)],
            )
            .await?;
        }
        Ok(())
    }

    /// Kept once per message: a dismissed warning is not made again.
    pub async fn warn(&self, message: MessageId, quote: &str, at: jiff::Timestamp) -> Result<()> {
        sql::execute(
            self.connection,
            "INSERT INTO message_warnings (message_id, quote, warned_at) VALUES (?1, ?2, ?3)
               ON CONFLICT (message_id) DO NOTHING",
            bind![message.get(), quote, to_millis(at)],
        )
        .await?;
        Ok(())
    }

    /// The quoted sentence, unless the person dismissed the warning.
    pub async fn warning(&self, message: MessageId) -> Result<Option<String>> {
        sql::first(
            self.connection,
            "SELECT quote FROM message_warnings WHERE message_id = ?1 AND dismissed_at IS NULL",
            [message.get()],
            |row| row.col(0),
        )
        .await
    }

    pub async fn dismiss(&self, message: MessageId, at: jiff::Timestamp) -> Result<()> {
        sql::execute(
            self.connection,
            "UPDATE message_warnings SET dismissed_at = ?2 WHERE message_id = ?1",
            bind![message.get(), to_millis(at)],
        )
        .await?;
        Ok(())
    }

    pub async fn keep_gist(
        &self,
        message: MessageId,
        gist: &str,
        quote: &str,
        at: jiff::Timestamp,
    ) -> Result<()> {
        sql::execute(
            self.connection,
            "INSERT INTO message_gists (message_id, gist, quote, made_at) VALUES (?1, ?2, ?3, ?4)
               ON CONFLICT (message_id) DO UPDATE SET gist = excluded.gist, quote = excluded.quote",
            bind![message.get(), gist, quote, to_millis(at)],
        )
        .await?;
        Ok(())
    }

    /// Gone with the switch, so no row reads a line the person turned off. Returns how many went.
    pub async fn forget_gists(&self) -> Result<u64> {
        sql::execute(self.connection, "DELETE FROM message_gists", ()).await
    }

    pub async fn any_gist(&self) -> Result<bool> {
        let found: Option<i64> = sql::first(
            self.connection,
            "SELECT message_id FROM message_gists LIMIT 1",
            (),
            |row| row.col(0),
        )
        .await?;
        Ok(found.is_some())
    }

    pub async fn gist(&self, message: MessageId) -> Result<Option<String>> {
        sql::first(
            self.connection,
            "SELECT gist FROM message_gists WHERE message_id = ?1",
            [message.get()],
            |row| row.col(0),
        )
        .await
    }
}
