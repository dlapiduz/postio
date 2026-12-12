use postio_model::calendar::{
    AgendaAnchor, AgendaCursor, AgendaEntry, Calendar, CalendarDefault, CalendarMark,
    CalendarServer, CalendarSync, EventStatus, NewCalendar, QueuedChange, QueuedKind,
    RangeOccurrence,
};
use postio_model::ids::{AccountId, CalendarId, EventChangeId, EventId, MessageId};
use turso::Row;

use super::{from_millis, to_millis};
use crate::error::Result;
use crate::sql::{self, Bind as _, RowExt as _, bind};
use crate::store::Connection;

#[derive(Debug)]
pub struct CalendarRepository<'a> {
    connection: &'a Connection,
}

const COLUMNS: &str = "id, account_id, href, name, colour, writable, shown, schedules, default_alarm_minutes, default_for";

impl<'a> CalendarRepository<'a> {
    pub fn new(connection: &'a Connection) -> Self {
        Self { connection }
    }

    pub async fn local(&self) -> Result<Calendar> {
        sql::one(
            self.connection,
            &format!(
                "SELECT {COLUMNS} FROM calendars WHERE account_id IS NULL ORDER BY id LIMIT 1"
            ),
            (),
            read_calendar,
        )
        .await
    }

    pub async fn list(&self) -> Result<Vec<Calendar>> {
        sql::all(
            self.connection,
            &format!("SELECT {COLUMNS} FROM calendars ORDER BY account_id IS NOT NULL, id"),
            (),
            read_calendar,
        )
        .await
    }

    pub async fn create(&self, calendar: &NewCalendar) -> Result<CalendarId> {
        sql::execute(
            self.connection,
            "INSERT INTO calendars (account_id, href, name, colour, writable, schedules)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            bind![
                calendar.account.map(AccountId::get),
                calendar.href.clone(),
                calendar.name.clone(),
                calendar.colour.clone(),
                calendar.writable,
                calendar.schedules,
            ],
        )
        .await?;
        Ok(CalendarId::new(self.connection.last_insert_rowid()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredEvent {
    pub calendar: CalendarId,
    pub uid: String,
    pub href: Option<String>,
    pub etag: Option<String>,
    pub object: Vec<u8>,
    pub title: String,
    pub location: String,
    pub starts_at: jiff::Timestamp,
    pub recurs: bool,
    pub status: EventStatus,
    pub my_partstat: Option<String>,
    pub source_message: Option<MessageId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldEvent {
    pub id: EventId,
    pub calendar: CalendarId,
    pub uid: String,
    pub href: Option<String>,
    pub etag: Option<String>,
    pub object: Vec<u8>,
    pub recurs: bool,
    pub my_partstat: Option<String>,
    pub source_message: Option<MessageId>,
    pub writable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Create,
    Update,
    Delete,
}

impl ChangeKind {
    fn text(self) -> &'static str {
        match self {
            ChangeKind::Create => "create",
            ChangeKind::Update => "update",
            ChangeKind::Delete => "delete",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventChange {
    pub id: EventChangeId,
    pub event: Option<EventId>,
    pub calendar: CalendarId,
    pub kind: ChangeKind,
    pub base: Option<Vec<u8>>,
    pub base_etag: Option<String>,
    pub href: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StandingConflict {
    pub base: Option<Vec<u8>>,
    pub theirs: Vec<u8>,
    pub theirs_etag: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlannedReminder {
    pub event: EventId,
    pub occurrence: jiff::Timestamp,
    pub due: jiff::Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueReminder {
    pub event: EventId,
    pub occurrence: jiff::Timestamp,
    pub due: jiff::Timestamp,
    pub title: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReminderState {
    Fired,
    Snoozed,
    Missed,
}

impl ReminderState {
    fn text(self) -> &'static str {
        match self {
            ReminderState::Fired => "fired",
            ReminderState::Snoozed => "snoozed",
            ReminderState::Missed => "missed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteCalendar {
    pub id: CalendarId,
    pub href: String,
    pub token: Option<String>,
    pub writable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeState {
    Sent,
    Conflict,
    Failed,
}

impl ChangeState {
    fn text(self) -> &'static str {
        match self {
            ChangeState::Sent => "sent",
            ChangeState::Conflict => "conflict",
            ChangeState::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredOccurrence {
    pub start: jiff::Timestamp,
    pub end: jiff::Timestamp,
    pub all_day: bool,
    pub floating: bool,
    pub recurrence_id: Option<String>,
}

const OCCURRENCE_CHUNK: usize = 200;

macro_rules! agenda_columns {
    () => {
        "o.event_id, e.calendar_id, c.name, c.colour, e.title, e.location,
        o.start_utc, o.end_utc, o.all_day, o.floating, o.recurrence_id, e.status, e.my_partstat,
        c.account_id IS NOT NULL
        AND EXISTS (SELECT 1 FROM event_changes x
                     WHERE x.event_id = o.event_id AND x.state IN ('queued', 'conflict', 'failed')),
        EXISTS (SELECT 1 FROM event_changes x
                 WHERE x.event_id = o.event_id AND x.state = 'conflict'
                   AND x.theirs_object IS NOT NULL)"
    };
}

macro_rules! agenda_from {
    () => {
        "FROM event_occurrences o
   JOIN events e ON e.id = o.event_id
   JOIN calendars c ON c.id = e.calendar_id"
    };
}

const AGENDA: &str = concat!("SELECT ", agenda_columns!(), "\n   ", agenda_from!());

fn looked_back(from: jiff::Timestamp) -> i64 {
    from.checked_sub(LONGEST_EVENT)
        .unwrap_or(jiff::Timestamp::MIN)
        .as_millisecond()
}

pub const LONGEST_EVENT: jiff::SignedDuration = jiff::SignedDuration::from_hours(60 * 24);

const IN_RANGE: &str = concat!(
    "SELECT ",
    agenda_columns!(),
    ", e.uid, c.writable\n   ",
    agenda_from!(),
    " WHERE o.start_utc >= ?1 AND o.start_utc < ?2 AND (o.end_utc > ?3 OR o.start_utc >= ?3)"
);

const CLASHING: &str = " AND o.all_day = 0 AND e.status <> 'cancelled'
    AND coalesce(e.my_partstat, '') <> 'DECLINED' AND e.uid <> ?4";

const CLASH_LIMIT: u32 = 20;

impl CalendarRepository<'_> {
    pub async fn put_event(&self, event: &StoredEvent) -> Result<EventId> {
        sql::execute(
            self.connection,
            "INSERT INTO events (calendar_id, uid, href, etag, object, title, location, starts_at,
                                 recurs, status, my_partstat, source_message_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT (calendar_id, uid) DO UPDATE SET
                href = excluded.href, etag = excluded.etag, object = excluded.object,
                title = excluded.title, location = excluded.location,
                starts_at = excluded.starts_at, recurs = excluded.recurs,
                status = excluded.status, my_partstat = excluded.my_partstat,
                source_message_id = coalesce(excluded.source_message_id, source_message_id)",
            bind![
                event.calendar.get(),
                event.uid,
                event.href,
                event.etag,
                event.object,
                event.title,
                event.location,
                to_millis(event.starts_at),
                event.recurs,
                status_text(event.status),
                event.my_partstat,
                event.source_message.map(MessageId::get),
            ],
        )
        .await?;
        let id: i64 = sql::one(
            self.connection,
            "SELECT id FROM events WHERE calendar_id = ?1 AND uid = ?2",
            bind![event.calendar.get(), event.uid],
            |row| row.col(0),
        )
        .await?;
        Ok(EventId::new(id))
    }

    pub async fn set_occurrences(
        &self,
        event: EventId,
        occurrences: &[StoredOccurrence],
    ) -> Result<()> {
        sql::execute(
            self.connection,
            "DELETE FROM event_occurrences WHERE event_id = ?1",
            [event.get()],
        )
        .await?;
        self.add_occurrences(event, occurrences).await
    }

    pub async fn add_occurrences(
        &self,
        event: EventId,
        occurrences: &[StoredOccurrence],
    ) -> Result<()> {
        for chunk in occurrences.chunks(OCCURRENCE_CHUNK) {
            let rows = vec!["(?, ?, ?, ?, ?, ?)"; chunk.len()].join(", ");
            let mut params = Vec::with_capacity(chunk.len() * 6);
            for occurrence in chunk {
                params.extend(bind![
                    event.get(),
                    to_millis(occurrence.start),
                    to_millis(occurrence.end),
                    occurrence.all_day,
                    occurrence.floating,
                    occurrence.recurrence_id,
                ]);
            }
            sql::execute(
                self.connection,
                &format!(
                    "INSERT OR IGNORE INTO event_occurrences
                        (event_id, start_utc, end_utc, all_day, floating, recurrence_id)
                     VALUES {rows}"
                ),
                params,
            )
            .await?;
        }
        Ok(())
    }

    pub async fn agenda(&self, anchor: AgendaAnchor, limit: u32) -> Result<Vec<AgendaEntry>> {
        let (condition, order, start, event) = match anchor {
            AgendaAnchor::From(at) => ("(o.start_utc, o.event_id) >= (?1, ?2)", "ASC", at, 0),
            AgendaAnchor::After(cursor) => (
                "(o.start_utc, o.event_id) > (?1, ?2)",
                "ASC",
                cursor.start,
                cursor.event.get(),
            ),
            AgendaAnchor::Before(cursor) => (
                "(o.start_utc, o.event_id) < (?1, ?2)",
                "DESC",
                cursor.start,
                cursor.event.get(),
            ),
        };
        let mut rows = sql::all(
            self.connection,
            &format!(
                "{AGENDA} WHERE {condition} AND c.shown = 1
                  ORDER BY o.start_utc {order}, o.event_id {order} LIMIT ?3"
            ),
            bind![start.as_millisecond(), event, limit],
            read_entry,
        )
        .await?;
        if order == "DESC" {
            rows.reverse();
        }
        Ok(rows)
    }

    pub async fn occurrences_in(
        &self,
        from: jiff::Timestamp,
        to: jiff::Timestamp,
    ) -> Result<Vec<RangeOccurrence>> {
        let rows = sql::all(
            self.connection,
            &format!("{IN_RANGE} AND c.shown = 1 ORDER BY o.start_utc, o.event_id"),
            bind![
                looked_back(from),
                to.as_millisecond(),
                from.as_millisecond()
            ],
            read_copy,
        )
        .await?;
        Ok(fold_copies(rows))
    }

    pub async fn clashes(
        &self,
        start: jiff::Timestamp,
        end: jiff::Timestamp,
        except: &str,
    ) -> Result<Vec<RangeOccurrence>> {
        let rows = sql::all(
            self.connection,
            &format!("{IN_RANGE}{CLASHING} ORDER BY o.start_utc, o.event_id LIMIT ?5"),
            bind![
                looked_back(start),
                end.as_millisecond(),
                start.as_millisecond(),
                except,
                CLASH_LIMIT
            ],
            read_copy,
        )
        .await?;
        Ok(fold_copies(rows))
    }

    pub async fn uid_of(&self, event: EventId) -> Result<Option<String>> {
        sql::first(
            self.connection,
            "SELECT uid FROM events WHERE id = ?1",
            [event.get()],
            |row| row.col(0),
        )
        .await
    }

    pub async fn occurrence(&self, cursor: AgendaCursor) -> Result<Option<AgendaEntry>> {
        sql::first(
            self.connection,
            &format!("{AGENDA} WHERE o.event_id = ?1 AND o.start_utc = ?2"),
            bind![cursor.event.get(), cursor.start.as_millisecond()],
            read_entry,
        )
        .await
    }

    pub async fn next_of(
        &self,
        events: &[EventId],
        from: jiff::Timestamp,
    ) -> Result<Vec<AgendaEntry>> {
        if events.is_empty() {
            return Ok(Vec::new());
        }
        let ids = (2..events.len() + 2)
            .map(|n| format!("?{n}"))
            .collect::<Vec<_>>()
            .join(", ");
        let mut params = vec![to_millis(from).bind()];
        params.extend(events.iter().map(|event| event.get().bind()));
        sql::all(
            self.connection,
            &format!(
                "{AGENDA} WHERE o.event_id IN ({ids}) AND o.start_utc = coalesce(
                    (SELECT min(x.start_utc) FROM event_occurrences x
                      WHERE x.event_id = o.event_id AND x.start_utc >= ?1),
                    (SELECT max(x.start_utc) FROM event_occurrences x WHERE x.event_id = o.event_id))
                 ORDER BY o.start_utc, o.event_id"
            ),
            params,
            read_entry,
        )
        .await
    }

    pub async fn object(&self, event: EventId) -> Result<Option<(Vec<u8>, bool)>> {
        sql::first(
            self.connection,
            "SELECT e.object, c.writable FROM events e JOIN calendars c ON c.id = e.calendar_id
              WHERE e.id = ?1",
            [event.get()],
            |row| Ok((row.col(0)?, row.col(1)?)),
        )
        .await
    }

    pub async fn answered(&self, uid: &str) -> Result<Option<(CalendarId, String, Vec<u8>)>> {
        sql::first(
            self.connection,
            "SELECT calendar_id, my_partstat, object FROM events
              WHERE uid = ?1 AND my_partstat IS NOT NULL ORDER BY id LIMIT 1",
            [uid],
            |row| Ok((CalendarId::new(row.col(0)?), row.col(1)?, row.col(2)?)),
        )
        .await
    }

    pub async fn cancel(&self, uid: &str) -> Result<u64> {
        sql::execute(
            self.connection,
            "UPDATE events SET status = 'cancelled' WHERE uid = ?1 AND my_partstat IS NOT NULL",
            [uid],
        )
        .await
    }

    pub async fn set_shown(&self, calendar: CalendarId, shown: bool) -> Result<u64> {
        sql::execute(
            self.connection,
            "UPDATE calendars SET shown = ?2 WHERE id = ?1",
            (calendar.get(), i64::from(shown)),
        )
        .await
    }

    pub async fn set_default_for(
        &self,
        calendar: CalendarId,
        default_for: Option<CalendarDefault>,
    ) -> Result<()> {
        let word = |default_for| match default_for {
            CalendarDefault::WorkHours => "work",
            CalendarDefault::OutsideWorkHours => "outside",
        };
        sql::execute(
            self.connection,
            "UPDATE calendars SET default_for = NULL WHERE id = ?1 OR default_for = ?2",
            (calendar.get(), default_for.map(word)),
        )
        .await?;
        if let Some(default_for) = default_for {
            sql::execute(
                self.connection,
                "UPDATE calendars SET default_for = ?2 WHERE id = ?1",
                (calendar.get(), word(default_for)),
            )
            .await?;
        }
        Ok(())
    }

    pub async fn set_default_alarm(
        &self,
        calendar: CalendarId,
        minutes: Option<u32>,
    ) -> Result<u64> {
        sql::execute(
            self.connection,
            "UPDATE calendars SET default_alarm_minutes = ?2 WHERE id = ?1",
            (calendar.get(), minutes.map(i64::from)),
        )
        .await
    }

    pub async fn related_mail(
        &self,
        invitation: Option<MessageId>,
        subject: &str,
        people: &[String],
        limit: u32,
    ) -> Result<Vec<postio_model::calendar::RelatedMail>> {
        let mut threads: Vec<i64> = Vec::new();
        if let Some(invitation) = invitation {
            let found: Option<Option<i64>> = sql::first(
                self.connection,
                "SELECT thread_id FROM messages WHERE id = ?1",
                [invitation.get()],
                |row| row.col(0),
            )
            .await?;
            threads.extend(found.flatten());
        }
        let wanted: Vec<String> = people.iter().map(|person| person.to_lowercase()).collect();
        if !wanted.is_empty() {
            let mut arguments: Vec<turso::Value> = vec![
                turso::Value::Text(postio_model::subject::normalize_subject(subject)),
                turso::Value::Integer(threads.first().copied().unwrap_or(-1)),
                turso::Value::Integer(i64::from(limit)),
            ];
            let marks = super::messages::placeholders(wanted.len(), arguments.len() + 1);
            arguments.extend(wanted.into_iter().map(turso::Value::Text));
            let others: Vec<i64> = sql::all(
                self.connection,
                &format!(
                    "SELECT t.id FROM threads t
                      WHERE t.subject = ?1 AND t.id <> ?2
                        AND EXISTS (SELECT 1 FROM messages m
                                      JOIN recipients r ON r.message_id = m.id
                                      JOIN addresses a ON a.id = r.address_id
                                     WHERE m.thread_id = t.id
                                       AND a.address_normalized IN ({marks}))
                      ORDER BY t.last_at DESC LIMIT ?3"
                ),
                arguments,
                |row| row.col(0),
            )
            .await?;
            threads.extend(others);
        }
        let mut found = Vec::new();
        for thread in threads.into_iter().take(limit as usize) {
            let newest = sql::first(
                self.connection,
                "SELECT m.id, coalesce(m.subject, ''), m.received_at,
                        (SELECT coalesce(r.name, a.address) FROM recipients r
                           JOIN addresses a ON a.id = r.address_id
                          WHERE r.message_id = m.id AND r.kind = 'from'
                          ORDER BY r.position LIMIT 1)
                   FROM messages m WHERE m.thread_id = ?1 AND m.deleted_locally = 0
                  ORDER BY m.received_at DESC, m.id DESC LIMIT 1",
                [thread],
                |row| {
                    Ok(postio_model::calendar::RelatedMail {
                        message: MessageId::new(row.col(0)?),
                        subject: row.col(1)?,
                        at: from_millis(row.col(2)?),
                        from: row.col::<Option<String>>(3)?.unwrap_or_default(),
                    })
                },
            )
            .await?;
            found.extend(newest);
        }
        Ok(found)
    }

    pub async fn turn_off(&self, account: AccountId) -> Result<()> {
        sql::execute(
            self.connection,
            "DELETE FROM calendar_servers WHERE account_id = ?1",
            [account.get()],
        )
        .await?;
        sql::execute(
            self.connection,
            "DELETE FROM calendars WHERE account_id = ?1",
            [account.get()],
        )
        .await?;
        Ok(())
    }

    pub async fn set_server(&self, server: &CalendarServer) -> Result<()> {
        sql::execute(
            self.connection,
            "INSERT INTO calendar_servers (account_id, url, username) VALUES (?1, ?2, ?3)
             ON CONFLICT (account_id) DO UPDATE SET url = excluded.url, username = excluded.username",
            (server.account.get(), server.url.as_str(), server.username.as_str()),
        )
        .await?;
        Ok(())
    }

    pub async fn servers(&self) -> Result<Vec<CalendarServer>> {
        sql::all_unbounded(
            self.connection,
            "SELECT account_id, url, username FROM calendar_servers ORDER BY account_id",
            (),
            |row| {
                Ok(CalendarServer {
                    account: AccountId::new(row.col(0)?),
                    url: row.col(1)?,
                    username: row.col(2)?,
                })
            },
        )
        .await
    }

    pub async fn default_for(&self, account: AccountId) -> Result<Option<CalendarId>> {
        sql::first(
            self.connection,
            "SELECT id FROM calendars WHERE account_id = ?1 AND writable = 1 AND shown = 1
              ORDER BY id LIMIT 1",
            [account.get()],
            |row| Ok(CalendarId::new(row.col(0)?)),
        )
        .await
    }

    /// Only one the answer made: a synced copy is the server's to keep.
    pub async fn remove_answered(&self, message: MessageId) -> Result<u64> {
        sql::execute(
            self.connection,
            "DELETE FROM events WHERE source_message_id = ?1 AND href IS NULL",
            [message.get()],
        )
        .await
    }

    pub async fn held(&self, event: EventId) -> Result<Option<HeldEvent>> {
        sql::first(
            self.connection,
            "SELECT e.id, e.calendar_id, e.uid, e.href, e.etag, e.object, e.recurs, e.my_partstat,
                    e.source_message_id, c.writable
               FROM events e JOIN calendars c ON c.id = e.calendar_id
              WHERE e.id = ?1",
            [event.get()],
            |row| {
                Ok(HeldEvent {
                    id: EventId::new(row.col(0)?),
                    calendar: CalendarId::new(row.col(1)?),
                    uid: row.col(2)?,
                    href: row.col(3)?,
                    etag: row.col(4)?,
                    object: row.col(5)?,
                    recurs: row.col(6)?,
                    my_partstat: row.col(7)?,
                    source_message: row.col::<Option<i64>>(8)?.map(MessageId::new),
                    writable: row.col(9)?,
                })
            },
        )
        .await
    }

    pub async fn delete_event(&self, event: EventId) -> Result<u64> {
        sql::execute(
            self.connection,
            "DELETE FROM events WHERE id = ?1",
            [event.get()],
        )
        .await
    }

    pub async fn record_change(
        &self,
        event: Option<EventId>,
        calendar: CalendarId,
        kind: ChangeKind,
        base: Option<(&[u8], Option<&str>)>,
        href: Option<&str>,
        at: jiff::Timestamp,
    ) -> Result<EventChangeId> {
        let (object, etag) =
            base.map_or((None, None), |(object, etag)| (Some(object.to_vec()), etag));
        let id: i64 = sql::one(
            self.connection,
            "INSERT INTO event_changes (event_id, calendar_id, kind, base_object, base_etag, state,
                                        created_at, href)
             VALUES (?1, ?2, ?3, ?4, ?5, 'queued', ?6, ?7) RETURNING id",
            bind![
                event.map(EventId::get),
                calendar.get(),
                kind.text(),
                object,
                etag,
                to_millis(at),
                href.map(str::to_owned),
            ],
            |row| row.col(0),
        )
        .await?;
        Ok(EventChangeId::new(id))
    }

    pub async fn change(&self, id: EventChangeId) -> Result<Option<EventChange>> {
        sql::first(
            self.connection,
            "SELECT id, event_id, calendar_id, kind, base_object, base_etag, href FROM event_changes
              WHERE id = ?1",
            [id.get()],
            |row| {
                Ok(EventChange {
                    id: EventChangeId::new(row.col(0)?),
                    event: row.col::<Option<i64>>(1)?.map(EventId::new),
                    calendar: CalendarId::new(row.col(2)?),
                    kind: match row.col::<String>(3)?.as_str() {
                        "create" => ChangeKind::Create,
                        "delete" => ChangeKind::Delete,
                        _ => ChangeKind::Update,
                    },
                    base: row.col(4)?,
                    base_etag: row.col(5)?,
                    href: row.col(6)?,
                })
            },
        )
        .await
    }

    pub async fn upsert_remote(
        &self,
        account: AccountId,
        remote: &NewCalendar,
    ) -> Result<CalendarId> {
        sql::execute(
            self.connection,
            "INSERT INTO calendars (account_id, href, name, colour, writable, schedules)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (account_id, href) DO UPDATE SET
                name = excluded.name, colour = excluded.colour, schedules = excluded.schedules",
            bind![
                account.get(),
                remote.href.clone(),
                remote.name.clone(),
                remote.colour.clone(),
                remote.writable,
                remote.schedules,
            ],
        )
        .await?;
        let id: i64 = sql::one(
            self.connection,
            "SELECT id FROM calendars WHERE account_id = ?1 AND href = ?2",
            bind![account.get(), remote.href.clone()],
            |row| row.col(0),
        )
        .await?;
        Ok(CalendarId::new(id))
    }

    pub async fn remote(&self, account: AccountId) -> Result<Vec<RemoteCalendar>> {
        sql::all_unbounded(
            self.connection,
            "SELECT id, href, sync_token, writable FROM calendars
              WHERE account_id = ?1 AND href IS NOT NULL ORDER BY id",
            [account.get()],
            |row| {
                Ok(RemoteCalendar {
                    id: CalendarId::new(row.col(0)?),
                    href: row.col(1)?,
                    token: row.col(2)?,
                    writable: row.col(3)?,
                })
            },
        )
        .await
    }

    pub async fn set_synced(
        &self,
        calendar: CalendarId,
        token: Option<&str>,
        at: jiff::Timestamp,
    ) -> Result<()> {
        sql::execute(
            self.connection,
            "UPDATE calendars SET sync_token = ?2, synced_at = ?3, error = NULL WHERE id = ?1",
            bind![calendar.get(), token.map(str::to_owned), to_millis(at)],
        )
        .await?;
        Ok(())
    }

    pub async fn set_error(&self, calendar: CalendarId, error: &str) -> Result<()> {
        sql::execute(
            self.connection,
            "UPDATE calendars SET error = ?2 WHERE id = ?1",
            bind![calendar.get(), error.to_owned()],
        )
        .await?;
        Ok(())
    }

    pub async fn set_writable(&self, calendar: CalendarId, writable: bool) -> Result<()> {
        sql::execute(
            self.connection,
            "UPDATE calendars SET writable = ?2 WHERE id = ?1",
            bind![calendar.get(), writable],
        )
        .await?;
        Ok(())
    }

    pub async fn private_note(&self, event: EventId) -> Result<Option<String>> {
        Ok(sql::first(
            self.connection,
            "SELECT private_note FROM events WHERE id = ?1",
            [event.get()],
            |row| row.col::<Option<String>>(0),
        )
        .await?
        .flatten())
    }

    pub async fn set_private_note(&self, event: EventId, note: Option<&str>) -> Result<()> {
        sql::execute(
            self.connection,
            "UPDATE events SET private_note = ?2 WHERE id = ?1",
            bind![event.get(), note.map(str::to_owned)],
        )
        .await?;
        Ok(())
    }

    pub async fn held_at(&self, calendar: CalendarId, href: &str) -> Result<Option<HeldEvent>> {
        let id: Option<i64> = sql::first(
            self.connection,
            "SELECT id FROM events WHERE calendar_id = ?1 AND href = ?2",
            bind![calendar.get(), href.to_owned()],
            |row| row.col(0),
        )
        .await?;
        match id {
            Some(id) => self.held(EventId::new(id)).await,
            None => Ok(None),
        }
    }

    pub async fn held_uid(&self, calendar: CalendarId, uid: &str) -> Result<Option<HeldEvent>> {
        let id: Option<i64> = sql::first(
            self.connection,
            "SELECT id FROM events WHERE calendar_id = ?1 AND uid = ?2",
            bind![calendar.get(), uid.to_owned()],
            |row| row.col(0),
        )
        .await?;
        match id {
            Some(id) => self.held(EventId::new(id)).await,
            None => Ok(None),
        }
    }

    pub async fn unsettled(&self, event: EventId) -> Result<bool> {
        sql::one(
            self.connection,
            "SELECT EXISTS (SELECT 1 FROM event_changes
                             WHERE event_id = ?1 AND state IN ('queued', 'conflict'))",
            [event.get()],
            |row| row.col(0),
        )
        .await
    }

    pub async fn set_remote(&self, event: EventId, href: &str, etag: &str) -> Result<()> {
        sql::execute(
            self.connection,
            "UPDATE events SET href = ?2, etag = ?3 WHERE id = ?1",
            bind![event.get(), href.to_owned(), etag.to_owned()],
        )
        .await?;
        Ok(())
    }

    pub async fn queued(&self, calendar: CalendarId) -> Result<Vec<EventChange>> {
        sql::all_unbounded(
            self.connection,
            "SELECT id, event_id, calendar_id, kind, base_object, base_etag, href FROM event_changes
              WHERE calendar_id = ?1 AND state = 'queued' ORDER BY id",
            [calendar.get()],
            |row| {
                Ok(EventChange {
                    id: EventChangeId::new(row.col(0)?),
                    event: row.col::<Option<i64>>(1)?.map(EventId::new),
                    calendar: CalendarId::new(row.col(2)?),
                    kind: match row.col::<String>(3)?.as_str() {
                        "create" => ChangeKind::Create,
                        "delete" => ChangeKind::Delete,
                        _ => ChangeKind::Update,
                    },
                    base: row.col(4)?,
                    base_etag: row.col(5)?,
                    href: row.col(6)?,
                })
            },
        )
        .await
    }

    pub async fn sync_overview(&self) -> Result<Vec<CalendarSync>> {
        let mut accounts: Vec<CalendarSync> = sql::all_unbounded(
            self.connection,
            "SELECT account_id, MIN(synced_at) FROM (
                 SELECT account_id, synced_at FROM calendars WHERE account_id IS NOT NULL
                 UNION ALL SELECT account_id, NULL FROM calendar_servers
             ) GROUP BY account_id ORDER BY account_id",
            (),
            |row| {
                Ok(CalendarSync {
                    account: AccountId::new(row.col(0)?),
                    synced_at: row.col::<Option<i64>>(1)?.map(from_millis),
                    trouble: None,
                    queued: Vec::new(),
                })
            },
        )
        .await?;
        let queued: Vec<(AccountId, QueuedChange)> = sql::all_unbounded(
            self.connection,
            "SELECT c.account_id, e.title, x.kind FROM event_changes x
               JOIN calendars c ON c.id = x.calendar_id
               LEFT JOIN events e ON e.id = x.event_id
              WHERE x.state = 'queued' AND c.account_id IS NOT NULL ORDER BY x.id",
            (),
            |row| {
                Ok((
                    AccountId::new(row.col(0)?),
                    QueuedChange {
                        title: row.col(1)?,
                        kind: match row.col::<String>(2)?.as_str() {
                            "create" => QueuedKind::New,
                            "delete" => QueuedKind::Removed,
                            _ => QueuedKind::Changed,
                        },
                    },
                ))
            },
        )
        .await?;
        for (account, change) in queued {
            if let Some(sync) = accounts.iter_mut().find(|sync| sync.account == account) {
                sync.queued.push(change);
            }
        }
        Ok(accounts)
    }

    pub async fn hold_theirs(
        &self,
        change: EventChangeId,
        theirs: &[u8],
        etag: &str,
    ) -> Result<()> {
        sql::execute(
            self.connection,
            "UPDATE event_changes SET theirs_object = ?2, theirs_etag = ?3 WHERE id = ?1",
            bind![change.get(), theirs.to_vec(), etag.to_owned()],
        )
        .await?;
        Ok(())
    }

    pub async fn in_conflict(&self, event: EventId) -> Result<bool> {
        sql::one(
            self.connection,
            "SELECT EXISTS (SELECT 1 FROM event_changes WHERE event_id = ?1 AND state = 'conflict')",
            [event.get()],
            |row| row.col(0),
        )
        .await
    }

    pub async fn conflict_of(&self, event: EventId) -> Result<Option<StandingConflict>> {
        sql::first(
            self.connection,
            "SELECT (SELECT base_object FROM event_changes
                      WHERE event_id = ?1 AND state = 'conflict' ORDER BY id LIMIT 1),
                    theirs_object, theirs_etag
               FROM event_changes
              WHERE event_id = ?1 AND state = 'conflict' AND theirs_object IS NOT NULL
              ORDER BY id DESC LIMIT 1",
            [event.get()],
            |row| {
                Ok(StandingConflict {
                    base: row.col(0)?,
                    theirs: row.col(1)?,
                    theirs_etag: row.col(2)?,
                })
            },
        )
        .await
    }

    pub async fn settle_conflicts(&self, event: EventId) -> Result<()> {
        sql::execute(
            self.connection,
            "UPDATE event_changes SET state = 'sent' WHERE event_id = ?1 AND state = 'conflict'",
            [event.get()],
        )
        .await?;
        Ok(())
    }

    pub async fn settle(&self, change: EventChangeId, state: ChangeState) -> Result<()> {
        sql::execute(
            self.connection,
            "UPDATE event_changes SET state = ?2 WHERE id = ?1",
            bind![change.get(), state.text()],
        )
        .await?;
        Ok(())
    }

    pub async fn plan_reminders(&self, planned: &[PlannedReminder]) -> Result<()> {
        for reminder in planned {
            sql::execute(
                self.connection,
                "INSERT OR IGNORE INTO event_reminders (event_id, occurrence_start_utc, due_at, state)
                 VALUES (?1, ?2, ?3, 'pending')",
                bind![
                    reminder.event.get(),
                    to_millis(reminder.occurrence),
                    to_millis(reminder.due),
                ],
            )
            .await?;
        }
        Ok(())
    }

    pub async fn pending_by(&self, at: jiff::Timestamp, limit: u32) -> Result<Vec<DueReminder>> {
        sql::all(
            self.connection,
            "SELECT r.event_id, r.occurrence_start_utc, r.due_at, e.title FROM event_reminders r
               JOIN events e ON e.id = r.event_id
              WHERE r.state = 'pending' AND r.due_at <= ?1
              ORDER BY r.due_at LIMIT ?2",
            bind![to_millis(at), i64::from(limit)],
            |row| {
                Ok(DueReminder {
                    event: EventId::new(row.col(0)?),
                    occurrence: from_millis(row.col(1)?),
                    due: from_millis(row.col(2)?),
                    title: row.col(3)?,
                })
            },
        )
        .await
    }

    pub async fn next_reminder(&self) -> Result<Option<jiff::Timestamp>> {
        let at: Option<i64> = sql::first(
            self.connection,
            "SELECT due_at FROM event_reminders WHERE state = 'pending' ORDER BY due_at LIMIT 1",
            (),
            |row| row.col(0),
        )
        .await?;
        Ok(at.map(from_millis))
    }

    pub async fn settle_reminder(&self, due: &DueReminder, state: ReminderState) -> Result<()> {
        sql::execute(
            self.connection,
            "UPDATE event_reminders SET state = ?4
              WHERE event_id = ?1 AND occurrence_start_utc = ?2 AND due_at = ?3",
            bind![
                due.event.get(),
                to_millis(due.occurrence),
                to_millis(due.due),
                state.text(),
            ],
        )
        .await?;
        Ok(())
    }

    pub async fn snooze_reminder(&self, due: &DueReminder, until: jiff::Timestamp) -> Result<()> {
        self.settle_reminder(due, ReminderState::Snoozed).await?;
        self.plan_reminders(&[PlannedReminder {
            event: due.event,
            occurrence: due.occurrence,
            due: until,
        }])
        .await
    }

    /// Up to `limit` recurring events with an id above `after`, oldest id first; the next page
    /// starts after the last one returned, and an empty page ends the walk.
    pub async fn recurring_after(
        &self,
        after: EventId,
        limit: u32,
    ) -> Result<Vec<(EventId, Vec<u8>)>> {
        sql::all(
            self.connection,
            "SELECT id, object FROM events WHERE recurs = 1 AND id > ?1 ORDER BY id LIMIT ?2",
            bind![after.get(), limit],
            |row| Ok((EventId::new(row.col(0)?), row.col(1)?)),
        )
        .await
    }
}

fn status_text(status: EventStatus) -> &'static str {
    match status {
        EventStatus::Confirmed => "confirmed",
        EventStatus::Tentative => "tentative",
        EventStatus::Cancelled => "cancelled",
    }
}

struct Copy {
    entry: AgendaEntry,
    uid: String,
    writable: bool,
}

fn read_copy(row: &Row) -> Result<Copy> {
    Ok(Copy {
        entry: read_entry(row)?,
        uid: row.col(15)?,
        writable: row.col(16)?,
    })
}

fn fold_copies(rows: Vec<Copy>) -> Vec<RangeOccurrence> {
    let mut folded: Vec<RangeOccurrence> = Vec::new();
    let mut at: std::collections::HashMap<(String, Option<String>, i64), usize> =
        std::collections::HashMap::new();
    let mut primary: Vec<(bool, CalendarId)> = Vec::new();
    for Copy {
        entry,
        uid,
        writable,
    } in rows
    {
        let mark = CalendarMark {
            calendar: entry.calendar,
            name: entry.calendar_name.clone(),
            colour: entry.colour.clone(),
            writable,
        };
        let key = (
            uid.clone(),
            entry.recurrence_id.clone(),
            entry.start.as_millisecond(),
        );
        let rank = (!writable, entry.calendar);
        match at.get(&key) {
            None => {
                at.insert(key, folded.len());
                primary.push(rank);
                folded.push(RangeOccurrence {
                    entry,
                    uid,
                    calendars: vec![mark],
                });
            }
            Some(&slot) => {
                if rank < primary[slot] {
                    primary[slot] = rank;
                    folded[slot].entry = entry;
                }
                folded[slot].calendars.push(mark);
            }
        }
    }
    for found in &mut folded {
        found
            .calendars
            .sort_by_key(|mark| (!mark.writable, mark.calendar));
    }
    folded
}

fn read_entry(row: &Row) -> Result<AgendaEntry> {
    let status: String = row.col(11)?;
    Ok(AgendaEntry {
        event: EventId::new(row.col(0)?),
        calendar: CalendarId::new(row.col(1)?),
        calendar_name: row.col(2)?,
        colour: row.col(3)?,
        title: row.col(4)?,
        location: row.col(5)?,
        start: from_millis(row.col(6)?),
        end: from_millis(row.col(7)?),
        all_day: row.col(8)?,
        floating: row.col(9)?,
        recurrence_id: row.col(10)?,
        status: match status.as_str() {
            "tentative" => EventStatus::Tentative,
            "cancelled" => EventStatus::Cancelled,
            _ => EventStatus::Confirmed,
        },
        my_partstat: row.col(12)?,
        queued: row.col(13)?,
        conflict: row.col(14)?,
    })
}

fn read_calendar(row: &Row) -> Result<Calendar> {
    let account: Option<i64> = row.col(1)?;
    let minutes: Option<i64> = row.col(8)?;
    Ok(Calendar {
        id: CalendarId::new(row.col(0)?),
        account: account.map(AccountId::new),
        href: row.col(2)?,
        name: row.col(3)?,
        colour: row.col(4)?,
        writable: row.col(5)?,
        shown: row.col(6)?,
        schedules: row.col(7)?,
        default_alarm_minutes: minutes.and_then(|minutes| u32::try_from(minutes).ok()),
        default_for: match row.col::<Option<String>>(9)?.as_deref() {
            Some("work") => Some(CalendarDefault::WorkHours),
            Some("outside") => Some(CalendarDefault::OutsideWorkHours),
            _ => None,
        },
    })
}
