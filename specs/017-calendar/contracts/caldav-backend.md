# Contract: CalDAV and Google sync, and presets

The spec's D11, D18 and FR-030 to FR-036 and FR-052; plan R3, R5 and R10.

## The preset row (`crates/postio-account/data/providers.toml`)

```toml
[provider.icloud.calendar]
protocol = "caldav"
url = "https://caldav.icloud.com/"
schedules = true

[provider.fastmail.calendar]
protocol = "caldav"
url = "https://caldav.fastmail.com/"
schedules = true

# After iCloud and Fastmail (Q3, Q11): the Calendar API v3, not CalDAV.
[provider.gmail.calendar]
protocol = "google"
schedules = true                        # the API tells guests (sendUpdates)
oauth_scopes = ["https://www.googleapis.com/auth/calendar"]
```

The table is `[calendar]`, renamed from `[caldav]` when the Google row
lands (no compatibility: the table is build-time data).

- The schema is in `crates/postio-account/src/discovery/providers_toml.rs`,
  and `build.rs` validates it. `url` is absent for RFC 6764 discovery.
- `oauth_scopes` are requested only when the person turns that account's
  calendars on.
- A provider with no `[caldav]` table and no discovery result offers "Enter a
  calendar address" in Settings.

## Discovery and sync (`postio-dav`, tested on an in-process wire server)

| Step | Request | Asserted |
|---|---|---|
| context root | the preset's `url`, else `io-pim-discovery` RFC 6764 (SRV, TXT, `/.well-known/caldav`) | a redirect is surfaced, and is followed only to the same registrable domain |
| principal | `PROPFIND current-user-principal` | — |
| home | `PROPFIND calendar-home-set` | — |
| calendars | `PROPFIND` with depth 1: display name, colour, `supported-calendar-component-set`, `current-user-privilege-set` | non-VEVENT collections skipped; read-only ones have `writable = false` |
| first sync | `REPORT calendar-query` over the window, then `calendar-multiget` in batches of 100 | the window first, then the rest in the background |
| incremental | `REPORT sync-collection` with the token; without one, an ETag listing | only changed objects are fetched |
| write | `PUT` with `If-Match`, or `If-None-Match: *` | 412 leads to a fetch and a merge |
| delete | `DELETE` with `If-Match` | 404 counts as done |

## Google (`protocol = "google"`, plan R10; tested on recorded responses)

| Step | Request | Asserted |
|---|---|---|
| calendars | `calendarList.list` | colour, access role (`reader` and `freeBusyReader` are read-only) |
| first sync | `events.list` over the window, `singleEvents=false` | masters and their exceptions become one iCalendar object per `iCalUID` |
| incremental | `events.list` with the stored `syncToken` | only changed events; a `410 Gone` drops the token and syncs that calendar in full |
| write | `events.insert`, `events.patch` with `If-Match: <etag>` | `412` leads to a fetch and the merge; `sendUpdates=all` only from `save_and_send_event`, else `none` |
| reply | `events.patch` of the person's attendee `responseStatus` | no iTIP mail is queued |
| delete | `events.delete` with `If-Match` | `410` or `404` counts as done |
| Meet | `conferenceData.createRequest` | only when the person asked for it on that event |

The same `CalendarBackend` trait serves both: `postio-sync` cannot tell them
apart.

## Egress and credentials

- Every connection is an `egress_log` row with `subsystem = 'caldav'` or
  `'google_calendar'`, its account, host, port and outcome.
- Credentials are the account's own, from the keyring: the app password, or
  the OAuth token with the calendar scope. Neither is written to the store or
  a log.

## Tests

- **Fake backend**: every `postio-sync` calendar case.
- **The wire server** (`crates/postio-dav/tests/dav_suite/`): discovery,
  sync, 412, 403, and token expiry (`valid-sync-token` precondition failure
  leads to a full resync of that calendar).
- **Live servers**: `#[ignore]` only, with credentials from the environment,
  and never in CI's default tier.
