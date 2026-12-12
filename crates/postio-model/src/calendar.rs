use serde::{Deserialize, Serialize};

use crate::ids::{AccountId, CalendarId, EventId};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Calendar {
    pub id: CalendarId,
    pub account: Option<AccountId>,
    pub href: Option<String>,
    pub name: String,
    pub colour: Option<String>,
    pub writable: bool,
    pub shown: bool,
    pub schedules: bool,
    pub default_alarm_minutes: Option<u32>,
    pub default_for: Option<CalendarDefault>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarDefault {
    WorkHours,
    OutsideWorkHours,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewCalendar {
    pub account: Option<AccountId>,
    pub href: Option<String>,
    pub name: String,
    pub colour: Option<String>,
    pub writable: bool,
    pub schedules: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarServer {
    pub account: AccountId,
    pub url: String,
    pub username: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarOffer {
    pub account: AccountId,
    pub address: String,
    pub username: String,
    pub provider: Option<String>,
    pub kind: OfferKind,
    pub password_help: Option<String>,
    pub mail_password_serves: bool,
    pub on: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OfferKind {
    Google,
    KnownServer,
    Discovered,
}

#[derive(Clone, PartialEq, Eq)]
pub struct TurnOn {
    pub account: AccountId,
    pub address: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
}

impl std::fmt::Debug for TurnOn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TurnOn")
            .field("account", &self.account)
            .field("address", &self.address.is_some())
            .field("password", &self.password.is_some())
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TurnOnRefusal {
    NoServer,
    NotHttps,
    NeedsPassword,
    Password,
    Unreachable,
    Refused,
    Google,
    Store(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarSync {
    pub account: AccountId,
    pub synced_at: Option<jiff::Timestamp>,
    pub trouble: Option<SyncTrouble>,
    pub queued: Vec<QueuedChange>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyncTrouble {
    pub kind: TroubleKind,
    pub since: jiff::Timestamp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TroubleKind {
    Password,
    Unreachable,
    Refused,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedChange {
    pub title: Option<String>,
    pub kind: QueuedKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueuedKind {
    New,
    Changed,
    Removed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AgendaCursor {
    pub start: jiff::Timestamp,
    pub event: EventId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgendaAnchor {
    From(jiff::Timestamp),
    After(AgendaCursor),
    Before(AgendaCursor),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EventStatus {
    Confirmed,
    Tentative,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgendaEntry {
    pub event: EventId,
    pub calendar: CalendarId,
    pub calendar_name: String,
    pub colour: Option<String>,
    pub title: String,
    pub location: String,
    pub start: jiff::Timestamp,
    pub end: jiff::Timestamp,
    pub all_day: bool,
    pub floating: bool,
    pub recurrence_id: Option<String>,
    pub status: EventStatus,
    pub my_partstat: Option<String>,
    pub queued: bool,
    pub conflict: bool,
}

impl AgendaEntry {
    pub fn cursor(&self) -> AgendaCursor {
        AgendaCursor {
            start: self.start,
            event: self.event,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarMark {
    pub calendar: CalendarId,
    pub name: String,
    pub colour: Option<String>,
    pub writable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RangeOccurrence {
    pub entry: AgendaEntry,
    pub uid: String,
    pub calendars: Vec<CalendarMark>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClashQuery {
    Occurrence(AgendaCursor),
    Proposed {
        start: jiff::Timestamp,
        end: jiff::Timestamp,
        uid: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Participation {
    NeedsAction,
    Accepted,
    Declined,
    Tentative,
    Delegated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Frequency {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Repeat {
    pub frequency: Frequency,
    pub interval: u32,
    #[serde(with = "weekday_names")]
    pub weekdays: Vec<jiff::civil::Weekday>,
    pub until: Option<jiff::civil::Date>,
    pub count: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventDetail {
    pub entry: AgendaEntry,
    pub notes: String,
    pub organiser: Option<crate::EmailAddress>,
    pub attendees: Vec<(crate::EmailAddress, Participation)>,
    pub zone: Option<String>,
    pub repeat: Option<Repeat>,
    pub minutes_before: Vec<i64>,
    pub writable: bool,
    pub role: EventRole,
    pub invitation: Option<crate::ids::MessageId>,
    pub related: Vec<RelatedMail>,
    pub call: Option<String>,
    /// A guest's own note: kept in the store, never in the object or a message.
    pub private_note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum EventRole {
    #[default]
    Alone,
    Organiser {
        guests: usize,
    },
    Guest {
        organiser: crate::EmailAddress,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CalendarWindowState {
    pub popped: bool,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EventTarget {
    pub occurrence: AgendaCursor,
    pub recurrence_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EditScope {
    This,
    ThisAndFollowing,
    All,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EventFields {
    pub title: String,
    pub start: jiff::Timestamp,
    pub end: jiff::Timestamp,
    pub all_day: bool,
    pub location: String,
    pub notes: String,
    pub attendees: Vec<crate::EmailAddress>,
    /// Minutes before the start. Kept, a new event takes its calendar's default.
    pub reminders: Change<Vec<i64>>,
    pub repeat: Change<Option<Repeat>>,
}

/// What a save does to something its form may not have shown: a caller that never read the
/// rule cannot wipe it by leaving it out.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Change<T> {
    #[default]
    Keep,
    To(T),
}

impl<T> Change<T> {
    pub fn to(self) -> Option<T> {
        match self {
            Change::Keep => None,
            Change::To(value) => Some(value),
        }
    }
}

mod weekday_names {
    use jiff::civil::Weekday;
    use serde::{Deserialize, Deserializer, Serializer, de::Error, ser::SerializeSeq};

    const NAMES: [(Weekday, &str); 7] = [
        (Weekday::Monday, "Mon"),
        (Weekday::Tuesday, "Tue"),
        (Weekday::Wednesday, "Wed"),
        (Weekday::Thursday, "Thu"),
        (Weekday::Friday, "Fri"),
        (Weekday::Saturday, "Sat"),
        (Weekday::Sunday, "Sun"),
    ];

    pub fn serialize<S: Serializer>(days: &[Weekday], serializer: S) -> Result<S::Ok, S::Error> {
        let mut seq = serializer.serialize_seq(Some(days.len()))?;
        for day in days {
            let (_, name) = NAMES
                .iter()
                .find(|(d, _)| d == day)
                .expect("all seven are named");
            seq.serialize_element(name)?;
        }
        seq.end()
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<Weekday>, D::Error> {
        Vec::<String>::deserialize(deserializer)?
            .iter()
            .map(|name| {
                NAMES
                    .iter()
                    .find(|(_, short)| name.get(..3).is_some_and(|n| n.eq_ignore_ascii_case(short)))
                    .map(|(day, _)| *day)
                    .ok_or_else(|| D::Error::custom(format!("not a weekday: {name}")))
            })
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ConflictField {
    Title,
    Time,
    Repeats,
    Where,
    Notes,
    Reminder,
    Guests,
    Other(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ConflictSide {
    Mine,
    Theirs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FieldValue {
    Text(String),
    Time {
        start: jiff::Timestamp,
        end: jiff::Timestamp,
        all_day: bool,
    },
    MinutesBefore(Vec<i64>),
    People(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConflictRow {
    pub field: ConflictField,
    pub mine: FieldValue,
    pub theirs: FieldValue,
    pub both_changed: bool,
    pub merged: ConflictSide,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventConflict {
    pub event: EventId,
    pub title: String,
    pub server: String,
    pub changed_at: Option<jiff::Timestamp>,
    pub rows: Vec<ConflictRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConflictResolution {
    KeepMine,
    KeepTheirs,
    Mix(Vec<(ConflictField, ConflictSide)>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelatedMail {
    pub message: crate::ids::MessageId,
    pub subject: String,
    pub from: String,
    pub at: jiff::Timestamp,
}
