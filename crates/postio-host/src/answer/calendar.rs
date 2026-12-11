//! Calendar request handlers for [`Inner::answer`].

use postio_client::protocol::{Req, Resp};

use crate::{Inner, calendar};

impl Inner {
    pub(super) async fn answer_calendar(&self, request: Req) -> Resp {
        match request {
            Req::AgendaPage { anchor, limit } => match calendar::agenda_page(
                &self.wiring.database,
                anchor,
                limit,
                &jiff::tz::TimeZone::system(),
                jiff::Timestamp::now(),
            )
            .await
            {
                Ok(page) => Resp::AgendaPage(page),
                Err(error) => Resp::Failed(error),
            },
            Req::Calendars => match calendar::calendars(&self.wiring.database).await {
                Ok(list) => Resp::Calendars(list),
                Err(error) => Resp::Failed(error),
            },
            Req::SetCalendarShown { calendar, shown } => {
                match calendar::set_calendar_shown(&self.wiring.database, calendar, shown).await {
                    Ok(list) => Resp::Calendars(list),
                    Err(error) => Resp::Failed(error),
                }
            }
            Req::SetCalendarReminder { calendar, minutes } => {
                match calendar::set_calendar_reminder(&self.wiring.database, calendar, minutes)
                    .await
                {
                    Ok(list) => Resp::Calendars(list),
                    Err(error) => Resp::Failed(error),
                }
            }
            Req::CalendarOffers => {
                match postio_session::calendar_servers::offers(&self.wiring.database).await {
                    Ok(offers) => Resp::CalendarOffers(offers),
                    Err(error) => {
                        Resp::Failed(postio_model::listing::StoreError::new(error.to_string()))
                    }
                }
            }
            Req::TurnOnCalendars(asked) => {
                let turned = self
                    .wiring
                    .calendars
                    .turn_on(
                        &self.wiring.database,
                        self.wiring.secrets.as_ref(),
                        self.wiring.discovery.as_ref(),
                        asked,
                    )
                    .await;
                if turned.is_ok() {
                    self.calendars.sync_now();
                }
                Resp::TurnedOn(turned)
            }
            Req::TurnOffCalendars(account) => match self
                .wiring
                .calendars
                .turn_off(&self.wiring.database, self.wiring.secrets.as_ref(), account)
                .await
            {
                Ok(()) => {
                    self.wiring.events.emit(postio_core::Event::CalendarChanged);
                    Resp::Done
                }
                Err(error) => Resp::Failed(error),
            },
            Req::CalendarSync => self.calendar_sync().await,
            Req::SnoozeReminder { event, starts, due } => {
                let reminder = postio_storage::repository::DueReminder {
                    event,
                    occurrence: starts,
                    due,
                    title: String::new(),
                };
                match postio_session::reminders::snooze(
                    &self.wiring.database,
                    &reminder,
                    jiff::Timestamp::now(),
                )
                .await
                {
                    Ok(()) => {
                        self.wiring.events.emit(postio_core::Event::CalendarChanged);
                        Resp::Done
                    }
                    Err(error) => Resp::Failed(error),
                }
            }
            Req::SyncCalendarsNow => {
                self.calendars.sync_now();
                self.calendar_sync().await
            }
            Req::WorkHours => match calendar::work_hours(&self.wiring.database).await {
                Ok(hours) => Resp::WorkHours(hours),
                Err(error) => Resp::Failed(error),
            },
            Req::SetWorkHours { from, to } => {
                match calendar::set_work_hours(&self.wiring.database, (from, to)).await {
                    Ok(hours) => Resp::WorkHours(hours),
                    Err(error) => Resp::Failed(error),
                }
            }
            Req::SetCalendarDefault {
                calendar,
                default_for,
            } => match calendar::set_calendar_default(&self.wiring.database, calendar, default_for)
                .await
            {
                Ok(list) => Resp::Calendars(list),
                Err(error) => Resp::Failed(error),
            },
            Req::OccurrencesIn { from, to } => match calendar::occurrences_in(
                &self.wiring.database,
                from,
                to,
                &jiff::tz::TimeZone::system(),
                jiff::Timestamp::now(),
            )
            .await
            {
                Ok(found) => Resp::OccurrencesIn(found),
                Err(error) => Resp::Failed(error),
            },
            Req::EventConflict(event) => {
                match calendar::event_conflict(&self.wiring.database, event).await {
                    Ok(found) => Resp::EventConflict(found.map(Box::new)),
                    Err(error) => Resp::Failed(error),
                }
            }
            Req::ResolveConflict { event, resolution } => match calendar::resolve_conflict(
                &self.wiring.database,
                event,
                &resolution,
                &jiff::tz::TimeZone::system(),
                jiff::Timestamp::now(),
            )
            .await
            {
                Ok(()) => Resp::Done,
                Err(error) => Resp::Failed(error),
            },
            Req::Clashes(query) => match calendar::clashes(
                &self.wiring.database,
                query,
                &jiff::tz::TimeZone::system(),
                jiff::Timestamp::now(),
            )
            .await
            {
                Ok(found) => Resp::Clashes(found),
                Err(error) => Resp::Failed(error),
            },
            Req::EventSearch { text, limit } => match calendar::search_events(
                &self.wiring.database,
                &text,
                &jiff::tz::TimeZone::system(),
                jiff::Timestamp::now(),
                limit,
            )
            .await
            {
                Ok(found) => Resp::EventSearch {
                    entries: found.entries,
                    ignored: found.ignored,
                },
                Err(error) => Resp::Failed(error),
            },
            Req::CalendarWindow => match calendar::calendar_window(&self.wiring.database).await {
                Ok(state) => Resp::CalendarWindow(state),
                Err(error) => Resp::Failed(error),
            },
            Req::SetCalendarWindow(state) => {
                match calendar::set_calendar_window(&self.wiring.database, state).await {
                    Ok(()) => Resp::Done,
                    Err(error) => Resp::Failed(error),
                }
            }
            Req::EventDetail(cursor) => {
                match calendar::event_detail(&self.wiring.database, cursor).await {
                    Ok(detail) => Resp::EventDetail(detail.map(Box::new)),
                    Err(error) => Resp::Failed(error),
                }
            }
            _ => unreachable!("routed by answer::mod"),
        }
    }
}
