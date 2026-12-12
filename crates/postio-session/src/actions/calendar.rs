use jiff::Timestamp;
use postio_calendar::{Edits, Method, NewEvent, Scope, Timing};
use postio_core::Command;
use postio_core::dispatch::CommandError;
use postio_core::undo::UndoKind;
use postio_model::calendar::{EditScope, EventFields, EventTarget};
use postio_model::draft::{Draft, DraftKind};
use postio_model::ids::{CalendarId, EventChangeId, EventId};
use postio_model::{Account, Identity};
use postio_storage::Connection;
use postio_storage::repository::{
    AccountRepository, CalendarRepository, ChangeKind, DraftRepository, HeldEvent,
};

use super::{Actions, RSVP_WINDOW, store_failure};
use crate::calendar::{NewObject, store_object_on};

pub(super) struct Changed {
    pub kind: UndoKind,
    pub inverse: Vec<Command>,
    pub lasts: Option<std::time::Duration>,
}

pub(super) struct Save<'a> {
    pub event: Option<&'a EventTarget>,
    pub calendar: Option<CalendarId>,
    pub fields: Option<&'a EventFields>,
    pub scope: Option<EditScope>,
    pub send: bool,
}

fn refused(error: impl std::fmt::Display) -> CommandError {
    tracing::warn!(%error, "an event verb could not read or write its object");
    CommandError::rejected("Postio could not change that event")
}

fn revert(change: EventChangeId) -> Command {
    Command::RevertEventChange { change }
}

fn scope_of(
    target: &EventTarget,
    scope: Option<EditScope>,
    recurs: bool,
) -> Result<Scope, CommandError> {
    if !recurs {
        return Ok(Scope::All);
    }
    let instance = || {
        target
            .recurrence_id
            .clone()
            .ok_or_else(|| CommandError::rejected("Postio cannot tell which occurrence that is"))
    };
    match scope {
        None => Err(CommandError::rejected(
            "Choose this occurrence, this and following, or all of them",
        )),
        Some(EditScope::All) => Ok(Scope::All),
        Some(EditScope::This) => Ok(Scope::This(instance()?)),
        Some(EditScope::ThisAndFollowing) => Ok(Scope::ThisAndFollowing(instance()?)),
    }
}

async fn held(connection: &Connection, event: EventId) -> Result<HeldEvent, CommandError> {
    let held = CalendarRepository::new(connection)
        .held(event)
        .await
        .map_err(store_failure)?
        .ok_or_else(|| CommandError::rejected("That event is no longer here"))?;
    if !held.writable {
        return Err(CommandError::rejected("That calendar is read-only"));
    }
    Ok(held)
}

async fn put(
    connection: &Connection,
    calendar: CalendarId,
    ics: &[u8],
    like: Option<&HeldEvent>,
    now: Timestamp,
) -> Result<EventId, CommandError> {
    store_object_on(
        connection,
        NewObject {
            calendar,
            ics,
            href: like.and_then(|held| held.href.clone()),
            etag: like.and_then(|held| held.etag.clone()),
            my_partstat: like.and_then(|held| held.my_partstat.clone()),
            source_message: like.and_then(|held| held.source_message),
        },
        &jiff::tz::TimeZone::system(),
        now,
    )
    .await
    .map_err(|error| CommandError::rejected(error.to_string()))
}

async fn forget(connection: &Connection, event: EventId) -> Result<(), CommandError> {
    CalendarRepository::new(connection)
        .delete_event(event)
        .await
        .map_err(store_failure)?;
    postio_index::events::forget_event(connection, event)
        .await
        .map_err(refused)
}

async fn record(
    connection: &Connection,
    event: Option<EventId>,
    calendar: CalendarId,
    kind: ChangeKind,
    base: Option<&HeldEvent>,
    now: Timestamp,
) -> Result<EventChangeId, CommandError> {
    CalendarRepository::new(connection)
        .record_change(
            event,
            calendar,
            kind,
            base.map(|held| (held.object.as_slice(), held.etag.as_deref())),
            base.and_then(|held| held.href.as_deref()),
            now,
        )
        .await
        .map_err(store_failure)
}

async fn organiser(
    connection: &Connection,
    calendar: CalendarId,
) -> Result<Option<(Account, Identity)>, CommandError> {
    let owner = CalendarRepository::new(connection)
        .list()
        .await
        .map_err(store_failure)?
        .into_iter()
        .find(|known| known.id == calendar)
        .and_then(|known| known.account);
    let accounts = AccountRepository::new(connection)
        .list_enabled()
        .await
        .map_err(store_failure)?;
    let account = match owner {
        Some(owner) => accounts.into_iter().find(|account| account.id == owner),
        None => accounts.into_iter().next(),
    };
    Ok(account.and_then(|account| {
        let identity = account.default_identity()?.clone();
        Some((account, identity))
    }))
}

fn zone_name() -> Option<String> {
    jiff::tz::TimeZone::system().iana_name().map(str::to_owned)
}

fn whole_days(length: jiff::SignedDuration) -> jiff::SignedDuration {
    const DAY: i64 = 24 * 60 * 60;
    // A day the clocks change on is 23 or 25 hours long.
    jiff::SignedDuration::from_secs(((length.as_secs() + DAY / 2) / DAY).max(1) * DAY)
}

fn same_people(held: &postio_calendar::Event, wanted: &[postio_model::EmailAddress]) -> bool {
    let key = |address: &str| address.trim().to_ascii_lowercase();
    let mut held: Vec<String> = held
        .attendees
        .iter()
        .map(|attendee| key(&attendee.address.address))
        .collect();
    let mut wanted: Vec<String> = wanted.iter().map(|who| key(&who.address)).collect();
    held.sort();
    wanted.sort();
    held == wanted
}

/// Only what the fields changed: a rule or an alarm Postio cannot spell survives a save that
/// does not touch it.
fn edits(
    target: &EventTarget,
    fields: &EventFields,
    object: &[u8],
    scope: &Scope,
    organiser: Option<postio_model::EmailAddress>,
) -> Result<Edits, CommandError> {
    let events = postio_calendar::parse_object(object).map_err(refused)?;
    let master = events.iter().find(|event| event.recurrence_id.is_none());
    let held = events
        .iter()
        .find(|event| event.recurrence_id.is_some() && event.recurrence_id == target.recurrence_id)
        .or(master)
        .ok_or_else(|| CommandError::rejected("That event is no longer here"))?;
    let rule = master.and_then(|master| master.repeat.clone());
    let repeat = fields.repeat.clone().to().filter(|wanted| *wanted != rule);
    if repeat.is_some() && matches!(scope, Scope::This(_)) {
        return Err(CommandError::rejected(
            "Choose this and following, or all of them, to change how it repeats",
        ));
    }
    let starts_repeating =
        matches!(repeat, Some(Some(_))) && !master.is_some_and(|master| master.recurs);
    let timing = match (held.all_day, fields.all_day) {
        (false, true) => Some(Timing::Days),
        (true, false) => Some(Timing::In(zone_name().unwrap_or_else(|| "UTC".to_owned()))),
        // A rule counted in UTC drifts an hour off the person's clock twice a year.
        (false, false) if starts_repeating && held.zone.is_none() => zone_name().map(Timing::In),
        _ => None,
    };
    let length = fields.end.duration_since(fields.start);
    let shift = fields.start.duration_since(target.occurrence.start);
    let minutes: Vec<i64> = crate::calendar::minutes_before(held);
    Ok(Edits {
        title: Some(fields.title.clone()),
        location: Some(fields.location.clone()),
        notes: Some(fields.notes.clone()),
        shift: (!shift.is_zero()).then_some(shift),
        length: Some(if fields.all_day {
            whole_days(length)
        } else {
            length
        }),
        timing,
        repeat,
        alarms: fields
            .reminders
            .clone()
            .to()
            .filter(|wanted| *wanted != minutes),
        attendees: (!same_people(held, &fields.attendees)).then(|| fields.attendees.clone()),
        organiser,
        ..Edits::default()
    })
}

impl Actions {
    pub(super) async fn save_event(&self, save: Save<'_>) -> Result<Changed, CommandError> {
        let fields = save
            .fields
            .ok_or_else(|| CommandError::rejected("Fill in the event first"))?;
        if fields.end < fields.start {
            return Err(CommandError::rejected(
                "An event cannot end before it starts",
            ));
        }
        if fields.title.trim().is_empty() {
            return Err(CommandError::rejected("Give the event a title"));
        }
        if save.send && fields.attendees.is_empty() {
            return Err(CommandError::rejected("Add someone to invite first"));
        }
        let now = super::now();
        let (connection, _permit) = self.connect().await?;
        let (event, calendar, mut inverse, kind) = match save.event {
            None => {
                let calendars = CalendarRepository::new(&connection);
                let (calendar, default_alarm) = match save.calendar {
                    Some(calendar) => (
                        calendar,
                        calendars
                            .list()
                            .await
                            .map_err(store_failure)?
                            .into_iter()
                            .find(|listed| listed.id == calendar)
                            .and_then(|listed| listed.default_alarm_minutes),
                    ),
                    None => {
                        let local = calendars.local().await.map_err(store_failure)?;
                        (local.id, local.default_alarm_minutes)
                    }
                };
                let alarms = fields
                    .reminders
                    .clone()
                    .to()
                    .unwrap_or_else(|| default_alarm.map(i64::from).into_iter().collect());
                let repeat = fields.repeat.clone().to().flatten();
                let from = organiser(&connection, calendar).await?;
                let ics = postio_calendar::new_object(
                    &NewEvent {
                        uid: postio_model::outgoing::unique_at("postio.invalid"),
                        title: fields.title.clone(),
                        start: fields.start,
                        end: fields.end,
                        all_day: fields.all_day,
                        location: fields.location.clone(),
                        notes: fields.notes.clone(),
                        organiser: from.map(|(_, identity)| identity.address),
                        attendees: fields.attendees.clone(),
                        alarms,
                        zone: repeat.as_ref().and_then(|_| zone_name()),
                        repeat,
                    },
                    now,
                    &jiff::tz::TimeZone::system(),
                );
                let event = put(&connection, calendar, &ics, None, now).await?;
                let change = record(
                    &connection,
                    Some(event),
                    calendar,
                    ChangeKind::Create,
                    None,
                    now,
                )
                .await?;
                (event, calendar, vec![revert(change)], UndoKind::AddEvent)
            }
            Some(target) => {
                let before = held(&connection, target.occurrence.event).await?;
                let scope = scope_of(target, save.scope, before.recurs)?;
                let from = organiser(&connection, before.calendar)
                    .await?
                    .map(|(_, identity)| identity.address);
                let edited = postio_calendar::patch(
                    &before.object,
                    &edits(target, fields, &before.object, &scope, from)?,
                    &scope,
                    &jiff::tz::TimeZone::system(),
                )
                .map_err(refused)?;
                match save.calendar.filter(|to| *to != before.calendar) {
                    None => {
                        let inverse = self
                            .replace(
                                &connection,
                                &before,
                                &edited.object,
                                edited.split.as_deref(),
                                now,
                            )
                            .await?;
                        (before.id, before.calendar, inverse, UndoKind::SaveEvent)
                    }
                    Some(to) => {
                        let (event, inverse) = self
                            .rehome(&connection, &before, &edited.object, &scope, to, now)
                            .await?;
                        (event, to, inverse, UndoKind::SaveEvent)
                    }
                }
            }
        };
        tracing::info!(event = event.get(), "saved an event");
        if !save.send {
            return Ok(Changed {
                kind,
                inverse,
                lasts: None,
            });
        }
        let draft = self
            .invite(&connection, event, calendar, fields, now)
            .await?;
        inverse.push(Command::CancelSend { draft: Some(draft) });
        Ok(Changed {
            kind: UndoKind::InviteToEvent,
            inverse,
            lasts: Some(RSVP_WINDOW),
        })
    }

    /// A copy on the other calendar and a delete on this one: a server that schedules would
    /// tell the guests it was cancelled, so an event with guests does not move.
    async fn rehome(
        &self,
        connection: &Connection,
        before: &HeldEvent,
        object: &[u8],
        scope: &Scope,
        to: CalendarId,
        now: Timestamp,
    ) -> Result<(EventId, Vec<Command>), CommandError> {
        if *scope != Scope::All {
            return Err(CommandError::rejected(
                "Choose all of them to move a repeating event to another calendar",
            ));
        }
        let guests = postio_calendar::parse_object(object)
            .map_err(refused)?
            .iter()
            .any(|event| !event.attendees.is_empty());
        if guests {
            return Err(CommandError::rejected(
                "An event with guests stays on its calendar",
            ));
        }
        let writable = CalendarRepository::new(connection)
            .list()
            .await
            .map_err(store_failure)?
            .into_iter()
            .any(|listed| listed.id == to && listed.writable);
        if !writable {
            return Err(CommandError::rejected("That calendar is read-only"));
        }
        let left = record(
            connection,
            Some(before.id),
            before.calendar,
            ChangeKind::Delete,
            Some(before),
            now,
        )
        .await?;
        forget(connection, before.id).await?;
        let unsent = HeldEvent {
            href: None,
            etag: None,
            ..before.clone()
        };
        let event = put(connection, to, object, Some(&unsent), now).await?;
        let arrived = record(connection, Some(event), to, ChangeKind::Create, None, now).await?;
        tracing::info!(event = event.get(), "moved an event to another calendar");
        Ok((event, vec![revert(arrived), revert(left)]))
    }

    async fn replace(
        &self,
        connection: &Connection,
        before: &HeldEvent,
        object: &[u8],
        split: Option<&[u8]>,
        now: Timestamp,
    ) -> Result<Vec<Command>, CommandError> {
        put(connection, before.calendar, object, Some(before), now).await?;
        let change = record(
            connection,
            Some(before.id),
            before.calendar,
            ChangeKind::Update,
            Some(before),
            now,
        )
        .await?;
        let mut inverse = vec![revert(change)];
        if let Some(split) = split {
            let added = put(connection, before.calendar, split, None, now).await?;
            let change = record(
                connection,
                Some(added),
                before.calendar,
                ChangeKind::Create,
                None,
                now,
            )
            .await?;
            inverse.push(revert(change));
        }
        Ok(inverse)
    }

    async fn invite(
        &self,
        connection: &Connection,
        event: EventId,
        calendar: CalendarId,
        fields: &EventFields,
        now: Timestamp,
    ) -> Result<postio_model::DraftId, CommandError> {
        let (account, identity) = organiser(connection, calendar)
            .await?
            .ok_or_else(|| CommandError::rejected("Add an account to send invitations from"))?;
        let object = CalendarRepository::new(connection)
            .held(event)
            .await
            .map_err(store_failure)?
            .ok_or_else(|| CommandError::rejected("That event is no longer here"))?
            .object;
        let ics = postio_calendar::request(&object, Method::Request).map_err(refused)?;
        let text = invitation_text(fields, &identity);
        let notice = Notice {
            to: fields.attendees.clone(),
            subject: format!("Invitation: {}", fields.title),
            text,
            ics,
        };
        queue_notice(connection, &account, &identity, notice, now).await
    }

    async fn tell_guests(
        &self,
        connection: &Connection,
        before: &HeldEvent,
        announce: (&[u8], Method),
        did: &str,
        now: Timestamp,
    ) -> Result<Option<postio_model::DraftId>, CommandError> {
        let schedules = CalendarRepository::new(connection)
            .list()
            .await
            .map_err(store_failure)?
            .into_iter()
            .any(|known| known.id == before.calendar && known.schedules);
        if schedules {
            return Ok(None);
        }
        let accounts = AccountRepository::new(connection)
            .list_enabled()
            .await
            .map_err(store_failure)?;
        let events = postio_calendar::parse_object(&before.object).map_err(refused)?;
        let Some(event) = events
            .iter()
            .find(|event| event.recurrence_id.is_none())
            .or(events.first())
        else {
            return Ok(None);
        };
        let postio_model::calendar::EventRole::Organiser { .. } =
            crate::calendar::role_of(event, &accounts)
        else {
            return Ok(None);
        };
        let Some((account, identity)) = organiser(connection, before.calendar).await? else {
            return Ok(None);
        };
        let mut to: Vec<postio_model::EmailAddress> = Vec::new();
        for attendee in events.iter().flat_map(|event| &event.attendees) {
            let theirs = !accounts
                .iter()
                .any(|account| account.owns_address(&attendee.address));
            if theirs && !to.iter().any(|kept| kept.same_address(&attendee.address)) {
                to.push(attendee.address.clone());
            }
        }
        if to.is_empty() {
            return Ok(None);
        }
        let (object, method) = announce;
        let ics = postio_calendar::request(object, method).map_err(refused)?;
        let subject = match method {
            Method::Cancel => format!("Cancelled: {}", event.title),
            Method::Request | Method::Other => format!("Updated: {}", event.title),
        };
        let notice = Notice {
            to,
            subject,
            text: format!("{} {did} {}.", sender_name(&identity), event.title),
            ics,
        };
        let draft = queue_notice(connection, &account, &identity, notice, now).await?;
        tracing::info!(event = before.id.get(), "told an event's guests");
        Ok(Some(draft))
    }

    pub(super) async fn propose_time(
        &self,
        target: &EventTarget,
        start: Timestamp,
    ) -> Result<Changed, CommandError> {
        let now = super::now();
        let (connection, _permit) = self.connect().await?;
        let before = held(&connection, target.occurrence.event).await?;
        let invitation = postio_calendar::parse(&before.object).map_err(refused)?;
        let organiser = invitation
            .organizer
            .clone()
            .ok_or_else(|| CommandError::rejected("That event has no organiser to ask"))?;
        let accounts = AccountRepository::new(&connection)
            .list_enabled()
            .await
            .map_err(store_failure)?;
        if accounts
            .iter()
            .any(|account| account.owns_address(&organiser))
        {
            return Err(CommandError::rejected(
                "You organise this event, so move it instead",
            ));
        }
        let (account, identity, attendee) = accounts
            .iter()
            .find_map(|account| {
                invitation.attendees.iter().find_map(|listed| {
                    if !account.owns_address(&listed.address) {
                        return None;
                    }
                    let identity = account
                        .identities
                        .iter()
                        .find(|identity| identity.address.same_address(&listed.address))
                        .or_else(|| account.default_identity())?;
                    Some((account, identity, listed.address.clone()))
                })
            })
            .ok_or_else(|| {
                CommandError::rejected(
                    "That event does not invite an address you send from, so there is nobody \
                     to propose as",
                )
            })?;
        let occurrence = CalendarRepository::new(&connection)
            .occurrence(target.occurrence)
            .await
            .map_err(store_failure)?
            .ok_or_else(|| CommandError::rejected("That event has changed since"))?;
        let length = occurrence.end.duration_since(occurrence.start);
        let ics = postio_calendar::counter(&invitation, &attendee, start, start + length);
        let title = invitation.summary.clone().unwrap_or_default();
        let draft = queue_notice(
            &connection,
            account,
            identity,
            Notice {
                to: vec![organiser],
                subject: format!("New time proposed: {title}"),
                text: format!("{} proposes a new time for {title}.", sender_name(identity)),
                ics,
            },
            now,
        )
        .await?;
        tracing::info!(event = before.id.get(), "proposed a new time");
        Ok(Changed {
            kind: UndoKind::ProposeTime,
            inverse: vec![Command::CancelSend { draft: Some(draft) }],
            lasts: Some(RSVP_WINDOW),
        })
    }

    pub(super) async fn answer_event(
        &self,
        target: &EventTarget,
        answer: postio_calendar::Answer,
    ) -> Result<Changed, CommandError> {
        let (kind, partstat, subject, said) = match answer {
            postio_calendar::Answer::Accept => {
                (UndoKind::Accept, "ACCEPTED", "Accepted", "accepted")
            }
            postio_calendar::Answer::Decline => {
                (UndoKind::Decline, "DECLINED", "Declined", "declined")
            }
            postio_calendar::Answer::Tentative => (
                UndoKind::Tentative,
                "TENTATIVE",
                "Tentative",
                "tentatively accepted",
            ),
        };
        let now = super::now();
        let (connection, _permit) = self.connect().await?;
        let before = held(&connection, target.occurrence.event).await?;
        let invitation = postio_calendar::parse(&before.object).map_err(refused)?;
        let organiser = invitation
            .organizer
            .clone()
            .ok_or_else(|| CommandError::rejected("That event names no organiser to answer"))?;
        let accounts = AccountRepository::new(&connection)
            .list_enabled()
            .await
            .map_err(store_failure)?;
        let (account, identity, attendee) = accounts
            .iter()
            .find_map(|account| {
                invitation.attendees.iter().find_map(|listed| {
                    if !account.owns_address(&listed.address) {
                        return None;
                    }
                    let identity = account
                        .identities
                        .iter()
                        .find(|identity| identity.address.same_address(&listed.address))
                        .or_else(|| account.default_identity())
                        .cloned()
                        .unwrap_or_else(|| Identity::new(account.id, account.address.clone()));
                    Some((account, identity, listed.address.clone()))
                })
            })
            .ok_or_else(|| {
                CommandError::rejected(
                    "That invitation does not name any address you send from, so there is \
                     nobody to answer as",
                )
            })?;
        let ics = postio_calendar::answered(&before.object, &attendee.address, partstat)
            .map_err(|_| CommandError::rejected("Postio could not write that answer"))?;
        store_object_on(
            &connection,
            NewObject {
                calendar: before.calendar,
                ics: &ics,
                href: before.href.clone(),
                etag: before.etag.clone(),
                my_partstat: Some(partstat.to_owned()),
                source_message: before.source_message,
            },
            &jiff::tz::TimeZone::system(),
            now,
        )
        .await
        .map_err(|error| CommandError::rejected(error.to_string()))?;
        let change = record(
            &connection,
            Some(before.id),
            before.calendar,
            ChangeKind::Update,
            Some(&before),
            now,
        )
        .await?;
        let mut inverse = vec![revert(change)];
        let schedules = CalendarRepository::new(&connection)
            .list()
            .await
            .map_err(store_failure)?
            .into_iter()
            .any(|calendar| calendar.id == before.calendar && calendar.schedules);
        let told = if schedules {
            None
        } else {
            let title = invitation.summary.clone().unwrap_or_default();
            Some(
                queue_notice(
                    &connection,
                    account,
                    &identity,
                    Notice {
                        to: vec![organiser],
                        subject: format!("{subject}: {title}"),
                        text: format!("{} has {said} this invitation.", sender_name(&identity)),
                        ics: postio_calendar::reply(&invitation, &attendee, answer),
                    },
                    now,
                )
                .await?,
            )
        };
        tracing::info!(
            event = before.id.get(),
            schedules,
            "answered an invitation from sync"
        );
        Ok(told_too(kind, &mut inverse, told))
    }

    pub(super) async fn delete_event(
        &self,
        target: &EventTarget,
        scope: Option<EditScope>,
        tell_guests: bool,
    ) -> Result<Changed, CommandError> {
        let now = super::now();
        let (connection, _permit) = self.connect().await?;
        let before = held(&connection, target.occurrence.event).await?;
        let scope = scope_of(target, scope, before.recurs)?;
        let rest = postio_calendar::remove(&before.object, &scope).map_err(refused)?;
        let mut inverse = match &rest {
            Some(rest) => self.replace(&connection, &before, rest, None, now).await?,
            None => {
                let change = record(
                    &connection,
                    Some(before.id),
                    before.calendar,
                    ChangeKind::Delete,
                    Some(&before),
                    now,
                )
                .await?;
                forget(&connection, before.id).await?;
                vec![revert(change)]
            }
        };
        let told = match (tell_guests, &rest) {
            (false, _) => None,
            (true, Some(rest)) => {
                self.tell_guests(
                    &connection,
                    &before,
                    (rest, Method::Request),
                    "cancelled some of",
                    now,
                )
                .await?
            }
            (true, None) => {
                self.tell_guests(
                    &connection,
                    &before,
                    (&before.object, Method::Cancel),
                    "cancelled",
                    now,
                )
                .await?
            }
        };
        tracing::info!(event = before.id.get(), "deleted an event");
        Ok(told_too(UndoKind::DeleteEvent, &mut inverse, told))
    }

    pub(super) async fn move_event(
        &self,
        target: &EventTarget,
        start: Timestamp,
        scope: Option<EditScope>,
        tell_guests: bool,
    ) -> Result<Changed, CommandError> {
        let now = super::now();
        let (connection, _permit) = self.connect().await?;
        let before = held(&connection, target.occurrence.event).await?;
        let scope = scope_of(target, scope, before.recurs)?;
        let edits = Edits {
            shift: Some(start.duration_since(target.occurrence.start)),
            ..Edits::default()
        };
        let edited = postio_calendar::patch(
            &before.object,
            &edits,
            &scope,
            &jiff::tz::TimeZone::system(),
        )
        .map_err(refused)?;
        let mut inverse = self
            .replace(
                &connection,
                &before,
                &edited.object,
                edited.split.as_deref(),
                now,
            )
            .await?;
        let told = if tell_guests {
            self.tell_guests(
                &connection,
                &before,
                (&edited.object, Method::Request),
                "moved",
                now,
            )
            .await?
        } else {
            None
        };
        Ok(told_too(UndoKind::MoveEvent, &mut inverse, told))
    }

    /// The note is the store's alone. The reminders are alarms in the guest's own copy, which a
    /// server keeps for them and tells nobody of (RFC 6638 3.2.2.1).
    pub(super) async fn note_event(
        &self,
        target: &EventTarget,
        note: &str,
        reminders: &postio_model::calendar::Change<Vec<i64>>,
    ) -> Result<Changed, CommandError> {
        let now = super::now();
        let (connection, _permit) = self.connect().await?;
        let calendars = CalendarRepository::new(&connection);
        let before = calendars
            .held(target.occurrence.event)
            .await
            .map_err(store_failure)?
            .ok_or_else(|| CommandError::rejected("That event is no longer here"))?;
        let held = postio_calendar::parse_object(&before.object).map_err(refused)?;
        let minutes = held
            .iter()
            .find(|event| event.recurrence_id.is_none())
            .or(held.first())
            .map(crate::calendar::minutes_before)
            .unwrap_or_default();
        let alarms = reminders.clone().to().filter(|wanted| *wanted != minutes);
        if alarms.is_some() && !before.writable {
            return Err(CommandError::rejected("That calendar is read-only"));
        }
        let was = calendars
            .private_note(before.id)
            .await
            .map_err(store_failure)?;
        let note = note.trim();
        calendars
            .set_private_note(before.id, (!note.is_empty()).then_some(note))
            .await
            .map_err(store_failure)?;
        let mut inverse = vec![Command::NoteEvent {
            event: target.clone(),
            note: was.unwrap_or_default(),
            reminders: postio_model::calendar::Change::Keep,
        }];
        if alarms.is_some() {
            let edits = Edits {
                alarms,
                ..Edits::default()
            };
            let edited = postio_calendar::patch(
                &before.object,
                &edits,
                &Scope::All,
                &jiff::tz::TimeZone::system(),
            )
            .map_err(refused)?;
            inverse.extend(
                self.replace(&connection, &before, &edited.object, None, now)
                    .await?,
            );
        }
        tracing::info!(event = before.id.get(), "kept a guest's note");
        Ok(Changed {
            kind: UndoKind::NoteEvent,
            inverse,
            lasts: None,
        })
    }

    pub(super) async fn duplicate_event(&self, event: EventId) -> Result<Changed, CommandError> {
        let now = super::now();
        let (connection, _permit) = self.connect().await?;
        let calendars = CalendarRepository::new(&connection);
        let original = calendars
            .held(event)
            .await
            .map_err(store_failure)?
            .ok_or_else(|| CommandError::rejected("That event is no longer here"))?;
        let calendar = if original.writable {
            original.calendar
        } else {
            calendars.local().await.map_err(store_failure)?.id
        };
        let copy = postio_calendar::with_uid(
            &original.object,
            &postio_model::outgoing::unique_at("postio.invalid"),
        )
        .map_err(refused)?;
        let added = put(&connection, calendar, &copy, None, now).await?;
        let change = record(
            &connection,
            Some(added),
            calendar,
            ChangeKind::Create,
            None,
            now,
        )
        .await?;
        Ok(Changed {
            kind: UndoKind::DuplicateEvent,
            inverse: vec![revert(change)],
            lasts: None,
        })
    }

    pub(super) async fn revert_event_change(
        &self,
        change: EventChangeId,
    ) -> Result<Changed, CommandError> {
        let now = super::now();
        let (connection, _permit) = self.connect().await?;
        let calendars = CalendarRepository::new(&connection);
        let change = calendars
            .change(change)
            .await
            .map_err(store_failure)?
            .ok_or_else(|| CommandError::rejected("There is nothing left to undo there"))?;
        let current = match change.event {
            Some(event) => calendars.held(event).await.map_err(store_failure)?,
            None => None,
        };
        match (change.kind, current, change.base) {
            (ChangeKind::Create, Some(current), _) => {
                unanswer(&connection, &current).await?;
                record(
                    &connection,
                    Some(current.id),
                    current.calendar,
                    ChangeKind::Delete,
                    Some(&current),
                    now,
                )
                .await?;
                forget(&connection, current.id).await?;
            }
            (ChangeKind::Update, Some(current), Some(base)) => {
                put(&connection, current.calendar, &base, Some(&current), now).await?;
                unanswer(&connection, &current).await?;
                record(
                    &connection,
                    Some(current.id),
                    current.calendar,
                    ChangeKind::Update,
                    Some(&current),
                    now,
                )
                .await?;
            }
            (ChangeKind::Delete, None, Some(base)) => {
                let back = put(&connection, change.calendar, &base, None, now).await?;
                record(
                    &connection,
                    Some(back),
                    change.calendar,
                    ChangeKind::Create,
                    None,
                    now,
                )
                .await?;
            }
            _ => return Err(CommandError::rejected("That event has changed since")),
        }
        Ok(Changed {
            kind: UndoKind::SaveEvent,
            inverse: Vec::new(),
            lasts: None,
        })
    }
}

struct Notice {
    to: Vec<postio_model::EmailAddress>,
    subject: String,
    text: String,
    ics: Vec<u8>,
}

async fn queue_notice(
    connection: &Connection,
    account: &Account,
    identity: &Identity,
    notice: Notice,
    now: Timestamp,
) -> Result<postio_model::DraftId, CommandError> {
    let mut draft = Draft::new(account.id);
    draft.use_identity(identity);
    draft.kind = DraftKind::New;
    draft.to = notice.to;
    draft.subject = notice.subject;
    draft.body.text = Some(notice.text);
    draft.calendar_reply = Some(String::from_utf8_lossy(&notice.ics).into_owned());
    let until = now
        .checked_add(RSVP_WINDOW)
        .map_err(|_| CommandError::rejected("That window is longer than Postio can hold"))?;
    DraftRepository::new(connection)
        .queue_send_at(&mut draft, now, until)
        .await
        .map_err(store_failure)?;
    Ok(draft.id)
}

fn told_too(
    kind: UndoKind,
    inverse: &mut Vec<Command>,
    told: Option<postio_model::DraftId>,
) -> Changed {
    let lasts = told.map(|draft| {
        inverse.push(Command::CancelSend { draft: Some(draft) });
        RSVP_WINDOW
    });
    Changed {
        kind,
        inverse: std::mem::take(inverse),
        lasts,
    }
}

fn sender_name(from: &Identity) -> String {
    if from.display_name.trim().is_empty() {
        from.address.address.clone()
    } else {
        from.display_name.clone()
    }
}

fn invitation_text(fields: &EventFields, from: &Identity) -> String {
    let who = sender_name(from);
    let at = fields
        .start
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .strftime("%a %-d %b %Y, %H:%M");
    let place = if fields.location.trim().is_empty() {
        String::new()
    } else {
        format!(", {}", fields.location)
    };
    format!("{who} invites you to {}: {at}{place}.", fields.title)
}

async fn unanswer(connection: &Connection, event: &HeldEvent) -> Result<(), CommandError> {
    let (Some(message), Some(_)) = (event.source_message, &event.my_partstat) else {
        return Ok(());
    };
    postio_storage::repository::MarkerRepository::new(connection)
        .answer(message, None, None)
        .await
        .map_err(store_failure)?;
    Ok(())
}
