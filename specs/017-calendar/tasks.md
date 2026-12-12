---
description: "Task list for spec 017, calendar"
---

# Tasks: Calendar

**Input**: `specs/017-calendar/`: [spec.md](spec.md), [plan.md](plan.md)
(Phase 0 research is R1 to R9), [data-model.md](data-model.md),
[contracts/](contracts), [quickstart.md](quickstart.md)

**This file is the tracker.** These tasks get no issues (CLAUDE.md,
spec-driven work). Tick a box in the commit that finishes it. The branch
lands in slices, each with `scripts/issue-land.sh --detach --title
'feat(calendar): …'`, and stays open for the next.

**Tests are required** (constitution IV). Each implementation task follows
the task that writes its test, and that test task names what is seen red. A
test that is green on arrival is a guard, and says so.

## Conventions

- `[P]`: the task touches different files and depends on no unfinished
  task. `[USn]`: the spec's user story.
- `⛔ S1`, `⛔ S2`, `⛔ S4`: the task waits on that spike's "go". `⛔ tasks`:
  held until the maintainer starts the tasks slice (Q10). A held task is not
  started, and is not deleted. The `⛔ handoff` hold was lifted on
  2026-11-29 (Q9).
- **Struck** tasks keep their id, struck through, with one line saying why.
- **The focus-calendar handoff** is cited by its section and screen number,
  never copied into the repository. Each screen a task draws is compared
  with its PNG at 1440×900 on both platforms, and what differs is listed in
  the landing note with why.
- **Commits** end with `Refs: specs/017-calendar` and the task ids. Never
  write a closing keyword.
- **Code comments follow CLAUDE.md's rules.** A comment is a why the code
  cannot show, in at most three lines. It carries **no FR, task, slice or
  decision ids** and no narrative; those belong in the commit body. A bare
  `(ADR 0034)` or `(#2145)` after a why is allowed. Prefer a test name or an
  assert message to a comment. Test files get no `//!`. `POSTIO-CONSENT:`
  lines stay.
- **The fast tier carries most of this.** Run `scripts/test-fast.sh` between
  edits, and `cargo nextest run -p <crate> --test <suite> <case>` to confirm.
- **No test waits on the clock**: reminders use
  `#[tokio::test(start_paused = true)]`.
- **Swift** tasks run on the Mac (`macos/CLAUDE.md`).
- **Storyboards** are seen red on `main` before they are built, and
  `/ux-review` runs before landing.
- **Fixtures** use `example.com` and invented names. No test reaches a real
  server; live checks are `#[ignore]`.
- **Traps** go in `docs/gotchas/<area>.md` (`sync.md` for CalDAV, `gtk.md` for
  windows).

---

## Phase 1: Setup

- [x] T001 [P] Add calendar fixtures under `crates/postio-calendar/tests/fixtures/` (`.ics`, synthetic, `example.com`), each listed in a `README.md` there:
  - a weekly rule with an exception and EXDATEs across a DST change;
  - an all-day multi-day event;
  - a floating time;
  - a Windows zone name;
  - a zone with no VTIMEZONE;
  - unknown `X-` properties and a VTODO;
  - an `EMAIL` alarm;
  - hostile URLs in `DESCRIPTION`, `ATTACH` and `CONFERENCE`.
- [x] T002 [P] Write `storyboards/calendar/agenda-walk.toml` and `storyboards/calendar/pop-out.toml` from `contracts/calendar-mode.md`, and see both red on `main` with `scripts/storyboards.sh`

## Phase 2: Spikes (gating)

Each spike ends with a one-paragraph verdict, "go" or "no-go", appended to
the plan's research section it settles. Spike code is not merged.

- [x] T003 **S1, the iCalendar library (gates Phase 4 onward).**
  - In a scratch crate, run Pimalaya's `ical-rs` 0.7 and calcard 0.3.14 over spec 007 R9's corpus invitations and T001's fixtures.
  - Compare instants (expansion over two years), Windows zone names, byte-faithful edits of an unmodelled property, and three-way merge.
  - **Go for `ical-rs`** if its instants match. With Windows names missing, it is still a go, with a CLDR `windowsZones` table. Otherwise calcard stays.
  - Record the choice in plan R2, with its effect on #2145.
- [x] T004 [P] **S2, CalDAV through `io-webdav` (gates Phase 8).** Against a minimal wire server in a scratch crate, run:
  - discovery (current-user-principal, then home set);
  - `calendar-query` and `calendar-multiget`;
  - `sync-collection` with a token, and an expired token;
  - `PUT` with `If-Match` answered 412.

  **Go** when each works over `pimalaya-stream` with the graph's existing TLS. Record it in plan R3.
- [ ] ~~T005 [P] **S3, Google CalDAV scheduling.**~~ Struck: Google syncs through its Calendar API, not CalDAV (Q11); S4 (T074) replaces it.

## Phase 3: Foundational (blocks every story)

- [x] T006 Write failing cases in `crates/postio-core/tests/core_suite/`:
  - `Context::Calendar` and `Context::CalendarWindow`;
  - `contracts/calendar-mode.md`'s and `contracts/event-verbs.md`'s commands, not held, each with a key, a command-bar row and an accessible action;
  - no collision within a context;
  - `pop_out` and `pop_in` on one chord in different contexts.
  - `quit` on `mod+q` alone and `close_window` on `mod+w` in every context (Q5).
- [x] T007 Add the contexts and commands to `crates/postio-core/src/context.rs`, `crates/postio-core/src/command.rs` and `crates/postio-core/src/registry.rs`. Regenerate `docs/keybindings.md` (`POSTIO_UPDATE_DOCS=1 cargo test -p postio-ui`) and `crates/postio-core/tests/golden/linux-bindings.txt`. Mark `pop_out` and `pop_in` not offered in the terminal (`registry::offered_on`). Drop `quit`'s `mod+w` alternate and add `close_window` on `mod+w`, with the Apple exception for `quit` on `mod+w` removed from `registry.rs` (Q5)
- [x] T008 Write failing schema cases in `crates/postio-storage/tests/storage_suite/`, then add `calendars`, `events`, `event_occurrences`, `event_changes`, `reminders`, `event_search` and the `caldav` value of `egress_log.subsystem` to `crates/postio-storage/src/schema.rs` (`data-model.md`). Add a new `crates/postio-storage/src/repository/calendar.rs`, and create "On this computer" at store creation.

## Phase 4: User Story 1, see what is coming up (P1) 🎯 first slice ⛔ S1

**Goal**: `g e` opens Agenda over the local store.
**Independent test**: quickstart "Slice A".

- [x] T009 [P] [US1] Write failing cases in `crates/postio-calendar/src/expand.rs` over T001's fixtures: instants across DST, exceptions, EXDATEs, all-day, floating, idempotence over a window
- [x] T010 [US1] Implement `Event`, `parse_object` and `expand` in `crates/postio-calendar/src/` on S1's library, behind the crate's adapter. No library type crosses its edge.
- [x] T011 [US1] Write failing counted cases in `crates/postio-host/tests/host_suite/calendar_agenda.rs`:
  - a page is a fixed number of statements at 50,000 occurrences;
  - keyset paging;
  - expansion past the window.

  Then implement the agenda read and the occurrence materialisation in a new `crates/postio-host/src/calendar/`, and `Req::AgendaPage` and `Resp::AgendaPage` in `crates/postio-client/src/protocol.rs` and `crates/postio-client/src/api.rs`.
- [x] T012 [P] [US1] Write failing cases in `crates/postio-ui/tests/ui_suite/calendar_agenda.rs` for `AgendaRow`, `EventView` and every state string in the spec's "Every state" table, then implement them in a new `crates/postio-ui/src/calendar/`
- [x] T013 [US1] Write failing behaviour cases in a new `crates/postio-focus/src/calendar.rs`:
  - `g e` opens on today, with the cursor on the next event that has not ended;
  - `j`, `k`, `[`, `]`, `t`, `Return`;
  - `Esc` back to the same row.

  Then implement them, and wire them in `crates/postio-focus/src/surfaces.rs`.
- [x] T014 [US1] GTK: Agenda and the open event in a new `crates/postio-widgets/src/calendar/`, in the existing list language (`/gtk-design`, agent-designed per Q4 = C), with one `crates/postio-gtk/tests/focus_suite/calendar.rs` case per path. T002's `agenda-walk` goes green
- [x] T015 [P] [US1] Terminal: Agenda and the open event in a new `crates/postio-tui/src/view/calendar.rs`, with cases in `crates/postio-tui/tests/tui_suite/`
- [ ] ~~T016 [P] [US1] Mac: Agenda.~~ Struck: the Mac gets Plan, Day, Week and Month (T055, T057), never Agenda (Q9).
- [x] T017 [US1] Write failing cases in `crates/postio-index/` and `crates/postio-host/tests/host_suite/` for event search (plan R8): free text, `after:`, `before:`, `with:`, `in:`, and an operator with no event meaning giving the hint. Then implement the executor arm and `event_search`.

## Phase 5: User Story 2, invitations with clashes (P1)

**Goal**: the Invite marker names clashes, and accepting writes the event.
**Independent test**: US2 scenarios 1, 3, 4 and 5.

- [x] T018 [US2] Write failing cases in `crates/postio-host/tests/host_suite/calendar_invitations.rs`:
  - a filed invitation overlapping a local occurrence gets `Clashes`;
  - `y` writes `my_partstat` and the event, and queues one REPLY, as today;
  - `mod+z` in the window sends nothing, and removes the event;
  - an update moves the event, with `Moved`.

  Then implement them in `crates/postio-host/src/calendar/` and the marker code in `crates/postio-host/src/focus/`.
- [x] T019 [US2] Add `tentative_invite` (`alt+y`) beside `accept_invite` in `crates/postio-calendar/src/reply.rs` and the RSVP path, with cases
- [x] T020 [US2] Draw the new chips in the Linux frontends' marker (`crates/postio-gtk/src/list/row.rs`, `crates/postio-tui/src/view/list.rs`), with one frontend case each

## Phase 6: User Story 7, pop out (P2)

**Goal**: Calendar in its own window and back, with the keyboard in the
focused window.
**Independent test**: quickstart "Slice A2"; US7's scenarios.

- [x] T021 [US7] Write failing cases in `crates/postio-focus/src/` for the surface host:
  - `pop_out` moves `CalendarMode` unchanged;
  - `g e` and the mail destinations route to the window that shows them;
  - each window has its own History;
  - `Esc` at a window's root is a no-op;
  - `pop_in` and closing return the mode.
  - `close_window` pops Calendar in from its window, closes a detached composer, and in the main window does what its X does.

  Then implement a new `crates/postio-focus/src/surface_host.rs`.
- [x] T022 [US7] Write a failing case in `crates/postio-host/tests/host_suite/` for the `calendar.window` settings row (`{ popped, width, height }`, no position), then implement it
- [x] T023 [US7] GTK: the Calendar window on the window machinery ADR 0034's detached composers use, in `crates/postio-gtk/src/`. `present()` the target window with the key event's activation token. Add `crates/postio-gtk/tests/focus_suite/calendar_pop_out.rs`, one case per row of `contracts/calendar-mode.md` that pops out. T002's `pop-out` goes green. Note any compositor focus trap in `docs/gotchas/gtk.md`
- [x] T025 [US7] Run `/ux-review` on both storyboards, and fix or contest the verdicts
- [x] T026 [US7] File the follow-up that folds `detach_composer` into `pop_out`, with `scripts/issue-file.sh` (plan R9)

## Phase 7: User Story 3, management (P1)

**Goal**: create, edit, move, duplicate and delete, local-first and undoable.
**Independent test**: quickstart "Slice B"; US3 scenarios 1 to 4.

- [x] T027 [P] [US3] Write failing cases in `crates/postio-calendar/src/` for `patch` (byte-faithful edits over the `X-` and VTODO fixtures), the three recurrence scopes, and `request` (REQUEST, CANCEL), then implement them
- [x] T028 [US3] Write failing cases in `crates/postio-host/tests/host_suite/calendar_verbs.rs`, one per row of `contracts/event-verbs.md`'s rules:
  - store write and `event_changes` before the repaint, with no connection before it;
  - undo;
  - the scope picker;
  - `save_event` sends nothing;
  - `save_and_send_event` after the window.

  Then implement the verbs in `crates/postio-host/src/calendar/`.
- [x] T029 [US3] Extend the date grammar with durations ("1h", "until 4") in `crates/postio-search/src/date.rs`, with unit cases, for the editor (plan R6)
- [x] T030 [US3] The event editor dialog in GTK and the terminal, with one frontend case per path (`c`, type, `mod+s`; `v` "Next week"; `#` then `z`)

## Phase 8: User Story 4, CalDAV sync: generic, iCloud, Fastmail (P2) ⛔ S2

**Goal**: an account's calendars sync both ways.
**Independent test**: quickstart "Slice C"; US4 scenarios 1 to 3; US3
scenario 5.

- [x] T031 [US4] Create the crate `crates/postio-dav/` (the `CalendarBackend` trait, the fake, and `io-webdav`), with a `check-crate-boundaries.py` entry that keeps the store engine and toolkit out, and `postio-sync` free of `io-webdav` types. See the check fail on a deliberate `postio-storage` dependency, then remove it
- [x] T032 [US4] Write the in-process wire server and its suite, `crates/postio-dav/tests/dav_suite/`, from `contracts/caldav-backend.md`'s table, red first. Then implement the backend.
- [x] T033 [US4] Add the `[caldav]` schema to `crates/postio-account/src/discovery/providers_toml.rs` with validation, the rows for iCloud and Fastmail to `crates/postio-account/data/providers.toml`, and `io-pim-discovery`'s `rfc6764` feature in `crates/postio-account/Cargo.toml`, with `account_suite` cases
- [x] T034 [US4] Write failing cases in `crates/postio-sync/tests/sync_suite/calendar.rs` against the fake:
  - the first sync windowed, then the rest;
  - incremental by token;
  - 412, merge or conflict;
  - 403, failed;
  - `egress_log` rows with `caldav`.

  Then implement the queue drain and the poll in `crates/postio-sync/src/`, and run it from the session for each account with calendars on.
- [x] T035 [US4] Add the scheduling path to RSVP and invitations: with `calendars.schedules`, a PUT and no mail. Add the case to `crates/postio-host/tests/host_suite/calendar_invitations.rs`
- [x] T036 [US4] Settings: turn on an account's calendars, show or hide each, the default reminder, "Enter a calendar address". Do this in the settings model in `crates/postio-ui/src/` and each frontend, with cases. Show the conflict state with "Keep this one" for each version. The Mac's pane is T050.

  Settings ▸ Calendars shows or hides each calendar and marks the defaults (T064), lists the mail
  accounts without calendars with Turn on (into T070's dialog on that account), and sets each
  calendar's default reminder. Turning on asks the server first: the preset's `[calendar]` url,
  else a typed https address, else RFC 6764 from the address's domain; a typed password goes to
  the keyring as `<address>#calendar`, else the mail password serves. The terminal's pane reads
  the same model (Enter syncs now). The conflict state is T071's per-field dialog. Applying the
  default reminder to a new event that names no reminder of its own is built in the session's
  save, so every frontend has it. An account's Turn off asks first (counting the changes not yet
  synced it would lose), then forgets the server, the account's calendars and the calendar
  password; the mail password stays. GTK here; the FFI has `focus_calendars_turn_off` for T050.

## Phase 9: User Story 5, reminders (P2)

**Goal**: alarms notify while an app holds the store, and missed ones show
once.
**Independent test**: quickstart "Slice D".

- [x] T037 [US5] Write failing fake-clock cases in `crates/postio-host/tests/host_suite/calendar_reminders.rs`:
  - display and audio alarms notify;
  - email alarms do nothing;
  - snooze;
  - the missed catch-up under 12 hours, shown once;
  - nothing over 12 hours.

  Then implement the reminder timer and the `reminders` maintenance in `crates/postio-host/src/calendar/`.
- [x] T038 [US5] Deliver through the existing notifier (`crates/postio-host/src/notify.rs` and each frontend's delivery), with Open and Snooze as `open_reminder` and `snooze_reminder`, and one frontend case each. Settings states that reminders need Postio running. GTK and the terminal here; the Mac is T049

  Open and Snooze are the controller's `ReminderOpened` and `ReminderSnoozed`: Open shows the
  event in Day, Snooze queues `SnoozeReminder` to the host. GTK's notification carries both
  buttons; the terminal cannot carry buttons, so it says the reminder on the status line and to
  the desktop. The FFI gives Swift `UiEvent::ReminderDue` and `focus_reminder_open` and
  `focus_reminder_snooze` for T049.
- [x] T049 [P] [US5] Mac: reminders through `UNUserNotificationCenter` with Open and Snooze, with a `macos/Tests/PostioKitTests/` case

  The two buttons' words cross as `reminder_actions()`, a free function: the category is
  registered at launch, before any session is open. Permission is asked by the first notification
  worth showing, mail's or a reminder's, since macOS remembers a refusal for good. A press on the
  notification body opens, as Open does.
- [x] T050 [P] [US4] Mac: T036's calendar settings in `macos/Sources/PostioKit/`, with a case

## What the focus-calendar handoff changes above

The handoff arrived on 2026-11-29 and the maintainer adopted it (spec,
Q9 to Q12). Built tasks keep their ticks; what they built is changed by the
tasks below. Each line says why.

| Id | Now | Why |
|---|---|---|
| T002 | `agenda-walk` stays the terminal's; T056 writes `plan-walk` for the graphical apps | the graphical apps retire Agenda (Q9) |
| ~~T005~~ | struck | Google is not CalDAV (Q11) |
| T012, T013 | Agenda's model and behaviour are the terminal's only; T040 is the graphical behaviour | Plan is the default (Q9) |
| T014 | GTK's Agenda gives way to T041's grids | GTK moves to the handoff too (Q9) |
| ~~T016~~ | struck | the Mac gets Plan, Day, Week and Month (T055, T057), never Agenda |
| T024 | moved to Phase 10, after T057 | the Mac's pop out needs its Calendar first |
| T030 | GTK's `c` becomes quick add (T066); the editor stays on `mod+e` | quick add is how events start (D5) |
| T036 | its "Keep this one" becomes the per-field dialog (T071); its pane is drawn as screen 11 (T069) | D16, D18 |
| T039, T040, T041, T042 | unheld and widened below | Q4's hold is lifted (Q9) |
| T043 | the Google row's `[calendar]` table and scope, not `[caldav]` | Q11 |
| T047 | moved to Phase 11, with the popover | it reads T051's clash read |
| T048 | the Mac's editor for `mod+e`; `c` is T067's quick add | D5 |
| T050 | the Mac's Settings ▸ Calendars, drawn as screen 11 | D18 |

## Phase 10: The grids, read-only: Mac soonest, GTK beside it (US1, US6)

**Goal**: Plan, Day, Week and Month on the Mac and GTK from one set of
`postio-ui` models, with the sections.
**Independent test**: quickstart "Slice E"; US1 and US6 scenarios.

- [x] T051 [US1] (in progress, `feature/calendar-range`) Write failing counted cases in `crates/postio-host/tests/host_suite/calendar_range.rs`, then add `occurrences_in(range)` over `event_occurrences` in `crates/postio-storage/src/repository/calendar.rs` and `crates/postio-host/src/calendar/`:
  - a fixed number of statements at 50,000 occurrences (data-model, "Reads");
  - UID de-duplication at read time: one entry naming every calendar it is on, the writable copy acted on;
  - the clash read (`clashes(range, except)`) that the Invite marker, the popover, quick add and T047's chips use.
- [x] T039 [US6] (in progress, `feature/calendar-grid`) The grid layout as pure functions in `crates/postio-ui/src/calendar/grid.rs`, with unit cases in numbers:
  - Plan's columns (the anchor day 380, six sharing the rest), Day's and Week's;
  - the all-day row and events spanning days;
  - the now line on today only;
  - card content by size (160 wide; 34, 56 and 84 tall);
  - overlaps in lanes, and `j` order;
  - the per-day load and the week's summary (spec D13);
  - the narrow fallback.
- [x] T052 Write failing cases in `crates/postio-core/tests/core_suite/` for `contracts/calendar-mode.md`'s commands, then add them to `crates/postio-core/src/registry.rs`, `context.rs` and `command.rs`:
  - `go_to_mail` (`mod+1`) and `go_to_calendar`'s `mod+2`, graphical;
  - `calendar_day`, `calendar_plan`, `calendar_week`, `calendar_month` (`1` to `4`), graphical; retire `calendar_agenda`;
  - `calendar_previous_day`, `calendar_next_day` (`h`, `l`); `calendar_today` to `.`;
  - `email_attendees` to `E`; `reschedule_event` (`r`), `propose_time` (`p`), `join_call` (`mod+j`), `calendars_popover` (`C`, O2, confirmed);
  - `cheat_sheet` in the Calendar contexts;
  - `Context::CalendarsPopover` and `Context::EventConflict` with their commands; `keep_mine` and `keep_theirs` to `1` and `2` there once `feature/calendar` is on `main`;
  - the results tabs to `mod+alt+1` to `mod+alt+4` (O1, confirmed);
  - no collision in any context.

  The maintainer confirmed O1 and O2 on 2026-11-29. Regenerate `docs/keybindings.md` and `crates/postio-core/tests/golden/linux-bindings.txt`.

  Built for the Mac's grids: the sections, the four views, `h`, `l`, `.` and O1. The views and
  `go_to_mail` are offered on the Mac only until T041; GTK keeps `calendar_agenda` on `1`. Still
  open: `email_attendees` to `E`, `reschedule_event`, `propose_time`, `join_call`,
  `calendars_popover`, `cheat_sheet` in Calendar, and the two dialog contexts.
- [x] T040 [US1] [US6] Write failing cases in `crates/postio-focus/src/calendar.rs` and `surface_host.rs`, then implement them (`contracts/calendar-mode.md`, "Behaviour"):
  - sections: `mod+1` and `mod+2` keep each section's place; `Esc` at Calendar's root shows Mail; with Calendar popped out, `mod+2` raises its window;
  - `CalendarMode` with `View`, the anchor, the cursor and overlays (data-model);
  - Plan by default on today, the cursor on the next event that has not ended;
  - `1` to `4`, `h`, `l`, `[`, `]`, `.`, `j`, `k` across days, `Return` per view;
  - the terminal's Agenda unchanged.
- [x] T042 [US6] Month: its layout in `crates/postio-ui/src/calendar/grid.rs` (35 or 42 cells, weekends, three events and "+N more", the load line, the day's popover) and its behaviour in `crates/postio-focus/src/calendar.rs` (a day cursor, `j` and `k` a week, `Return` the popover, then Day), with cases. T057 and T041 draw it.
- [x] T053 [US1] `Req::CalendarRange` and `Resp::CalendarRange` over T051 in `crates/postio-client/src/protocol.rs` and `api.rs`, and the host's minute tick for the now line, with a fake-clock case in `crates/postio-host/tests/host_suite/`. Built as `Request::CalendarRange` over T051's `Req::OccurrencesIn`, and the tick as the controller's own timer on its clock, with the fake-clock case in `crates/postio-focus/tests/controller_suite/calendar_grid.rs`
- [x] T054 [US1] Write failing cases in `crates/postio-ui/tests/ui_suite/calendar_screen.rs`, then add `CalendarScreen` in `crates/postio-ui/src/calendar/screen.rs`: the bar's title and subtitle ("Today and the next 6 days", "Week 40", "October 2026"), the view switcher's state, the columns from T039 and T042, the footer's keys and the period's load, and every state of the spec's table for the grids
- [x] T055 [US1] Export `CalendarScreen`, the views' commands and the geometry input through a new `crates/postio-ffi/src/calendar.rs`. Only strings, ids, `DayNumber`s, minute offsets, lanes and enums cross (plan R12): an `ffi_suite` case asserts it. `command_coverage` stays green
- [ ] T056 [P] Write `storyboards/calendar/plan-walk.toml` and move `pop-out.toml` to `mod+2` and `mod+1` (`contracts/calendar-mode.md`, "Storyboards"), and see both red on `main`
- [x] T057 [US1] [US6] Mac: in `macos/Sources/PostioKit/`, the Mail and Calendar segmented control (⌘1, ⌘2) in the unified toolbar, Calendar's bar, and Plan, Day (its column; the panel is T062), Week and Month drawn from T055. Lift the Calendar commands' Apple exclusion in `registry::offered_on` as each is drawn. One `macos/Tests/PostioKitTests/` case per surface and the key table. Compare screens 01 to 04 and 13 at 1440×900 and list what differs and why
- [x] T041 [US1] [US6] GTK: the Mail and Calendar view switcher in the header bar, and Plan, Day, Week and Month in `crates/postio-widgets/src/calendar/` from the same models, replacing Agenda (`/gtk-design`). One `crates/postio-gtk/tests/focus_suite/calendar.rs` case per surface. T056's storyboards go green; `/ux-review`. Compare screens 01 to 04 and 13 at 1440×900

  Built in `crates/postio-gtk/src/calendar/grid.rs` (it draws `CalendarScreen` and needs nothing
  from `postio-widgets`), the switcher in the top bar beside Compose. The grids are not read-only on
  GTK: `c`, `mod+e`, `v`, `mod+shift+d` and `#` act on the ringed event through the Agenda's
  editor, so retiring Agenda takes no verb away. Day's panel stays blank until T061.
- [x] T024 [P] [US7] Mac: pop out as an `NSWindow` with frame autosave in `macos/Sources/PostioKit/`, after T057, with `macos/Tests/PostioKitTests/` cases

## Phase 11: The detail panel and the invitation popover (US2, US6)

**Goal**: Day's panel, the invitation popover, and the verbs they offer.

- [ ] T058 [P] **S5, iCloud's scheduling (gates T060's sending paths).** With a test iCloud account (never CI, `#[ignore]`), save an event with an attendee over CalDAV and see whether iCloud sends the invitation. Record it in plan R5. If it does not, the iCloud row says `schedules = false`, and Postio sends iMIP itself
- [ ] T059 [US2] [US6] Write failing cases, then add `DetailPanel` and `InvitationPopover` in `crates/postio-ui/src/calendar/` (data-model): the roles (organiser, guest, invited, read-only), the countdown on a fake clock, Overlaps from T051's clash read, invited and going. Add the related-mail read in `crates/postio-host/src/calendar/` (the invitation's thread, then threads with the same participants and subject), counted
- [ ] T060 [US2] Write failing cases in `crates/postio-host/tests/host_suite/calendar_verbs.rs` (`contracts/event-verbs.md`), then implement them:
  - `reschedule_event`: free slots from local occurrences, no connection; built: `r` opens the move prompt filled with the first free half hour of the event's length in working hours (`postio_ui::calendar::slots::free_slots`, from the loaded range), and lists it and the next two;
  - `propose_time`: an iTIP `COUNTER` built in `crates/postio-calendar/src/`, sent after the undo window; built: `p` opens the same prompt as Reschedule, headed Propose a time; Return queues one COUNTER to the organiser behind the undo window and leaves the event; on an event the person organises it says to move it instead. Day's panel offers it to a guest;
  - `join_call`: the link in the system browser, with a `POSTIO-CONSENT:` line; built: the link is the first https link on a known meeting host in the location, then the notes (`postio_calendar::call_link`); Day's panel offers Join, and GTK opens it through its launcher. A `CONFERENCE` property is not read yet;
  - `email_attendees` on `E`; a guest's writes to the organiser;
  - a guest's edit: reply, reminders and `events.private_note`, which never reaches the object, a PUT or a message;
  - `Return` in the popover opens the invitation's message in Mail (O3).
- [x] T061 [US2] [US6] GTK: Day's panel (screens 02, 10), the invitation popover (06) and Month's day popover (04) on `GtkPopover`, with one `focus_suite` case each. Write `storyboards/calendar/invitation-popover.toml` red first; `/ux-review`

  Built before T059 and T060, so it carries the part of each it needs: `DetailPanel` and
  `InvitationPopover` in `crates/postio-ui/src/calendar/detail.rs` (roles, countdown, people,
  where, Overlaps read from the loaded range), and `EventDetail.invitation` so `y`, `alt+y` and
  `Y` answer through the mail reply path. The popovers are overlaid boxes like the Calendars
  popover, so keys stay with the window. Still open: Related mail and the popover's In your mail
  (T059's read), Join, Reschedule and Propose (T060), and
  answering an invitation that came only by sync (now built: `y`, `alt+y` and `Y` write the
  answer into the event and queue the server's copy, and mail an iTIP REPLY to the organiser
  unless the calendar's server schedules).

  Related mail is built (T059's read): `CalendarRepository::related_mail` takes the invitation's
  thread, then up to three threads with the event's subject that someone invited wrote in,
  at most five statements however much mail shares the subject. Day's panel lists them under
  Related mail and the invitation popover names the invitation under In your mail (GTK). Still
  open: `Return` on one opens it in Mail.
- [ ] T062 [US2] [US6] Mac: the same in `macos/Sources/PostioKit/` (`NSPopover`), with `macos/Tests/PostioKitTests/` cases. Compare screens 02, 06 and 10
- [x] T047 [P] [US2] Mac: the clash chips in `macos/Sources/PostioKit/`'s marker, from T051's clash read, with a `macos/Tests/PostioKitTests/` case

## Phase 12: Quick add (US8)

**Goal**: `c` makes an event from one line in plain words.

- [x] T063 [P] [US8] Write a failing table of phrases in `crates/postio-search/`, then add the event-line parser beside the date grammar (plan R6): What, When, Where, Reminder and invitee names, each with the span it came from. Contacts matching is the host's
- [x] T064 [P] [US8] Write a failing table in `crates/postio-ui/tests/ui_suite/`, then add `default_calendar` in `crates/postio-ui/src/calendar/` (spec D14, data-model), including screen 05's case. Add `calendars.default_for` and the `calendar.work_hours` settings row in `crates/postio-storage/src/schema.rs`

  `calendars.default_for` is stored and set in Settings ▸ Calendars (GTK), and the popover names
  each default. Work hours stay 9:00 to 18:00: nothing offers to change them, so there is no
  `calendar.work_hours` row yet.
- [x] T065 [US8] Write failing cases, then add `QuickAdd` in `crates/postio-ui/src/calendar/quick_add.rs` (fields with their sources, the calendar and why, the day's strip with any clash from T051) and its behaviour in `crates/postio-focus/src/` (`c`, `Tab`, `Return` as `save_event`, `mod+Return` as `save_and_send_event`, `Esc` writes nothing)
- [x] T066 [US8] GTK: quick add as an `AdwDialog` on `c`, with three `focus_suite` cases (type and `Return`; `Tab` to the calendar and change it; `mod+Return`). Move `storyboards/calendar/new-event.toml` to it, red first. The terminal keeps the editor

  Built as a card over the dimmed grid, beside the editor's, not an `AdwDialog`: the window's keys
  and the storyboard harness reach it as they reach the editor. No `mod+Return` case yet: a name
  typed after "with" has no address until Contacts matching lands, so there is no one to send to.
- [x] T067 [US8] Mac: quick add as a sheet in `macos/Sources/PostioKit/`, with the same three cases. Compare screen 05

  Built as a card over the Calendar grid, matching GTK's. Two cases: typing and
  Return, and Tab to change the calendar. No `mod+Return` case, for the same
  reason T066 has none: a name typed after "with" has no address yet.
- [x] T048 [P] [US3] Mac: the event editor for `mod+e` in `macos/Sources/PostioKit/`, with `macos/Tests/PostioKitTests/` cases for `mod+e`, `v` "Next week", and `#` then `z`

  The "`#` then `z`" wording predates #2535/#2549: there is no `z` keystroke.
  `v` on a guest's event now shows the same editor as a "Propose a new time"
  heading; `#` on a guest's event sends DeclineEvent instead of deleting.
  Built as a card over the grid like T067's, with the same field set, scope
  and guest-notice rows, and free-time suggestions as GTK's editor has.

## Phase 13: Accounts and calendars (US4)

**Goal**: the Calendars popover, the accounts' states, Add account, and the
per-field conflict.

- [x] T068 [US4] The Calendars popover (screen 07): its model in `crates/postio-ui/src/calendar/`, `Context::CalendarsPopover`'s `1` to `9` and `0` in `crates/postio-focus/src/`, marking the work-hours and outside-hours calendars, and "Calendars 6 of 7" in the bar. GTK (`GtkPopover`) and Mac (`NSPopover`), one case each

  Built for GTK, drawn as an overlay under the bar's button rather than a `GtkPopover`, so the
  digits reach the window's keys. Still open: the Mac's `NSPopover`, and marking the work-hours
  and outside-hours calendars, which D14 reads; quick add falls through to On this computer
  until a mark exists.
- [x] T069 [US4] Settings ▸ Calendars drawn as screen 11 (spec D18): healthy with Sync now, waiting with Show listing the queued changes, broken with its reason and `update_credential`; the toolbar's orange line until fixed. The model in `crates/postio-ui/src/calendar/settings.rs`; GTK and the terminal, one case each. The Mac's is T050
  - The terminal has no Calendars pane (T036), so its case is the toolbar line: a broken account takes the sync label. Sync now syncs every calendar account.
- [x] T070 [US4] Add account opened from Calendar (screen 08): it leads to turning on the calendars of a mail account, or to adding a mail account first (`add_account`), whose calendar rows are Google with Manage, iCloud with the app password and where to make one, and Other CalDAV. No calendar-only accounts (O4), so screen 08's "your mail settings are separate" is not drawn. GTK and Mac, one case each
  - GTK only; the Mac's is T050. `mod+shift+n` in Calendar opens it. Google shows Manage, which opens Settings ▸ Calendars, and connects nothing until its client (Q11). Contacts are not synced, so "What syncs" says calendars only.
- [ ] T071 [US3] [US4] The per-field conflict (spec D16, screen 12):
  - failing cases in `crates/postio-calendar/src/edit.rs`, then `merge` reports each field changed on both sides, and `resolve(base, ours, theirs, choices)` writes the mix byte-faithfully;
  - the host keeps the table on the conflicted change, and `keep_mine`, `keep_theirs` and `save_mix` queue the result with `If-Match` on their ETag;
  - `ConflictTable` in `crates/postio-ui/src/calendar/`;
  - the dialog in GTK and on the Mac, replacing "Keep this one"; `storyboards/calendar/keep-this-one.toml` becomes the table's, red first.

  Built on GTK: the merge names each field both sides changed, `resolve` writes the mix line for
  line, the store keeps the server's version on the conflicted change, the three answers queue the
  result with `If-Match` on its ETag, and `Return` on a card that says "Changed elsewhere too" opens
  the table (`storyboards/calendar/keep-this-one.toml`). Still open: the Mac's dialog, and choosing
  a cell with the pointer.
- [ ] T072 [US3] The repeating-event picker (screen 09): each option's sentence ("Tuesday 29 September moves to 09:30. The others stay at 09:00.") in `crates/postio-ui/src/calendar/`, and the organiser's "email the guests" switch in the host (`sendUpdates`, or an iTIP REQUEST, or nothing). The guest's banner (screen 10). GTK and Mac, one case each

  The sentences are built (`scope_sentence` in `crates/postio-ui/src/calendar/editor.rs`, drawn
  under GTK's three choices and as each one's tooltip). The organiser's switch is built on GTK and
  the terminal: `EventDetail.role` says who organises, Move and Delete ask with the switch on, and
  the host queues an iTIP `REQUEST` or `CANCEL` to the guests behind the undo window (nothing
  when the calendar's server schedules). A guest's `mod+e` shows the banner instead of the
  editor, and Day's panel carries it too, its role read from `EventDetail.role`. Still open: the Mac; Google's `sendUpdates` (with T075); a scheduling server told not
  to notify when the switch is off; `v` and `#` on a guest's event (Propose, T060).
- [x] T073 [US4] Write failing fake-clock cases, then poll each calendar account every 60 seconds while a window is shown and every 15 minutes while the store is held with none shown (assumption A3), in `crates/postio-session/src/calendar_sync.rs`
  - Done against `postio_sync::caldav::sync_account` through `Wiring::calendars`, a backend per account. No account stores a calendar server's address until T036 turns calendars on, so the host polls none yet. A connected window counts as shown; a hidden one is not yet told apart.

## Phase 14: Google through the Calendar API (US4) ⛔ S4

**Goal**: a Google account's calendars sync both ways (spec D11, Q11).

- [ ] T074 [P] **S4, `io-gcal` (gates T075).** In a scratch crate, against recorded Calendar API v3 responses: `calendarList`, `events.list` with a token and with a `410`, `patch` with `If-Match` answered `412`, `sendUpdates`, the attendee patch, `conferenceData`. Find out whether Google acts on an iTIP `COUNTER` by mail. Record the verdict in plan R10. Spike code is not merged
- [ ] T043 [US4] Rename the presets' `[caldav]` table to `[calendar]` with `protocol` in `crates/postio-account/src/discovery/providers_toml.rs` and `crates/postio-account/data/providers.toml`, and add the Google row (`protocol = "google"`, the calendar scope). Request the scope incrementally when calendars are turned on, in `crates/postio-account/src/oauth/`. `account_suite` cases
- [ ] T075 [US4] ⛔ S4 Write failing cases against a server replaying recorded responses in `crates/postio-gmail/tests/`, then add the Google `CalendarBackend` in `crates/postio-gmail/src/calendar/` (plan R10): the JSON and iCalendar mapping, sync by token, `410` to a full sync, `If-Match`, `sendUpdates`, replies by `responseStatus`, and `google_calendar` egress rows. Add the `postio-gmail → postio-dav` edge to `check-crate-boundaries.py`
- [ ] T076 [US4] A Meet link (`conferenceData`) asked for in quick add and the editor, with a `POSTIO-CONSENT:` line, and Join on Google events. Cases on the replay server

## Phase 15: Tasks ⛔ tasks

Every task here is held until the maintainer starts the tasks slice (Q10).

- [ ] T077 ⛔ tasks Write the ADR for Apple Reminders through EventKit in `docs/decisions/` before any Reminders code
- [ ] T078 ⛔ tasks The task model and store (data-model, "Tasks"), with Postio's own tasks and the Obsidian vault's `Projects/*/Tasks.md` (the files capture writes, `crates/postio-vault/`)
- [ ] T079 ⛔ tasks Google Tasks as a source, with its own incremental scope, in `crates/postio-gmail/`
- [ ] T080 ⛔ tasks Mac: Apple Reminders through EventKit, after T077, asking for permission only when the person turns it on. On Linux, Add account says it is not available
- [ ] T081 ⛔ tasks The Tasks panel (300 wide) on Plan, Day and Month; "N tasks due" in the all-day row; Month's due counts; Day's Prep section; the footers' task counts
- [ ] T082 ⛔ tasks Task blocks: `b` blocks the next free slot that fits (arrows adjust), drag, on the calendar the person picks (default a local Postio calendar that never syncs); focus hours in the load
- [ ] T083 ⛔ tasks `t` new task, `x` done, and quick add's Event or Task switch on `mod+t`, in the registry and every frontend

## Phase 16: Polish and landing

- [x] T044 [P] Add the hostile event fixtures' zero-connection test to `crates/postio-host/tests/host_suite/calendar_privacy.rs` (spec SC-007)
- [x] T045 [P] Update `docs/ARCHITECTURE.md` (the diagram and §9 for `postio-dav`) and `docs/PRODUCT.md` (a calendar section, and §17 for reminders)
- [ ] T046 Run `/ux-review` on every calendar storyboard, then land with `scripts/issue-land.sh --detach --full-suite`

## Dependencies and order

```text
Phases 1-9 (built) ─▶ Phase 10: T051, T039 ─▶ T052 ─▶ T040, T042 ─▶ T053, T054 ─▶ T055 ─▶ T057 (Mac) ─┬─▶ T024
                                                                         └──────▶ T041 (GTK) ─┤
                      Phase 11: T058 ─▶ T059 ─▶ T060 ─▶ T061 (GTK), T062 (Mac), T047 ◀────────┘
                      Phase 12: T063, T064 ─▶ T065 ─▶ T066 (GTK), T067 (Mac); T048
                      Phase 13: T068, T069 (+T050), T070, T071, T072, T073      (after Phase 10)
                      Phase 14: T074 S4 ─▶ T043 ─▶ T075 ─▶ T076                  (after Phase 13's T071)
                      Phase 15: ⛔ tasks
```

- T051 and T039 run now, in parallel. T052 can start beside them.
- The Mac's grids (T057) come before GTK's (T041), on the same models, so
  the Mac gets the read-only views soonest; the two may overlap once T055
  is in.
- Phase 13 needs only Phase 10; Phase 14 needs T071's merge path for `412`.
- Phase 15 is held.

## Parallel examples

- Phase 10: T051, T039 and T052 at once; then T057 and T041 once T055 is in.
- Phase 11: T058 beside T059; T061 and T062 once T060 is in.
- Phase 12: T063 and T064 beside each other.
- Phase 13: T068, T069 and T073 in parallel lanes.

## Implementation strategy

1. **MVP was Phase 4 plus Phase 5**: a local calendar where accepted
   invitations land, and clashes show in the inbox.
2. **The handoff's MVP is Phase 10**: Plan, Day, Week and Month, read-only,
   on the Mac first and GTK beside it, with the sections.
3. Then the panel and the popover (Phase 11), quick add (Phase 12), and the
   accounts' surfaces and the per-field conflict (Phase 13).
4. Then Google (Phase 14), after S4.
5. Tasks wait for the maintainer (Phase 15).

## Phase 17: Convergence

Linux and shared Rust only. The Mac's tasks (T047, T048, T050, T062, T067, T072's picker, T071's dialog) keep their own lines above; Google (Phase 14) and Tasks (Phase 15) stay held.

- [x] T084 [US2] Land `propose_time`: the iTIP `COUNTER` builder, `p` on a guest's event opening a proposal prompt, the controller case and `storyboards/calendar/propose-time.toml`, from `feature/cal-propose-counter` per T060 (partial)
- [x] T085 [US2] Read the iCalendar `CONFERENCE` property as a call link in `postio_calendar::call_link`, ahead of the location and the notes, with a case in `crates/postio-calendar/` per T060 (partial)
- [x] T086 [US3] Tell a scheduling server not to notify the guests when the organiser turns "email the guests" off (`SCHEDULE-AGENT=NONE` on the attendees, or the server's header), with a case in `crates/postio-host/tests/host_suite/calendar_verbs.rs` per T072 (missing)
  - Withdrawn 2026-12-11, and what was built of it taken out. RFC 6638 gives an organiser no way to change or delete a scheduling object quietly: 3.2.1.2 has the server send `CANCEL` to an attendee whose `SCHEDULE-AGENT` goes from `SERVER` to `CLIENT` or `NONE`, so the quiet copy Postio wrote told every guest the event was cancelled. On a calendar whose server schedules (iCloud, Fastmail) the switch now says the server emails the guests itself and cannot be turned off (`GuestSwitch.fixed`), and the object goes up as it is.
- [x] T087 [US3] On a guest's event, `v` and `#` offer Propose and Decline rather than the organiser's Move and Delete, with controller cases per T072 (partial)
- [x] T088 [US3] [US4] Choose a cell of the per-field conflict table with the pointer in `crates/postio-gtk/src/calendar/grid.rs`, with a GTK case per T071 (partial)
- [x] T089 [US6] `cheat_sheet` (`?`) opens the keyboard sheet in the Calendar contexts, with a controller case and the registry's contexts widened, per T052 (partial)

## Phase 18: Convergence

Checked against `main` after T084 and T085 landed.

- [x] T090 [US3] Deleting a whole event on a scheduling server with "email the guests" off sends the `Schedule-Reply: F` header on the DELETE (the dav trait and the queued change carry it), with a case in `crates/postio-dav/` and one in the host, per T086 (partial)
  - Withdrawn with T086. `Schedule-Reply` is the attendee's header (RFC 6638 8.1: whether the server sends the organiser a `DECLINED` reply when an attendee removes the object); an organiser's delete sends `CANCEL` whatever the request says (3.2.1.3). A guest's delete is a decline in Postio already, so the server's own reply is the one wanted and nothing is left for the header to do.

## Phase 19: What the 2026-12-11 audit found

The maintainer, 2026-12-11: "I can't even create calendar invites locally,
there is no 'new event'. Do an audit of what is missing and then build all
of it." The audit read every task against `main` and walked the Mac's demo
through every screen. T034, T051, T039, T052, T047, T084, T085, T087, T088
and T089 were built and their boxes stale. What is missing, most visible
first; T062, T071's dialog and T090 keep their lines above.

- [x] T091 [US8] **New event can be found.** `c` was the only way in. `new_in(context)` in `crates/postio-core/src/registry.rs` says what New makes on a surface; the toolbar's New runs it (screen 01's "+"); `new_event` is File's "New Event" and the views and event verbs get menu rows (`crates/postio-core/src/menu.rs`); every Calendar footer says `c` new event; quick add and the editor get Create, Save and Cancel buttons and a dimmed, clickable backdrop; the Month popover's rows are buttons. Core, `postio-ui` and Mac cases
  - Built: the toolbar's New, File ▸ New Event on `mod+n`, the View and Event menus, `c` in every footer, and every key hint that runs one command is a button on the Mac (`Hint.command`). A click on the dimmed window leaves a card. Found on the way: `Return` in Month opened the conflict table of the event last ringed, on every frontend. Still open: a double click on empty time (T099); GTK draws its hints as words.
- [x] T092 [US8] [US3] **An invitation can be made.** A name after "with" in quick add is matched to Contacts and becomes an attendee; `mod+Return` (`save_and_send_event`) in quick add on every frontend, with "Create and invite Ana"; `save_and_send_event` offered on the Mac. Controller cases, one GTK and one Mac case (T065's and T067's leftover)
  - Built: `Request::Invitees` asks Contacts once per name; an address typed after "with" is invited as typed; D14 reads the address found. `mod+Return` is caught in GTK's entry and resolves through the keymap on the Mac. Still open: a name Contacts does not know cannot be given an address in the card other than by typing it in the line; the host sends from the first account when the calendar is "On this computer".
- [x] T093 [US2] [US6] Mac: Day's panel (T062, screens 02 and 10): `DetailPanel` through `crates/postio-ffi/src/focus_calendar.rs`, drawn in `macos/Sources/PostioKit/`, with the guest's banner (T072). `join_call`, `email_attendees`, `reschedule_event`, `propose_time`, `tentative_invite` and `duplicate_event` offered on the Mac, and `FocusOpenInBrowser` handled. `Return` on a related-mail row opens it in Mail on every frontend (T061's leftover)
- [x] T094 [US2] Mac: the invitation popover (T062, screen 06), from `InvitationPopover`, with its four verbs as buttons
- [x] T095 [US4] Mac: "Calendars N of M" in the bar and the Calendars popover (T068, screen 07), with `calendars_popover`, the toggles and `show_all_calendars` offered on the Mac
- [x] T096 [US3] [US4] Mac: the per-field conflict dialog (T071, screen 12): `ConflictTable` and `ConflictPick` through the FFI, the conflict commands offered on the Mac. Until it is drawn, `Return` on a conflicted event opens a surface nobody can see
  - T093 to T096 built together: one export (`CalendarScreenFfi` gains `detail`, `invitation`, `calendars`, `popover` and `conflict`) and `macos/Sources/PostioKit/CalendarPanels.swift`. The controller's `calendar_answers` was a hand list missing twenty of Calendar's commands, so on the Mac their keys did nothing even where offered; it now reads the registry, and a controller case holds it there. A related-mail row opens its mail on a click, on GTK and the Mac (`Input::CalendarOpenMail`); the rows have no keyboard cursor, so `Return` on one is still open, and GTK has no case of its own for the click. T062's own boxes stay with these.
- [x] T097 [US4] Mac: turn on a mail account's calendars, "Enter a calendar address" and Add account from Calendar (T036, T070, screen 08), from `AddCalendarAccountFfi`; the toolbar's orange line for an account that needs the person (T069, `Intent::CalendarTrouble`)
  - Built: Settings ▸ Calendars lists the mail accounts without calendars with Turn on; the sheet (`AddCalendarAccountCard`) opens in the window that asked, from Settings, from `mod+shift+n` in Calendar and from the Calendars popover's Add account. The toolbar's line turns orange and opens the pane. Not checked against a live server from this Mac: the demo's account already has its calendars on, so the fields were drawn from the model's cases only.
- [x] T098 [US3] The editor's missing fields (D5): calendar, all-day, repeat, reminders and the time zone when it is not the person's, in `crates/postio-ui/src/calendar/editor.rs` and every frontend. The repeating-event picker answers to `1`, `2`, `3` and writes each option's sentence under it (T072, screen 09)
  - Built: Repeats, Calendar and Remind are typed fields on every frontend, read in the editor's own grammar; a start that names no time is an all-day event and its end counts days. `postio_calendar::Edits` writes the rule, the alarms, the guests and whether the event is kept as dates; the save action writes only what a field changed (`Change::Keep`), so a rule or an alarm Postio cannot spell survives. A rule first set on an event kept in UTC moves it to the person's zone. Moving to another calendar is refused for an event with guests. The zone of an event kept elsewhere is said on the when line and is not a field: changing a series' zone would have to move its weekdays and its exceptions.
  - The picker is a step of its own on the Mac (`caps.scope_step`, `Context::EventScope`, `scope_this`, `scope_following`, `scope_all`, `scope_apply`): Save, Move or Delete on a series asks which ones after the change is known, `1` `2` `3` choose, `Return` applies and `Esc` puts the change back. GTK and the terminal still ask inside the card, where a digit is typing; their adoption is turning the capability on and drawing the rows, and needs a Linux run. The demo's "1:1 with Lena" is a weekly series so the picker can be seen.
- [x] T099 [US6] Mac: the pointer. A click on a Month day opens its popover, a click on a Month line or an all-day chip opens the event, a double click on empty time starts quick add there, and an event has a context menu of its verbs
  - Built: a click on a Month day opens its popover and a click on one of its lines opens Day on that event; a double click opens an all-day chip; a secondary click on an event offers its verbs, each run on the event clicked; a double click on empty time is `Input::QuickAddAt`, which opens quick add with the slot written in its line. Dragging came after (2026-12-12): a card let go of over another slot opens the move card with that time written (`Input::CalendarEventDropped`), and its lower edge dragged opens the editor with the new length (`Input::CalendarEventStretched`); neither changes anything until Return, so a series and its guests still get their question. The Mac only; GTK has no drag.
- [x] T100 [US1] Mac: events among the search results (`results_events`, D9)
  - Built: the capability that asks the words of the events (`caps.calendar`) is on for the Mac, so the bar counts events, a search from Calendar lands on Events, and the results have the tab; `focus_search_event` and `EventsListView` draw it. `results_events` was in no list the controller answers from, so its key did nothing there even once offered.
- [x] T101 [US2] A guest's own changes (T060's leftover): reminders and `events.private_note`, kept in Postio and never sent, on `mod+e` for a guest (screen 10)
  - Built: `mod+e` on a guest's event opens a card with two fields, Remind and the note (`Command::NoteEvent`, carried as a save). The note is the `events.private_note` column and is in no object, PUT or message; the reminders are alarms in the guest's own copy, which a server keeps for them and tells nobody of (RFC 6638 3.2.2.1). Day's panel shows the note under "Only you see this" and offers Private note among a guest's verbs. A note on a calendar that cannot be written to is kept; reminders there are refused.
- [x] T102 [US8] `calendar.work_hours` as a setting (T064's leftover): 9 to 18 is written into `quick_add.rs` and `slots.rs`
  - Built: a row in the store's settings, 9 to 18 until set, read with the calendars and typed in Settings ▸ Calendars on GTK and the Mac (`9-18`, `8 to 17`); the terminal shows it. It moves which calendar a new event is offered, what the default's note says and where Reschedule looks for a free time. GTK takes the field on Return; its pane has no case of its own here.
- [ ] T103 [P] `storyboards/calendar/pop-out.toml` on `mod+2` and `mod+1` (T056's leftover)

Still held, and why: T058 needs a test iCloud account; Phase 14 (Google)
needs S4's recorded responses from a real Google account and an OAuth
client; Phase 15 (Tasks) waits for the maintainer (Q10); T046 needs the
Linux runner for the storyboards.
