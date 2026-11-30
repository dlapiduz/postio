# Data model: Calendar

The spec's "Key Entities", made concrete. Tables go in
`crates/postio-storage/src/schema.rs`'s one declared `HEAD`; a store an
older schema wrote is resynced (`PRODUCT.md` §6). No compatibility shims.

## Types

### `postio-calendar` (pure leaf; grows)

```text
Event {
    uid: String,
    recurrence_id: Option<EventTime>,   // set on an exception (an overridden occurrence)
    title: String,
    start: EventTime, end: EventTime,   // EventTime and Zone are the existing types
    all_day: bool,
    rule: Option<Recurrence>,           // RRULE, RDATE, EXDATE, as the library models them
    location: String, notes: String,
    organiser: Option<Attendee>, attendees: Vec<Attendee>,   // Attendee and PartStat are existing
    alarms: Vec<Alarm>,
    sequence: u32, dtstamp: Instant,
    status: Status,                     // Confirmed | Tentative | Cancelled
}
Alarm { trigger: Trigger, action: AlarmAction }   // Display | Audio | Email (Email is never acted on)
Trigger = Before(Duration) | After(Duration) | At(Instant)
Occurrence { uid, recurrence_id: Option<EventTime>, start_utc: Instant, end_utc: Instant, all_day, floating: bool }

parse_object(ics: &[u8]) -> Result<Vec<Event>, CalendarError>     // a VCALENDAR with a master and exceptions
expand(events: &[Event], window: Range<Instant>, zone: &Zone) -> Vec<Occurrence>
patch(ics: &[u8], change: &Change) -> Vec<u8>                        // byte-faithful: only modelled fields change
merge(base: &[u8], ours: &[u8], theirs: &[u8]) -> Merge              // Clean(Vec<u8>) | Conflict { ours, theirs }
request(event: &Event, method: Method) -> Vec<u8>                    // iTIP REQUEST, CANCEL; `reply` exists
Change = Fields(FieldEdits) | ThisOccurrence(FieldEdits) | ThisAndFollowing(FieldEdits) | Delete(Scope)
Scope = This | ThisAndFollowing | All
```

`expand` is idempotent over a window. `patch` and `merge` keep every
property and component Postio does not model byte for byte (spec FR-014).
The library behind them is S1's choice. Its types never cross the crate's
edge, as today.

### `postio-dav` (new protocol crate, slice C)

```text
trait CalendarBackend {
    async fn discover(&self, account: &CalendarAccount) -> Result<Vec<RemoteCalendar>, DavError>;
    async fn sync(&self, calendar: &RemoteCalendar, token: Option<&SyncToken>) -> Result<SyncPage, DavError>;
    async fn fetch(&self, calendar: &RemoteCalendar, hrefs: &[Href]) -> Result<Vec<RemoteObject>, DavError>;
    async fn put(&self, object: &OutgoingObject, precondition: Precondition) -> Result<ETag, DavError>;
    async fn delete(&self, href: &Href, etag: &ETag) -> Result<(), DavError>;
}
RemoteCalendar { href, display_name, colour: Option<String>, writable: bool, components: Vec<String>, schedules: bool }
SyncPage { changed: Vec<(Href, ETag)>, removed: Vec<Href>, token: Option<SyncToken>, more: bool }
Precondition = IfMatch(ETag) | IfNoneMatch
DavError = Auth | NotFound | PreconditionFailed | Forbidden | Server(u16) | Network(String)
```

`postio-sync` sees only the trait. A fake implements it for every sync test,
and an in-process wire server tests the real one.

### `postio-ui::calendar` (view models)

```text
AgendaRow = DayHeading { date, label } | Occurrence { id, time_label, title, calendar_name, colour_mark, location, chip: Option<Chip>, queued: bool }
Chip = Invite | Tentative | Declined | Clashes(String) | Moved(String) | Cancelled
EventView { title, when_label, zone_label: Option<String>, repeat_label: Option<String>, location, people: Vec<PersonRow>, notes, calendar_name, reminders: Vec<String>, verbs: Vec<CommandId> }
CalendarStrip = Synced { last } | Syncing { calendar, done, total } | Offline { waiting } | Failing { calendar, error, retry_key }
```

`AgendaRow` and `EventView` stay for the terminal. The graphical apps draw
the grid below.

### `postio-ui::calendar::grid` (pure layout, T039)

Inputs are occurrences from `occurrences_in` and the frontend's geometry as
integers (column widths and the hour's height, in points). Outputs carry no
time library type: days are `DayNumber` (days since 1970-01-01, an `i32`),
times are minutes from the grid's local midnight as the clock shows them.

```text
GridGeometry { width: u32, hour_height: u32, gutter: u32 }          // 44 and 62 at 1440×900
Columns = plan(anchor, geometry) | day(anchor) | week(anchor) -> Vec<Column>
Column { day: DayNumber, x: u32, width: u32, today: bool, header: DayHeader, all_day: Vec<AllDayChip>, cards: Vec<Card> }
DayHeader { weekday: String, date: String, summary: Option<String>, load: LoadBar }   // summary only where it fits
Card { event: EventId, start_minute: u16, end_minute: u16, lane: u8, lanes: u8, content: CardContent,
       title: String, time: String, calendar: String, extra: Option<String>, avatars: Vec<String>,
       colour: ColourToken, invitation: bool, accessible: String }
CardContent = TitleOnly | TitleTime | TitleTimeCalendar | WithExtra | WithPeople   // by width ≥ 160, then height 34, 56, 84
NowLine { column: usize, minute: u16, label: String }
LoadBar { meeting_permille: u16, focus_permille: u16, text: String }
Month = month(anchor) -> Vec<MonthCell { day, today, weekend, in_month, events: Vec<MonthLine>, more: u16, load: LoadBar }>   // 35 or 42
```

- **Lanes**: occurrences that overlap share the column in lanes; `j` order
  is start, then end, then title (T039).
- **Load** (spec D13) is computed from the same occurrences, never stored:
  - a meeting is a timed occurrence that is not declined and not
    `TRANSP:TRANSPARENT`; all-day ones do not count;
  - meeting minutes are the union of meetings within the day;
  - free minutes are the working day (`calendar.work_hours`) less the
    meeting minutes inside it, never below zero;
  - focus minutes are task blocks, zero until the tasks slice;
  - the bar is meeting and focus minutes over the working day, capped at
    1000‰. Its text is the summary ("6 meetings · 1h 30m free").
- **The week summary** sums the seven days' meeting minutes ("This week: 14h
  meetings"); Month sums its days.

### `postio-ui::calendar` (the other surfaces)

```text
DetailPanel { calendar_line, title, when, countdown: Option<String>, verbs: Vec<CommandId>, role: Role,
              people: Vec<PersonRow>, where_rows: Vec<WhereRow>, related: Vec<RelatedMail>, private_note: Option<String> }
Role = Organiser | Guest { organiser } | Invited | ReadOnly
InvitationPopover { calendar_line, title, when, overlaps: Vec<Overlap { event, title, time, calendar, mine: bool }>,
                    invited: u16, going: u16, people: Vec<PersonRow>, mail: Option<RelatedMail> }
QuickAdd { line: String, fields: Vec<ParsedField { kind, value, source }>, calendar: CalendarChoice { calendar, why }, strip: DayStrip }
FieldKind = What | When | Where | Calendar | Invite | Reminder
ConflictTable { title, theirs_label: String, rows: Vec<ConflictRow { field, mine, theirs, differs: bool, chosen: Side }> }
CalendarsPopover { groups: Vec<AccountGroup { label, calendars: Vec<CalendarRow { id, name, colour, note, shown, digit: Option<u8> }> }>, shown: u16, total: u16 }
AccountStatus = Healthy { synced_at_label } | Waiting { changes: u16 } | Broken { reason, fix: CommandId, since_label }
```

`theirs_label` is the provider and when it changed ("iCloud, changed 10:41"),
naming a device only when the server's copy says one.

### The Mac's boundary (`postio-ffi`)

Only `postio-ui`'s strings, ids (`EventId`, `CalendarId`, `CommandId`),
`DayNumber`, minute offsets, lanes and enums cross. No `chrono` or `jiff`
type does, in either direction: Swift sends commands and geometry, and
draws what comes back. An `ffi_suite` case asserts the calendar surface's
exported types.

### `postio-focus` (behaviour)

```text
Section = Mail | Calendar                 // the graphical apps; the terminal has none
CalendarMode { view: View, anchor: DayNumber, cursor: Cursor, overlay: Option<Overlay>, history: History }
View = Day | Plan | Week | Month | Agenda  // Agenda is the terminal's only view; Plan is the default elsewhere
Cursor = Event(OccurrenceId) | Day(DayNumber) | None   // a day only in Month
Overlay = InvitationPopover | MonthDayPopover | CalendarsPopover | QuickAdd | Conflict(EventId)
SurfaceHost = MainWindow | OwnWindow(WindowId)   // pop out moves CalendarMode between hosts, unchanged
```

## Tables

```sql
CREATE TABLE calendars (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id    INTEGER REFERENCES accounts(id) ON DELETE CASCADE,   -- NULL: "On this computer"
    href          TEXT,                                                -- NULL for the local calendar
    name          TEXT    NOT NULL,
    colour        TEXT,
    writable      INTEGER NOT NULL DEFAULT 1,
    shown         INTEGER NOT NULL DEFAULT 1,
    schedules     INTEGER NOT NULL DEFAULT 0,                          -- from the preset row, then discovery
    default_alarm_minutes INTEGER,
    sync_token    TEXT,
    synced_at     INTEGER,
    error         TEXT,                                                -- a fixed vocabulary, never a server's body
    UNIQUE (account_id, href)
);
CREATE TABLE events (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    calendar_id   INTEGER NOT NULL REFERENCES calendars(id) ON DELETE CASCADE,
    uid           TEXT    NOT NULL,
    href          TEXT,
    etag          TEXT,
    object        BLOB    NOT NULL,     -- the iCalendar object as the server or Postio wrote it (zstd when smaller)
    title         TEXT    NOT NULL,
    starts_at     INTEGER NOT NULL,     -- the master's first instant, for ordering only
    recurs        INTEGER NOT NULL DEFAULT 0,
    status        TEXT    NOT NULL CHECK (status IN ('confirmed', 'tentative', 'cancelled')),
    my_partstat   TEXT,                 -- the person's own answer, when invited
    source_message_id INTEGER REFERENCES messages(id) ON DELETE SET NULL,   -- the invitation it came from
    UNIQUE (calendar_id, uid)
);
CREATE TABLE event_occurrences (
    event_id      INTEGER NOT NULL REFERENCES events(id) ON DELETE CASCADE,
    start_utc     INTEGER NOT NULL,
    end_utc       INTEGER NOT NULL,
    all_day       INTEGER NOT NULL,
    floating      INTEGER NOT NULL,
    recurrence_id TEXT,
    PRIMARY KEY (event_id, start_utc)
);
CREATE INDEX idx_event_occurrences_start ON event_occurrences (start_utc, event_id);
CREATE TABLE event_changes (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    event_id      INTEGER REFERENCES events(id) ON DELETE SET NULL,
    calendar_id   INTEGER NOT NULL REFERENCES calendars(id) ON DELETE CASCADE,
    kind          TEXT    NOT NULL CHECK (kind IN ('create', 'update', 'delete')),
    base_object   BLOB,                 -- what the change was made against, for the three-way merge
    base_etag     TEXT,
    state         TEXT    NOT NULL CHECK (state IN ('queued', 'sent', 'conflict', 'failed')),
    created_at    INTEGER NOT NULL
);
CREATE TABLE reminders (
    event_id      INTEGER NOT NULL REFERENCES events(id) ON DELETE CASCADE,
    occurrence_start_utc INTEGER NOT NULL,
    due_at        INTEGER NOT NULL,
    state         TEXT    NOT NULL CHECK (state IN ('pending', 'fired', 'snoozed', 'missed')),
    PRIMARY KEY (event_id, occurrence_start_utc, due_at)
);
CREATE INDEX idx_reminders_due ON reminders (state, due_at);
CREATE TABLE event_search (rowid_event INTEGER PRIMARY KEY, body TEXT NOT NULL);   -- folded title, location, notes, names
CREATE INDEX event_search_fts ON event_search USING fts (body);
```

- `egress_log.subsystem` gains `'caldav'` and `'google_calendar'`.
- `calendars` gains `default_for TEXT CHECK (default_for IN ('work_hours',
  'other_hours'))`, at most one calendar each across the store (a partial
  unique index), for spec D14.
- `events` gains `private_note TEXT`: a guest's own note (spec D4, screen
  10). It is never written into `object`, a PUT or a message.
- `settings` gains `calendar.work_hours` `{ days, start, end }`, default
  Monday to Friday 09:00 to 18:00. Load and D14 read it.
- `settings` gains the `calendar.window` row `{ popped, width, height }`
  (pop out, plan R9). No position is stored.
- The `operation_queue` carries `calendar_put` and `calendar_delete`
  operations naming an `event_changes` row. The queue drain in `postio-sync`
  calls `CalendarBackend`.

## Reads

### `occurrences_in(range)` (T051)

The read behind every grid. One range query over
`idx_event_occurrences_start`, joined to `events` and `calendars` by primary
key, for shown calendars only:

- a fixed number of statements whatever the store's size, with a count
  assertion at 50,000 occurrences;
- **UID de-duplication at read time** (spec D15): rows sharing an `events.uid`
  and a start fold into one entry that names every calendar it is on. The
  copy acted on is the writable one, preferring the one the person
  organises, then the lowest `calendars.id`. Nothing is merged in the
  store; hiding one calendar leaves the event shown from the other;
- the range is half-open, in UTC instants, and an occurrence that crosses
  either end is included.

### The clash read (T051)

`clashes(range, except)`: the person's own occurrences overlapping a range,
not declined and not transparent, from the same index. The Invite marker
(spec D6), the invitation popover's Overlaps, quick add's strip and the
Mac's chips (T047) all read it.

### The default calendar (spec D14)

A pure function in `postio-ui::calendar`:

```text
default_calendar(start: local time, invitees: &[Address], accounts: &[AccountDomains], calendars: &[CalendarRole], work_hours) -> CalendarChoice { calendar, why }
```

1. an invitee's domain equals an account's address domain → that account's
   calendar marked for either role, else its first writable calendar;
2. invitees, none matching → the `other_hours` calendar;
3. no invitees → `work_hours` inside work hours on a working day, else
   `other_hours`;
4. no calendar marked → "On this computer".

`why` is the sentence quick add shows ("lunch with a contact who isn't on
your work domain").

## Tasks (held for the tasks slice, spec D19)

Sketched so the grid leaves room; not built until the slice starts.

```text
Task { id, title, notes, due: Option<DateOrDateTime>, project: Option<String>, source: TaskSource, message: Option<MessageId>, done: bool }
TaskSource = Postio | Obsidian { path } | GoogleTasks { list } | Reminders { calendar }   // Reminders on the Mac only
TaskBlock = an event with X-POSTIO-TASK naming the task, on the calendar the person picks (default: a local Postio calendar that never syncs)
```

## Windows and paging

- **Occurrences** are materialised from a year back to two years ahead.
  Paging past either end expands more. A changed event re-expands only its
  own rows.
- **Agenda** pages by `(start_utc, event_id)` keyset over
  `idx_event_occurrences_start`, joined to `events` and `calendars` by
  primary key. That is a fixed number of statements per page, gated as
  counts.

## States

```text
Event change:  verb ─▶ store write + event_changes(queued) ─▶ emit ─▶ repaint
               drain ─▶ put/delete ─▶ 2xx: etag stored, change removed
                                   ─▶ 412: fetch theirs ─▶ merge ─▶ Clean: put again
                                                                  └▶ Conflict: state = conflict (both versions kept)
               conflict ─(dialog: 1 / 2 / Return)─▶ resolved object ─▶ queued, If-Match their ETag
Google sync:   token ─▶ events.list ─▶ 200: apply, store nextSyncToken
                                     ─▶ 410: drop token ─▶ full sync of that calendar
                                   ─▶ 403/4xx: state = failed ("Retry" / "Discard my change")
Reminder:      pending ─(due, app holds the store)─▶ fired
               pending ─(due while closed, < 12 h)─▶ missed ─(shown once at start)─▶ fired
               fired ─(Snooze 5 min)─▶ snoozed(due + 5 min) ─▶ fired
RSVP:          y/Y/alt+y ─▶ my_partstat written ─▶ calendar.schedules ? put(updated object) : outbox iTIP REPLY
Pop out:       mode in MainWindow ─pop_out─▶ OwnWindow ─pop_in or close─▶ MainWindow (CalendarMode unchanged)
```
