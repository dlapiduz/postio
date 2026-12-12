use jiff::Timestamp;
use jiff::tz::TimeZone;
use postio_model::calendar::{
    AgendaAnchor, AgendaCursor, AgendaEntry, ClashQuery, EventDetail, EventRole, Participation,
    RangeOccurrence,
};
use postio_model::listing::StoreError;
use postio_storage::Store;
use postio_storage::repository::{AccountRepository, CalendarRepository, SettingsRepository};
use postio_storage::store::Connection;
use postio_sync::calendar::{AHEAD, BEHIND, MARGIN, expanded, failed, occurrences, set_expanded};
pub use postio_sync::calendar::{Expanded, NewObject, store_object, store_object_on};

pub async fn agenda_page(
    database: &Store,
    anchor: AgendaAnchor,
    limit: u32,
    zone: &TimeZone,
    now: Timestamp,
) -> Result<Vec<AgendaEntry>, StoreError> {
    let connection = database.connect().await.map_err(failed)?;
    let window = expanded(&connection, now).await?;
    let at = match anchor {
        AgendaAnchor::From(at) => at,
        AgendaAnchor::After(cursor) | AgendaAnchor::Before(cursor) => cursor.start,
    };
    if at + MARGIN > window.until || at - MARGIN < window.from {
        widen(&connection, window, at, zone).await?;
    }
    CalendarRepository::new(&connection)
        .agenda(anchor, limit)
        .await
        .map_err(failed)
}

pub const LONGEST_RANGE: jiff::SignedDuration = jiff::SignedDuration::from_hours(92 * 24);

pub async fn calendars(
    database: &Store,
) -> Result<Vec<postio_model::calendar::Calendar>, StoreError> {
    let connection = database.connect().await.map_err(failed)?;
    CalendarRepository::new(&connection)
        .list()
        .await
        .map_err(failed)
}

pub async fn set_calendar_shown(
    database: &Store,
    calendar: postio_model::ids::CalendarId,
    shown: bool,
) -> Result<Vec<postio_model::calendar::Calendar>, StoreError> {
    let connection = database.connect().await.map_err(failed)?;
    let calendars = CalendarRepository::new(&connection);
    calendars.set_shown(calendar, shown).await.map_err(failed)?;
    calendars.list().await.map_err(failed)
}

const WORK_HOURS_KEY: &str = "calendar.work_hours";
const USUAL_WORK_HOURS: (i8, i8) = (9, 18);

fn hours_of(stored: &str) -> Option<(i8, i8)> {
    let (from, to) = stored.split_once(' ')?;
    let (from, to) = (from.parse().ok()?, to.parse().ok()?);
    (0 <= from && from < to && to <= 24).then_some((from, to))
}

/// 9 to 18 until the person says otherwise, and whenever what is stored does not read.
pub async fn work_hours(database: &Store) -> Result<(i8, i8), StoreError> {
    let connection = database.read().await.map_err(failed)?;
    let stored = postio_storage::repository::SettingsRepository::new(&connection)
        .get(WORK_HOURS_KEY)
        .await
        .map_err(failed)?;
    Ok(stored
        .as_deref()
        .and_then(hours_of)
        .unwrap_or(USUAL_WORK_HOURS))
}

pub async fn set_work_hours(database: &Store, hours: (i8, i8)) -> Result<(i8, i8), StoreError> {
    let stored = format!("{} {}", hours.0, hours.1);
    if hours_of(&stored).is_none() {
        return work_hours(database).await;
    }
    let connection = database.connect().await.map_err(failed)?;
    postio_storage::repository::SettingsRepository::new(&connection)
        .set(WORK_HOURS_KEY, &stored)
        .await
        .map_err(failed)?;
    Ok(hours)
}

pub async fn set_calendar_default(
    database: &Store,
    calendar: postio_model::ids::CalendarId,
    default_for: Option<postio_model::calendar::CalendarDefault>,
) -> Result<Vec<postio_model::calendar::Calendar>, StoreError> {
    let connection = database.connect().await.map_err(failed)?;
    let calendars = CalendarRepository::new(&connection);
    calendars
        .set_default_for(calendar, default_for)
        .await
        .map_err(failed)?;
    calendars.list().await.map_err(failed)
}

pub async fn set_calendar_reminder(
    database: &Store,
    calendar: postio_model::ids::CalendarId,
    minutes: Option<u32>,
) -> Result<Vec<postio_model::calendar::Calendar>, StoreError> {
    let connection = database.connect().await.map_err(failed)?;
    let calendars = CalendarRepository::new(&connection);
    calendars
        .set_default_alarm(calendar, minutes)
        .await
        .map_err(failed)?;
    calendars.list().await.map_err(failed)
}

pub async fn calendar_sync(
    database: &Store,
    troubles: &[(
        postio_model::ids::AccountId,
        postio_model::calendar::SyncTrouble,
    )],
) -> Result<Vec<postio_model::calendar::CalendarSync>, StoreError> {
    let connection = database.read().await.map_err(failed)?;
    let mut accounts = CalendarRepository::new(&connection)
        .sync_overview()
        .await
        .map_err(failed)?;
    for sync in &mut accounts {
        sync.trouble = troubles
            .iter()
            .find(|(account, _)| *account == sync.account)
            .map(|(_, trouble)| *trouble);
    }
    let refused_before_any_calendar = troubles
        .iter()
        .filter(|(account, _)| !accounts.iter().any(|sync| sync.account == *account))
        .copied()
        .collect::<Vec<_>>();
    accounts.extend(
        refused_before_any_calendar
            .into_iter()
            .map(|(account, trouble)| postio_model::calendar::CalendarSync {
                account,
                synced_at: None,
                trouble: Some(trouble),
                queued: Vec::new(),
            }),
    );
    accounts.sort_by_key(|sync| sync.account.get());
    Ok(accounts)
}

pub async fn occurrences_in(
    database: &Store,
    from: jiff::Timestamp,
    to: jiff::Timestamp,
    zone: &TimeZone,
    now: Timestamp,
) -> Result<Vec<RangeOccurrence>, StoreError> {
    let connection = database.connect().await.map_err(failed)?;
    let to = to.min(
        from.checked_add(LONGEST_RANGE)
            .unwrap_or(jiff::Timestamp::MAX),
    );
    reach(&connection, from, to, zone, now).await?;
    CalendarRepository::new(&connection)
        .occurrences_in(from, to)
        .await
        .map_err(failed)
}

pub async fn clashes(
    database: &Store,
    query: ClashQuery,
    zone: &TimeZone,
    now: Timestamp,
) -> Result<Vec<RangeOccurrence>, StoreError> {
    let connection = database.connect().await.map_err(failed)?;
    let calendars = CalendarRepository::new(&connection);
    let (start, end, uid) = match query {
        ClashQuery::Proposed { start, end, uid } => (start, end, uid.unwrap_or_default()),
        ClashQuery::Occurrence(cursor) => {
            let Some(entry) = calendars.occurrence(cursor).await.map_err(failed)? else {
                return Ok(Vec::new());
            };
            let uid = calendars.uid_of(cursor.event).await.map_err(failed)?;
            (entry.start, entry.end, uid.unwrap_or_default())
        }
    };
    reach(&connection, start, end, zone, now).await?;
    calendars.clashes(start, end, &uid).await.map_err(failed)
}

async fn reach(
    connection: &Connection,
    from: jiff::Timestamp,
    to: jiff::Timestamp,
    zone: &TimeZone,
    now: Timestamp,
) -> Result<(), StoreError> {
    let mut window = expanded(connection, now).await?;
    for at in [from, to] {
        if at + MARGIN > window.until || at - MARGIN < window.from {
            widen(connection, window, at, zone).await?;
            window = expanded(connection, now).await?;
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EventFound {
    pub entries: Vec<AgendaEntry>,
    pub ignored: Vec<String>,
}

pub async fn search_events(
    database: &Store,
    text: &str,
    zone: &jiff::tz::TimeZone,
    now: jiff::Timestamp,
    limit: u32,
) -> Result<EventFound, StoreError> {
    let today = now.to_zoned_datetime(zone.clone()).date();
    let query = postio_search::parse(text, today);
    let connection = database.read().await.map_err(failed)?;
    let hits = postio_index::events::search_events(&connection, &query, zone, limit)
        .await
        .map_err(failed)?;
    let from = query
        .filters()
        .find_map(|clause| match clause.filter {
            postio_search::query::Filter::After(day) if !clause.negated => zone
                .to_ambiguous_timestamp(day.to_datetime(jiff::civil::Time::midnight()))
                .earlier()
                .ok(),
            _ => None,
        })
        .unwrap_or(now);
    let entries = CalendarRepository::new(&connection)
        .next_of(&hits.events, from)
        .await
        .map_err(failed)?;
    tracing::info!(found = entries.len(), "searched the calendar");
    Ok(EventFound {
        entries,
        ignored: hits.ignored,
    })
}

const RELATED_AT_MOST: u32 = 4;

pub(crate) fn minutes_before(event: &postio_calendar::Event) -> Vec<i64> {
    event
        .alarms
        .iter()
        .filter(|alarm| alarm.action != postio_calendar::AlarmAction::Email)
        .filter_map(|alarm| match alarm.trigger {
            postio_calendar::Trigger::SecondsBeforeStart(seconds) => Some(seconds / 60),
            _ => None,
        })
        .collect()
}

pub async fn event_detail(
    database: &Store,
    cursor: AgendaCursor,
) -> Result<Option<EventDetail>, StoreError> {
    let connection = database.read().await.map_err(failed)?;
    let calendars = CalendarRepository::new(&connection);
    let Some(entry) = calendars.occurrence(cursor).await.map_err(failed)? else {
        return Ok(None);
    };
    let Some(held) = calendars.held(cursor.event).await.map_err(failed)? else {
        return Ok(None);
    };
    let events = postio_calendar::parse_object(&held.object).map_err(failed)?;
    let master = events.iter().find(|event| event.recurrence_id.is_none());
    let event = events
        .iter()
        .find(|event| event.recurrence_id.is_some() && event.recurrence_id == entry.recurrence_id)
        .or(master)
        .or_else(|| events.first());
    let Some(event) = event else {
        return Ok(None);
    };
    let accounts = AccountRepository::new(&connection)
        .list_enabled()
        .await
        .map_err(failed)?;
    Ok(Some(EventDetail {
        role: role_of(event, &accounts),
        notes: event.notes.clone(),
        organiser: event.organiser.clone(),
        attendees: event
            .attendees
            .iter()
            .map(|attendee| (attendee.address.clone(), participation(attendee.partstat)))
            .collect(),
        zone: event.zone.clone(),
        repeat: master.and_then(|master| master.repeat.clone()),
        minutes_before: minutes_before(event),
        writable: held.writable,
        call: event.call(),
        private_note: calendars.private_note(cursor.event).await.map_err(failed)?,
        related: calendars
            .related_mail(
                held.source_message,
                &entry.title,
                &event
                    .organiser
                    .iter()
                    .chain(event.attendees.iter().map(|attendee| &attendee.address))
                    .filter(|address| !accounts.iter().any(|account| account.owns_address(address)))
                    .map(|address| address.address.clone())
                    .collect::<Vec<_>>(),
                RELATED_AT_MOST,
            )
            .await
            .map_err(failed)?,
        invitation: held.source_message,
        entry,
    }))
}

pub(crate) fn role_of(
    event: &postio_calendar::Event,
    accounts: &[postio_model::Account],
) -> EventRole {
    let mine = |address: &postio_model::EmailAddress| {
        accounts.iter().any(|account| account.owns_address(address))
    };
    match &event.organiser {
        Some(organiser) if !mine(organiser) => EventRole::Guest {
            organiser: organiser.clone(),
        },
        Some(organiser) => match event
            .attendees
            .iter()
            .filter(|attendee| {
                !mine(&attendee.address) && !attendee.address.same_address(organiser)
            })
            .count()
        {
            0 => EventRole::Alone,
            guests => EventRole::Organiser { guests },
        },
        None => EventRole::Alone,
    }
}

fn participation(partstat: postio_calendar::PartStat) -> Participation {
    match partstat {
        postio_calendar::PartStat::Accepted => Participation::Accepted,
        postio_calendar::PartStat::Declined => Participation::Declined,
        postio_calendar::PartStat::Tentative => Participation::Tentative,
        postio_calendar::PartStat::Delegated => Participation::Delegated,
        postio_calendar::PartStat::NeedsAction | postio_calendar::PartStat::Other => {
            Participation::NeedsAction
        }
    }
}

const WIDEN_PAGE: u32 = 100;

async fn widen(
    connection: &Connection,
    window: Expanded,
    at: Timestamp,
    zone: &TimeZone,
) -> Result<(), StoreError> {
    let wider = Expanded {
        from: window.from.min(at - BEHIND),
        until: window.until.max(at + AHEAD),
    };
    let count = postio_storage::sql::in_scope(connection, |scope| async move {
        let calendars = CalendarRepository::new(&scope);
        let mut count = 0;
        let mut after = postio_model::ids::EventId::new(0);
        loop {
            let page = calendars.recurring_after(after, WIDEN_PAGE).await?;
            let Some((last, _)) = page.last() else { break };
            after = *last;
            count += page.len();
            for (event, ics) in &page {
                let mut rows = Vec::new();
                if wider.from < window.from {
                    rows.extend(
                        occurrences(ics, wider.from..window.from, zone).unwrap_or_default(),
                    );
                }
                if wider.until > window.until {
                    rows.extend(
                        occurrences(ics, window.until..wider.until, zone).unwrap_or_default(),
                    );
                }
                calendars.add_occurrences(*event, &rows).await?;
            }
        }
        set_expanded(&scope, wider).await?;
        Ok::<_, StoreError>(count)
    })
    .await?;
    tracing::info!(events = count, "widened the calendar window");
    Ok(())
}

const WINDOW_STATE_KEY: &str = "calendar.window";

pub async fn calendar_window(
    database: &Store,
) -> Result<postio_model::calendar::CalendarWindowState, StoreError> {
    let connection = database.read().await.map_err(failed)?;
    let stored = SettingsRepository::new(&connection)
        .get(WINDOW_STATE_KEY)
        .await
        .map_err(failed)?;
    Ok(stored
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default())
}

pub async fn set_calendar_window(
    database: &Store,
    state: postio_model::calendar::CalendarWindowState,
) -> Result<(), StoreError> {
    let connection = database.connect().await.map_err(failed)?;
    let text = serde_json::to_string(&state).map_err(failed)?;
    SettingsRepository::new(&connection)
        .set(WINDOW_STATE_KEY, &text)
        .await
        .map_err(failed)
}

pub async fn event_conflict(
    database: &Store,
    event: postio_model::ids::EventId,
) -> Result<Option<postio_model::calendar::EventConflict>, StoreError> {
    let connection = database.connect().await.map_err(failed)?;
    postio_sync::caldav::conflict(&connection, event)
        .await
        .map_err(failed)
}

pub async fn resolve_conflict(
    database: &Store,
    event: postio_model::ids::EventId,
    resolution: &postio_model::calendar::ConflictResolution,
    zone: &TimeZone,
    now: Timestamp,
) -> Result<(), StoreError> {
    let connection = database.connect().await.map_err(failed)?;
    postio_sync::caldav::resolve_conflict(&connection, event, resolution, now, zone)
        .await
        .map_err(failed)
}
