# Feature Specification: Calendar — a view, management and sync beside mail

**Feature Branch**: `feature/calendar`

**Created**: 2026-11-22

**Status**: Draft, amended 2026-11-29 to adopt the focus-calendar handoff.
The maintainer answered Q1 to Q8 between 2026-11-22 and 2026-11-26, and Q9
to Q12 on 2026-11-29 (Clarifications). Slices A to D are built or landing;
`tasks.md` orders what the handoff adds.

**Input**: The maintainer, 2026-11-22: "I want to create roadmap specs/docs
for: … A calendar view and management". The focus-calendar handoff,
2026-11-29.

## Context

Postio reads calendar invitations today and answers them. It has no calendar.

| What exists on `main` | Where |
|---|---|
| An **Invite marker** on a message carrying a `text/calendar` part. The marker shows the event's time in the user's zone and offers Accept `y` and Decline `Y`. An update replaces the time, and a cancellation says so | spec 007 US8, FR-100 to FR-103 |
| **RSVP by mail**: an iTIP `METHOD:REPLY` to the organiser, sent through the outbox about ten seconds after the key, and undoable until then | spec 007 research R9; `Command::Rsvp` |
| **`postio-calendar`**, a pure leaf (no store, toolkit, async runtime or network) over calcard, with three calls: `parse`, `reply` and `supersedes` | constitution VII; `docs/ARCHITECTURE.md` §9 |
| **Desktop notifications** for new mail, per folder role, while an app holds the store | `PRODUCT.md` §17; `postio-host/src/notify.rs` |
| **Focus's timed rules** (snooze, remind-if-no-reply, digest delivery) act only while a Focus app holds the store | spec 007 FR-134 |

What a person cannot do:

- see what is on their calendar;
- see that an invitation clashes with something;
- add, move or cancel an event;
- answer an invitation that came by sync rather than by mail;
- be reminded of an event.

This spec gives Postio a calendar. It is built the way Postio builds mail:

- the store is the truth;
- every change is a store write, then an enqueued remote operation, then
  an event, then a repaint;
- the server is reconciled later, somewhere else;
- providers are rows in the preset table.

### What this spec inherits

- **Constitution I**: local-first; the UI never awaits the network; sync
  state is visible; destructive actions are undoable or confirmed.
- **Constitution II**: every verb is a registry command, in the one keymap,
  rebindable, discoverable in the command bar and the `?` key map.
- **Constitution III**: one query language. Calendar search lowers to it
  (D9).
- **Constitution V**: a calendar is never loaded whole. Views are windowed
  over the paged store, with budgets gated as counts.
- **Constitution VI**: no request the person did not ask for. Free/busy
  lookups of other people, remote attachments and conference links are never
  fetched.
- **Constitution VII**: providers are data; Pimalaya first; `postio-calendar`
  stays a pure leaf.
- **Spec 007's interaction rules** (`screens.md`): one list and one pattern
  over it, the one dialog, the one close, the pickers at the row, `Esc` back
  to the same place. Spec 010 D17 and spec 011 K2 made results and Contacts
  *modes of the main window* with History. Calendar follows them (D1).
- **ADR 0041**: one app holds the store at a time. It bounds what reminders
  can do (D8).
- **ADR 0045 and ADR 0049**: behaviour in `postio-focus` and the rule crates;
  frontends draw intents and assert composition.
- **Issue #2145** (chrono is unmaintained) bears on the iCalendar library
  choice (plan, R2).

### The focus-calendar handoff

A designer handoff arrived on 2026-11-29, cited here as **the focus-calendar
handoff**. Its `SPEC.md` (cited as "handoff §n") is the source of truth for
how Calendar looks and moves on the Mac and on Linux. Its thirteen screens
per platform, at 1440×900, are numbered 01 to 13 in build order. It is not
copied into the repository. The older key rules it cites are the
postio-focus-design handoff's `KEYS.md`; where those disagree with the
registry, `docs/keybindings.md` is the truth. Where the handoff's keys and
the maintainer's answers differ, the answers decide (Q12).

The handoff changes this spec in four ways, each answered on 2026-11-29:

- Calendar is the second **section** of the window, beside Mail (Q9, D1).
- The views are **Plan**, the default, then **Day** with a detail panel,
  **Week** and **Month**. The graphical apps retire Agenda; the terminal
  keeps it (Q9, D2).
- It plans **tasks** beside events. Tasks come in a later slice of this
  spec (Q10, D19).
- **Google** syncs through its Calendar API, not CalDAV (Q11, D11).

| Screen | What it shows | Here |
|---|---|---|
| 01 | Plan, the default view | "Plan" |
| 02 | Day, with the event's details | "Day" |
| 03 | Week | "Week" |
| 04 | Month, with a day's popover | "Month" |
| 05 | Quick add in plain words | "Quick add" |
| 06 | An invitation, with an overlap | "The invitation popover" |
| 07 | The Calendars popover | "The Calendars popover" |
| 08 | Add an account (iCloud with an app password) | "Add account" |
| 09 | Moving a repeating event | "A repeating event" |
| 10 | An event where you are a guest | "A guest's event" |
| 11 | Accounts and sync status, with an expired password | "Accounts" |
| 12 | A conflict after editing offline | "A conflict" |
| 13 | Plan in dark mode | "Plan" |

Every screen draws the Tasks panel, task blocks and "tasks due" chips. The
first slice ships without them (Q10): where a screen shows tasks, the
calendar-first slice draws the same surface without them, and the grid takes
the panel's width.

## Decisions this spec takes

These are design calls an agent can make. Each is reviewable. The calls only
the maintainer can make are under "Clarifications".

**D1. Calendar is the second section of the window, beside Mail.** The
maintainer first chose a mode of the main window on `g e` (Q1 = A). The
handoff makes it a section, and the maintainer adopted that (Q9).

- `mod+1` shows Mail and `mod+2` shows Calendar, in both graphical apps. The
  Mac draws the two as a segmented control in the unified toolbar ("Mail ⌘1",
  "Calendar ⌘2"). GTK draws them as a view switcher with icons in the header
  bar (handoff §9).
- `g e` stays, as `go_to_calendar`'s other key. It is the terminal's way in:
  the terminal has no sections, and Calendar stays a mode there.
- Each section keeps its place. Mail comes back to the surface, cursor and
  scroll it had; Calendar to its view, date and cursor.
- `Esc` climbs the current section's History. At Calendar's root it shows
  Mail where it was, as `Esc` after `g e` does today.
- Contacts stays a mode of Mail, not a third section (assumption A2).
- With Calendar popped out (D12), `mod+2` and the Calendar segment raise its
  window, and the main window shows Mail.

**D2. The views are Plan, Day, Week and Month. The terminal keeps Agenda.**

| Key | View | What it is (handoff) |
|---|---|---|
| `1` | Day | One day column and a 480-wide detail panel for the event under the cursor (§4, screen 02) |
| `2` | **Plan**, the default | A 44-point hour gutter, the anchor day 380 wide, and the six days after it sharing the rest (§3, screens 01 and 13) |
| `3` | Week | Seven equal columns, Monday to Sunday (§4, screen 03) |
| `4` | Month | A 7×5 grid, or 7×6 when the month spans six weeks. The cursor is a day, and `Return` opens its popover (§4, screen 04) |

- The keys run from the shortest span to the longest, with the default
  second (handoff §7).
- Day, Plan and Week are time grids. `j` and `k` step through events in time
  order across the days shown. The cursor is an event, never an empty slot.
- Plan's anchor is today when it opens. Its header says "Today and the next
  6 days", or "Thu 1 Oct and the next 6 days" once moved.
- Calendar opens on Plan, on today, with the cursor on the next event that
  has not ended.
- The graphical apps **retire Agenda** (Q9). GTK's shipped Agenda gives way
  to Plan. The terminal keeps Agenda as its only view, because grids in
  character cells are deferred. `calendar_agenda` leaves the registry: the
  terminal's one view needs no key, and `1` is Day.
- **Narrow** (below 1024 px): Week falls back to Day, and Plan shows as many
  following days as fit at 96 points or more.

**D3. Moving through time.** These keys are in the Calendar contexts only.

- `h` and `l` go to the previous and next day. In Plan the wide column moves.
- `[` and `]` go to the previous and next week, or month in Month. In the
  terminal's Agenda they move a week.
- `.` goes to today. It was `t`, which tasks will take (Q12).
- In Month the cursor is a day: `h` and `l` move it a day, and `j` and `k` a
  week (screen 04's footer).
- `g g` and `G` go to the first and last event shown, or the first and last
  loaded occurrence in Agenda.

**D4. Making and changing events.** Mail's verbs keep their keys (Q12).

| Verb | Key (Calendar context) | Recovery |
|---|---|---|
| New event (quick add, D5) | `c` | Undo (it was a store write) |
| Open | `Return`: the detail panel in Day, the popover on an unanswered invitation, the day's popover in Month | None |
| Edit event | `mod+e` (as Edit contact) | Save is undoable |
| Delete event | `#` or `Delete` | Undo |
| Move to another time | `v`, a picker at the event with "Tomorrow", "+1 h", "Next week" and a typed time (spec 007's date picker) | Undo |
| Reschedule | `r`, the same picker offering the next free slots that fit, read locally | Undo |
| Accept, decline | `y`, `Y` (the existing ids) | Undo briefly, as today |
| Maybe | `alt+y` (`tentative_invite`) | Undo briefly |
| Propose a time | `p`, the move picker, then an iTIP `COUNTER` to the organiser | Undo briefly |
| Email attendees | `E` (was `alt+e`). A guest writes to the organiser (screen 10) | None |
| Join the call | `mod+j`, the event's call link in the browser | None |
| Duplicate | `mod+shift+d` (not `mod+d`, which discards a draft in the composer) | Undo |

`c` is the key for making a new thing on the surface the person is on. It is
Compose in mail and New event in Calendar. Gmail and Google Calendar split it
the same way. The command bar shows "New event" there and "Compose"
elsewhere, so the key teaches itself. The handoff's `n`, `e`, `m` and `?`
for these verbs are not taken (Q12).

- **`Return` in Plan or Week** on an event that is not an unanswered
  invitation opens Day on its date, with the event in the detail panel.
  `Esc` returns to the view it came from. This replaces Q6's dialog in the
  graphical apps; the terminal keeps the dialog.
- **Reschedule and Propose** suggest times from the person's own calendar
  only. Nobody else's free/busy is fetched (D10).
- **Join** opens a link the person asked to open, as a link in mail does. It
  is never fetched by Postio, and carries a `POSTIO-CONSENT:` marker
  (assumption A4).

**D5. The event editor is one dialog over the calendar, with its own Save
verbs, and no confirmation dialogs.**

- The fields are:
  - title;
  - start and end, typed in the date grammar Postio already parses
    (`postio-search`'s `parse_when`: "tue 3pm", "next friday 10-11");
  - all-day;
  - time zone, shown only when it is not the person's;
  - repeat;
  - location, plain text;
  - calendar;
  - attendees, completed from Contacts;
  - reminders;
  - notes, plain text.
- `mod+s` saves.
- When the event has attendees, `mod+Return` saves **and sends** the
  invitation or update. Sending is the externally visible half, so it is a
  separate verb and never a side effect of Save. It is undoable for about
  ten seconds, as RSVP and Send are.
- When a recurring event is changed, a picker asks: "Only this one", "This
  and the ones after", "Every one" (`1`, `2`, `3`). Each option says exactly
  what will happen ("Tuesday 29 September moves to 09:30. The others stay at
  09:00."). The same picker appears for Delete, Move and a drag. When the
  person organises the event, a switch in it decides whether the guests are
  emailed (handoff §5, screen 09). It is a question the edit cannot be made
  without, so it is not a confirmation.
- **Quick add** (handoff §5, screen 05) is how a new event starts in the
  graphical apps. `c` opens a centred panel over the dimmed window with one
  line, typed in plain words: "Lunch with Ana thursday 12:30 at Harbor Café".
  - It is parsed on the device into What, When, Where, Calendar, Invite and
    Reminder. Each field says what it came from ("from 'thursday 12:30' · 1
    hour, your default").
  - Invite is matched to Contacts. Calendar follows D14 and is always shown
    and changeable.
  - A strip of that day around the chosen time shows the nearby events, and
    any clash is written out ("Free from 11:30 to 15:00").
  - `Return` creates (`save_event`). `mod+Return` creates and sends the
    invitations (`save_and_send_event`). `Tab` edits a field in place. `Esc`
    closes, and nothing is written.
  - The editor above stays: `mod+e` opens it for an existing event. The
    terminal keeps the editor for `c`.

**D6. An invitation and the calendar are one thing.**

- An Invite marker in the inbox shows **"Clashes with Standup"** when a
  local occurrence overlaps. This is a local read with no network.
- Accepting writes the event into the person's calendar. If the invitation
  came by mail to an account with a synced calendar, it goes into that
  account's default calendar. Otherwise it goes into "On this computer".
- **One reply, never two**:
  - when the account's calendar server does scheduling itself (CalDAV
    scheduling, RFC 6638, which the preset row declares), the answer is a
    participation change on the server's copy, and the server tells the
    organiser;
  - otherwise the answer is the iTIP reply by mail, as today.

  The preset row decides which, not code. A Google account answers through
  the Calendar API (the attendee's `responseStatus`), even when the
  invitation came by mail (handoff §2).
- An invitation that arrives by mail is matched to its event by UID, so
  answering in mail or in Calendar is the same act.
- An invitation that arrives only by sync, with no mail, is drawn hatched
  with a thin outline and a "?" after its title, and answers to the same
  `y`, `Y` and `alt+y`.
- **The invitation popover** (handoff §5, screen 06). `Return` on an
  unanswered invitation, or a click, opens a popover anchored to it:
  - **Overlaps**, in orange, each with its calendar. `v` moves the clashing
    event the person organises;
  - who is invited and who is going;
  - **In your mail**: the invitation's message, which `Return` opens in Mail
    (see "Answered by the maintainer", O3);
  - Accept `y`, Maybe `alt+y`, Decline `Y`, Propose a time `p`. `Esc`
    closes it.

**D7. "On this computer" always exists.** A store with no calendar account is
a normal, fully working state, as Contacts' is (spec 011 H1). Events there
never leave the machine. One calendar per account syncs, and calendars can
be shown or hidden per calendar.

**D8. Reminders are the event's own alarms, shown as desktop notifications.**

- `DISPLAY` and `AUDIO` alarms notify.
- An `EMAIL` alarm is **never** acted on, because Postio never sends mail on
  a timer.
- A calendar has a default reminder, set in Settings.
- A notification offers "Open" and "Snooze 5 min", from the registry.
- Reminders fire **only while an app holds the store** (Q2 = A). Nothing
  new runs in the background.
- On start, a missed reminder from the last 12 hours shows once: "While
  Postio was closed: Standup at 09:30."

**D9. One search finds mail and events.** The command bar is the one search
box, in Calendar as in mail, on the one `/` (Q7). What is typed searches
mail and events together, from either place, and an event among the results
opens the event. Over events:

- free text matches the title, location, notes and attendee names;
- `after:` and `before:` bound the time;
- `with:` and `from:` name an attendee or the organiser;
- `in:` names a calendar.

An operator that means nothing for an event narrows nothing, and the hint
says so. No second grammar is added.

**D10. Nothing about other people is fetched.** Free/busy lookups, a
conference link's page, an attachment by URL and a location's map are not
fetched. A link in an event's notes is text until the person opens it, as in
mail.

**D11. Providers are rows.** A preset row gains an optional `[calendar]`
table. It holds:

- the protocol: `caldav`, or `google` for the Google Calendar API v3 (Q11);
- for CalDAV, the context root, or discovery by RFC 6764;
- the authentication it reuses from the row (app password or OAuth);
- any extra OAuth scope, asked for only when the person turns the account's
  calendars on;
- whether the server schedules (D6);
- quirks, as data with a comment, as `condstore_reliable` is.

A provider with no row is reached by RFC 6764 discovery and the person's
credentials, as a custom IMAP server is.

**Google** (Q11) syncs through the Calendar API v3, behind the same backend
trait as CalDAV, so `postio-sync` cannot tell them apart:

- incremental sync by `syncToken`; a `410 Gone` drops the token and syncs
  the calendar in full;
- OAuth through the browser, with the calendar scope asked for incrementally
  when the person turns calendars on, never at mail sign-in;
- writes guarded by the event's ETag (`If-Match`), so a `412` is a conflict
  as on CalDAV;
- `sendUpdates=all` when the organiser saves and sends, `none` when the
  switch in D5's picker is off;
- a Meet link (`conferenceData`) only when the person asks for one
  (assumption A4);
- events stored as iCalendar like every other, keyed by `iCalUID`, Google's
  JSON mapped to and from it.

It is built after iCloud and Fastmail (Q3). Google Tasks rides with the
tasks slice (D19).

**D12. Calendar can pop out into its own window, and back.** The maintainer
asked for "some way of having two windows at once. maybe pop out" (Q1). It
was settled with `/ux-architect`. The rules allow a second window when it is
"a real non-modal window, opt-in only", and this is that.

- **The verb is one, and general.** `pop_out` ("Open in its own window") is
  offered on any surface that declares it can stand alone. Calendar is the
  first. Contacts declares it when Linux adopts Contacts (spec 011 S13), and
  the registry needs no new command then. The composer's `detach_composer` is
  the same idea; folding it into `pop_out` is filed as follow-up work, not
  done here.
- **The key** is `mod+shift+o` in the Calendar context: the same chord
  `detach_composer` uses in the composer, so the one gesture means "this
  surface in its own window" wherever it is offered. In the popped-out
  window, the same chord is `pop_in` ("Back into the main window"), so one
  key toggles. It cannot collide with `toggle_reader_view`'s `ctrl+shift+o`,
  which is offered only in list, thread and reader contexts.
- **The keyboard is the focused window's.** Each window has its own context,
  cursor and History. The command bar, `?` and Settings open in the window
  that has focus. Nothing is typed into a window the person is not looking
  at.
- **Destinations go to the window that shows them.** With Calendar popped
  out:
  - `g e` or `mod+2` from mail raises and focuses the Calendar window;
  - `mod+1` in the Calendar window raises and focuses the main window;
  - `g i`, `g c` and the other mail destinations, pressed in the Calendar
    window, raise and focus the main window at that destination;
  - the main window offers no Calendar mode while it is popped out, so a
    surface is never in two places.
- **`Esc` and History stay per window.** In the Calendar window, `Esc` climbs
  that window's History: the open event, then the editor, then a search, then
  the view back to Plan on today. At the root it does nothing. It never
  closes the window, because a key that sometimes closes a window is a trap.
- **Closing the Calendar window pops Calendar back in.** Its X, or `pop_in`,
  does this. Nothing is lost: the view, the date and the cursor come back as
  Calendar's mode. `mod+q` quits Postio, both windows. `mod+w` closes the
  focused window, as its X does (Q5).
- **What is remembered** (ADR 0024: intent is stored, the viewport's
  constraint is applied): whether Calendar is popped out, and the window's
  size. Its **position is not**. Wayland gives position to the compositor,
  so remembering it would work on X11 and the Mac only, and differ by
  platform. The Mac remembers its frame through the system, as Mac windows
  do. A popped-out Calendar reopens popped out on the next start, after the
  main window is usable, so the startup budget is the main window's.
- **Where it is offered**: the GTK app and the Mac. Not the terminal, which
  has one screen.
- **Same process, same store.** No second app opens the store (ADR 0041). A
  reminder's "Open" goes to whichever window shows Calendar.
- **Pop out stays with sections** (assumption A1). Sections answer "which
  one at a time"; pop out answers "both at once", which the maintainer asked
  for with Q1.

**D13. Load: how full a day is.** Each day header carries a load bar and a
short summary ("6 meetings · 1h 30m free"). The bar has a text equivalent in
the summary and as its tooltip (handoff §1, §3, §8).

- A **meeting** is any timed occurrence the person has not declined and that
  is not marked free (`TRANSP:TRANSPARENT`). Solo events count: "6 meetings"
  on screen 01 includes "School pickup". All-day events do not count.
- **Meeting hours** are the union of those occurrences, so two overlapping
  meetings are not counted twice.
- **Free** is the working day less the meeting hours inside it. The working
  day is 09:00 to 18:00 on weekdays, a setting.
- **Focus** hours are task blocks, and stay zero until the tasks slice.
- The footer sums the week ("This week: 14h meetings"); Week's headers say
  each day's hours ("3.5h meetings"); Month draws a load line at the foot of
  each cell and sums the month.

**D14. The default calendar for a new event** (handoff §1, assumption A6):

1. With invitees, if one shares a domain with one of the person's accounts,
   that account's default calendar.
2. With invitees and no shared domain, the calendar marked for outside work
   hours (screen 05: lunch with a contact "who isn't on your work domain"
   goes to Personal).
3. With no invitees: the calendar marked for work hours during work hours on
   a weekday, the one marked for outside them otherwise.
4. With no calendar marked, "On this computer".

The choice is always shown, with why, and changeable before saving. A
calendar is marked in the Calendars popover and in Settings (screen 07:
"default 9:00–18:00 on weekdays", "default outside work hours").

**D15. One event on two calendars is shown once.** An event's identity is its
iCalendar UID (`iCalUID` on Google, not the event id). When the same UID is
on two calendars, as when the person is invited on two accounts, it is drawn
once and names both calendars in its details. The copy acted on is the one
the person can write, preferring the one they organise. The Calendars
popover says so ("The same event on two calendars shows once").

**D16. A conflict is chosen field by field** (handoff §6, screen 12;
assumption A5).

- Fields changed on one side only merge silently, as `edit::merge` does
  today.
- A field changed on both sides opens a dialog over the calendar: a table of
  the field, "On this computer", and the other side with where and when it
  changed ("iCloud, changed on iPhone 10:41").
- Only fields that differ are bold and choosable. `j` and `k` move between
  them, and `h` and `l` choose a side, which is ringed.
- Keep mine `1`, Keep theirs `2`, Save the mix `Return`. `Esc` leaves the
  conflict standing, with nothing lost.
- It replaces the "Keep this one" built on `feature/calendar`, and builds on
  it: the two versions are already kept.

**D17. The Calendars popover** (handoff §6, screen 07) opens from "Calendars
6 of 7" in the toolbar, and from a key (O2).

- Calendars grouped by account, each with its colour and a note ("default
  9:00–18:00 on weekdays", "shared by Lena Park", "from your contacts").
- Inside the popover, `1` to `9` toggle the calendar at that position and
  `0` shows all. The handoff's `alt+1` to `alt+7` are not taken, because
  `alt+1` to `alt+4` are the saved searches (Q12).
- Add account (`mod+shift+n`) and Settings (`mod+,`), with the registry's
  keys, not the handoff's ⌘⇧A.

**D18. Sync's cadence and its states** (handoff §2, §6, screen 11).

- Each calendar account is polled every 60 seconds while a Postio window is
  shown, and every 15 minutes while an app holds the store with no window
  shown (assumption A3). Nothing polls when no app holds the store (ADR
  0041). Push is not used, because it needs a public HTTPS endpoint.
- Each account shows its state in Settings ▸ Calendars, drawn as screen 11:
  - healthy: "synced 11:18", with Sync now;
  - waiting: the number of queued changes, with Show;
  - broken: a plain reason and its fix ("The app-specific password stopped
    working… Update password"). Nothing local is lost.
- A broken account also shows in the toolbar, in orange, until it is fixed.
- A refused write never fails silently: it shows there with its reason.
- Read-only and subscribed calendars show their events with no verb that
  would write.

**D19. Tasks come later in this spec** (Q10). The handoff plans tasks beside
events: a Tasks panel on Plan, Day and Month, task blocks on the grid, and
sources in Postio, Obsidian (`Projects/*/Tasks.md`), Google Tasks and, on the
Mac, Apple Reminders. The first slice ships Plan, Day, Week and Month
without them. Their tasks are written and held (`⛔ tasks`). Their keys are
reserved in Calendar: `t` new task, `b` block time, `x` done, `mod+t` the
Event or Task switch in quick add. Apple Reminders through EventKit needs an
ADR when that slice starts.

## Clarifications

### Session 2026-11-22 (the maintainer)

- **Q1. Where does Calendar live?**
  → **A, a mode of the main window on `g e`, "with some way of having two
  windows at once. maybe pop out".** Pop out is D12. *Q9 made Calendar a
  section; `g e` and pop out stay.*
- **Q2. Do reminders fire when no Postio app is running?**
  → **A.** Only while an app holds the store, with the "While Postio was
  closed" catch-up on start (D8).
- **Q3. Which providers are in the first sync slice?**
  → **A.** Generic CalDAV, iCloud and Fastmail first; Google second.
- **Q4. Where does the visual design come from?**
  → **C.** Agenda is built now, designed by an agent in the existing list
  language. Day, Week and Month wait for a designer handoff, and their tasks
  are held for it (D2). *Lifted by Q9 on 2026-11-29.*
- **Q5. What does `mod+w` do in a second window?**
  → **C.** `mod+w` closes the focused window and `mod+q` quits, everywhere.
  `quit` loses its `mod+w` alternate and a new `close_window` takes the key:
  in the Calendar window it pops Calendar in, in a detached composer it
  closes that composer as its X does, and in the main window it does what
  the main window's X does. On the Mac, `cmd+w` and `cmd+q` already mean
  this.

### Session 2026-11-26 (the maintainer, after the first review)

- **Q6. How does an opened event appear?**
  → **B.** In the open message's dialog: the same frame, sized from the
  window and not from the event, over the dimmed agenda. One pattern for
  everything opened over a list. *Since Q9, the terminal only; the graphical
  apps open Day's panel or a popover (D4).*
- **Q7. Two search boxes in Calendar?**
  → Calendar behaves as the mail window does: the command bar is the one
  search, with the one `/`, and it finds mail and events alike from either
  place. Calendar's own search field goes (D9).
- **Q8. The storyboard runner films the main window only.**
  → Accepted for now; the pop-out steps rest on their checks. The runner
  learns the second window later (#2242).

### Session 2026-11-29 (the maintainer, on the focus-calendar handoff)

- **Q9. Does Postio adopt the handoff?**
  → **Yes, by amending 017, on both apps.** Calendar becomes the second
  section of the window beside Mail (`mod+1`, `mod+2`): a segmented control
  on the Mac, a view switcher on GTK (D1). Plan is the default view. Day,
  Week and Month are time grids; Day has a detail panel, and an invitation
  opens an anchored popover (D2, D6). The graphical apps retire Agenda; the
  terminal keeps it, because grids are deferred there. GTK moves to the new
  design too, so Linux's shipped Agenda changes. Q4's hold ("the grids wait
  for a handoff") is lifted. Q6's dialog stays only in the terminal (D4).
- **Q10. Calendar and tasks together?**
  → **Calendar first, tasks later.** Plan, Day, Week and Month ship without
  the Tasks panel. Tasks (the Postio, Obsidian, Google Tasks and Reminders
  sources, task blocks, `b`, `t`, `x`) are a later slice of this spec, with
  their tasks written and held (D19). Apple Reminders through EventKit needs
  an ADR when that slice starts.
- **Q11. How does Google sync?**
  → **Through the Calendar API v3**, with `syncToken` (a `410` means a full
  sync) and OAuth asking for the calendar scope incrementally when calendars
  are turned on, behind the same backend trait as CalDAV. It is built after
  iCloud and Fastmail. Google Tasks rides with the tasks slice. This
  replaces "Google over CalDAV", and spike S3 is struck (D11).
- **Q12. Whose keys?**
  → **Mail's verbs keep their keys.**
  - `?` stays the key map everywhere, Calendar included. Maybe is `alt+y`
    (`tentative_invite`), not the handoff's `?`.
  - New event stays `c`, move stays `v`, edit stays `mod+e`.
  - Calendar toggles are digits inside the Calendars popover, not `alt+1` to
    `alt+7` everywhere, because `alt+1` to `alt+4` are saved searches (D17).
  - `mod+1` and `mod+2` switch sections. The results tabs on `mod+1` to
    `mod+4` move (O1).
  - The handoff's other keys are accepted: `1` to `4` for Day, Plan, Week and
    Month; `h` and `l`; `[` and `]`; `.` for today, so `calendar_today`
    leaves `t` for tasks; `j` and `k`; `Return`; `r` reschedule; `p`
    propose; `E` email attendees, replacing `alt+e`; `mod+j` join; `y` and
    `Y`.

### Assumptions taken where nobody decided (2026-11-29)

Each is a default the maintainer can overturn.

- **A1. Pop out stays.** `pop_out` and `pop_in`, Q1's two windows, keep
  working beside the sections (D12).
- **A2. Contacts stays a mode** of Mail. It does not become a third section.
- **A3. "In the background" means an app holds the store with no window
  shown** (ADR 0041). A hidden window counts. Nothing polls or reminds when
  no app holds the store (D18, Q2).
- **A4. A Meet link and Join are asked for by the person.** Creating a Meet
  link (`conferenceData`) and opening a call link (`mod+j`) each carry a
  `POSTIO-CONSENT:` marker (D4, D11).
- **A5. The conflict dialog is the handoff's per-field table**, with Keep
  mine `1`, Keep theirs `2` and Save the mix `Return`. It builds on
  `edit::merge` and the "Keep this one" of `feature/calendar` (D16).
- **A6. The default calendar for new events is the handoff's §1 rule** (D14).
- **A7. Add account opened from Calendar turns on a mail account's
  calendars** (revised by O4). It leads to turning on the calendars of an
  existing mail account, or to adding a mail account first (`add_account`),
  whose preset row's calendar part then applies (screen 08). There are no
  calendar-only accounts, so screen 08's "your mail settings are separate"
  does not apply.

### Answered by the maintainer (2026-11-29)

These were the open questions; each is now a decision.

- **O1. The results tabs move to `mod+alt+1` to `mod+alt+4`.** Confirmed.
  They were on `mod+1` to `mod+4`, and `mod+1` and `mod+2` are now the
  sections. The digit each tab had stays, one modifier from the section
  keys; the combination is free in the results context on both platforms
  (the composer's headings use `ctrl+alt+1` and up only in the composer).
  Bare `1` to `4` stay the looser searches in results, `alt+1` to `alt+4`
  the saved searches, and `mod+shift+3` and `mod+shift+4` the Mac's
  screenshot keys.
- **O2. `C` opens the Calendars popover.** Confirmed. In Mail `C` clears
  what a list sent; single keys are per section, and `C` is free in
  Calendar.
- **O3. Opening the invitation's mail from its popover** was not asked;
  the recommendation stands. The handoff's `mod+Return` there is
  `save_and_send_event` in Calendar, so `Return` in the popover opens the
  message in Mail, as `Return` opens a related thread in Day's panel.
- **O4. No calendar-only accounts.** Calendars hang off an existing mail
  account, as FR-032 has it (and D11). From Calendar, "Add account" leads
  to turning on the calendars of a mail account, or to adding a mail
  account first. Screen 08's "your mail settings are separate" does not
  apply. A7 is revised to match.

## The surface

Screen numbers are the focus-calendar handoff's. Sizes are points at
1440×900; colours are semantic (macOS semantic colours, libadwaita named
colours). Both platforms draw the same screens with the same keys; only the
chrome differs (handoff §9).

### The window

- **The Mac**: the unified toolbar holds the traffic lights, New (`c`), the
  Mail and Calendar segmented control with ⌘1 and ⌘2, the sync status, and
  the search field with its `/` keycap (the handoff's ⌘K keycap is the
  command palette's; the one search is `/`, D9).
- **GTK**: the header bar holds New, the view switcher (Mail, Calendar) with
  icons, search, the main menu and close.
- **Calendar's own bar**, below: back and forward a period, the title
  ("Monday 28 September", "Week 40", "October 2026"), a subtitle ("Today and
  the next 6 days"), Today with its `.` keycap, the view switcher Day `1`,
  Plan `2`, Week `3`, Month `4`, and "Calendars 6 of 7" (D17).
- **The footer**: the keys of the view, and the period's load ("This week:
  14h meetings", D13).
- **The sync status** reads "Synced 11:18", or in orange the account that
  needs the person ("iCloud needs a new password", screen 11).

### The grid (Plan, Day, Week)

- **Day header**, 54 tall: the weekday, a date chip (filled with the now
  colour for today), the summary where it fits ("6 meetings · 1h 30m free";
  Week: "3.5h meetings"), and the load bar (D13).
- **All-day row**, 28 tall: all-day events tinted with their calendar's
  colour. (The "4 tasks due" chip comes with tasks.)
- **Timeline**: 08:00 to 19:00 at 62 an hour, scrolling for earlier and
  later. On a daylight-saving day the hours are drawn as the clock shows
  them.
- **An event** has radius 5, its calendar's colour at 14% (26% in dark) and a
  3-point bar on the left.
  - A card at least 160 wide shows the title, then the time and calendar,
    then the location or notes from 56 tall, then attendee avatars from 84
    tall. A narrower card shows the title, then the time from 34 tall.
  - Overlapping events split the column's width.
  - An unanswered invitation is hatched, with a thin outline and a "?" after
    the title.
- **The now line**: 2 points in the system red across today, with a dot and
  the time in the gutter.
- **The cursor** is the focus ring on an event.
- **Every event is a button** named "Title, time, calendar, your reply"
  (handoff §8). Colour is never the only carrier: the calendar's name is in
  the card or its details.

### Plan (screens 01, 13)

The default view. The anchor day is 380 wide with a faint background, and
the six days after it share the rest. The grid takes the whole width until
tasks arrive. Screen 13 is the same in dark mode.

### Day (screens 02, 10)

One day column (616), and a 480-wide **detail panel** for the event under
the cursor:

- the calendar and account ("Harbor team · Work (Google)");
- the title, and the time with a countdown ("starts in 2h 40m");
- the verbs with keycaps: Join `mod+j`, Email attendees `E`, Reschedule `r`,
  Decline `Y` (and Accept and Maybe for an unanswered invitation);
- **People**, with each reply;
- **Where**: the call link ("Video call · ⌘J joins 1 minute before") and the
  room;
- **Related mail**: the invitation's thread, and threads with the same
  participants and subject. `Return` on one opens it in Mail;
- (**Prep**, the linked tasks, comes with tasks.)

### Week (screen 03)

Seven equal columns with no panel. Each header says the day's meeting hours.

### Month (screen 04)

- A 7×5 grid; weekends get a faint background.
- Each cell: the date (today filled), up to three events with a colour dot
  and time, "+N more", and a load line at the bottom.
- The day under the cursor has the accent ring. `Return` opens a popover:
  its agenda, then Open day `Return` and New event `c`.

### Quick add (screen 05)

D5. The panel is centred over the dimmed window, with the line, the parsed
fields, the day's strip, and the keys: `Tab` edit a field, `Return` Create,
`mod+Return` Create and invite.

### The invitation popover (screen 06)

D6. Anchored to the hatched event, with Overlaps, who is invited and going,
In your mail, and Accept `y`, Maybe `alt+y`, Decline `Y`, Propose a time `p`.

### The Calendars popover (screen 07)

D17. (Its "Tasks" group comes with tasks.)

### Add account (screen 08)

Opened from Calendar (A7, O4): it turns on the calendars of an existing
mail account, or adds a mail account first through `add_account`. Its
calendar rows are Google (connected, with Manage), iCloud (Apple ID, the
app-specific password with where to make one, and what syncs), and Other
CalDAV. `Return` connects. There are no calendar-only accounts, so the
screen's "your mail settings are separate" is not drawn. The password goes to the
keyring, never the store. "Reminders sync on the Mac only" comes with tasks.

### A repeating event (screen 09)

D5's picker, as a dialog over the calendar: three options with `1`, `2`, `3`,
each saying what will happen, and the "email the guests" switch when the
person organises the event. `Return` applies, `Esc` puts it back.

### A guest's event (screen 10)

Day's panel for an event someone else organises:

- a banner says what a guest can change: their reply, their reminders and a
  private note; "a new time or new guests go to Lena as a proposal";
- Going `y`, Maybe `alt+y`, No `Y`;
- Propose a time `p`;
- a **private note**, opened with `mod+e` (a guest's edit is what a guest may
  change). It is kept in Postio and never sent ("Only you see this");
- Email `E` writes to the organiser.

### Accounts (screen 11)

D18's states, per account, in Settings ▸ Calendars (built on
`feature/calendar`), opened at that pane from the toolbar's sync status. A
broken account names its fix, with `update_credential`. (The Obsidian task
source row comes with tasks.)

### A conflict (screen 12)

D16's dialog.

### The terminal's Agenda

- One row per occurrence, under a sticky day heading ("Today · Tue 24
  Nov"), with the time, the title, the calendar's colour mark, the location,
  the Invite chip when unanswered, "Tentative" or "Declined", and a sync mark
  while a change is queued.
- It opens on today, with the cursor on the next event that has not ended.
- `Return` opens the event in the open message's dialog (Q6): the title,
  time and zone, repeat as words, the location, the people with their
  answers, the notes, the calendar, the reminders, and the verbs with their
  keycaps.

### Every state

| State | What the calendar shows |
|---|---|
| Empty (no events in range) | The grid with no cards, and "Nothing on <range>." over it, with `c` to add one and `]` to look further |
| No calendar account | "On this computer", with a line: "Add a calendar account in Settings to sync" (`mod+,`) |
| Partial (first sync running) | What is local, and the sync status: "Syncing Work calendar · 340 of 1,200" |
| Offline | Everything works. Changes are queued and show the sync mark, and the status says "Offline · 2 changes waiting" |
| Waiting (screen 11) | Settings ▸ Calendars: "Waiting to sync: 3 changes", with Show |
| Failing (screen 11) | The toolbar names the account in orange; Settings ▸ Calendars gives the reason and the fix ("Update password") |
| Conflict (screen 12) | The event shows "Changed on <server> too", and `Return` opens D16's dialog. Nothing is lost |
| Read-only calendar | Its events, with no verb that would write |
| Narrow (below 1024 px) | Week falls back to Day; Plan shows fewer following days (D2). The terminal's Agenda is unchanged |

## User Scenarios & Testing *(mandatory)*

### User Story 1 - See what is coming up (Priority: P1)

A person presses `mod+2` (or `g e`) and sees Plan: today wide and the six
days after it, with a load bar on each. They walk the events with `j` and
`k`, move a day with `l`, and open an event with `Return`. `mod+1` takes
them back to Mail at the row they left. In the terminal, `g e` shows the same
days as Agenda.

**Why this priority**: It is the "calendar view", and it needs nothing else
in this spec but a local store of events. Even with no sync, accepted
invitations and local events fill it.

**Independent Test**: Seed a store with occurrences (single, recurring
across a DST change, all-day, multi-day, in another zone, and one UID on two
calendars). Press `mod+2` and assert the cards, their lanes, the summaries
and the now line a person would see. Assert the counted statements of a
range read.

**Acceptance Scenarios**:

1. **Given** events today and tomorrow, **When** the person presses `mod+2`,
   **Then** Plan opens on today, with the cursor on the next event that has
   not ended.
2. **Given** a weekly event with an exception and an EXDATE across a DST
   change, **When** Plan shows those weeks, **Then** each occurrence is at
   its correct local time, and the excluded one is absent.
3. **Given** Calendar opened from the inbox, **When** the person presses
   `mod+1`, or `Esc` at Calendar's root, **Then** the inbox is back with its
   cursor and scroll unchanged.
4. **Given** 50,000 occurrences in the store, **When** Plan opens, **Then**
   it reads its seven days in a fixed number of statements, within the
   interaction budget.
5. **Given** the same UID on a Google calendar and an iCloud calendar,
   **When** Plan shows its day, **Then** one card is drawn, and its details
   name both calendars.
6. **Given** the terminal, **When** the person presses `g e`, **Then** Agenda
   opens on today, as before.

---

### User Story 2 - Answer an invitation knowing what it clashes with (Priority: P1)

An invitation arrives by mail. Its Invite marker says it clashes with a
standup. The person presses `y`, and the event appears in their calendar.
The organiser gets one answer.

**Why this priority**: It joins the one calendar feature Postio has (US8 of
spec 007) to the calendar, and it is the most common calendar act for a
person with too much email.

**Independent Test**: Over the corpus invitations, with local events seeded,
assert the clash wording on the marker. Press `y`, and assert the event in
Calendar. Against the mock backends, assert exactly one answer: a mail reply
for a non-scheduling account, or a participation change for a scheduling
one.

**Acceptance Scenarios**:

1. **Given** an invitation overlapping a local event, **When** it is filed,
   **Then** its marker reads "Clashes with Standup".
2. **Given** an account whose preset says its server schedules, **When** the
   person presses `y`, **Then** the server's copy changes and no mail reply
   is queued.
3. **Given** a non-scheduling account, **When** the person presses `y`,
   **Then** the mail reply is queued as today, and the event is written to
   "On this computer" or the account's calendar.
4. **Given** `y` pressed, **When** the person presses `mod+z` within the
   window, **Then** nothing is sent, and the event is gone from the
   calendar.
5. **Given** an update to an accepted event, **When** it arrives, **Then**
   the calendar's copy moves, and the marker says "Moved to Wed 10:00".
6. **Given** an unanswered invitation in Plan that overlaps an event the
   person organises, **When** they press `Return`, **Then** the popover names
   the overlap in orange, and `v` moves their own event.

---

### User Story 3 - Add, move and cancel events (Priority: P1)

A person presses `c`, types "Dentist thu 3pm", and creates it. They move it
with `v` to "next week" and later delete it with `#`. Every step is instant,
offline too, and undoable.

**Why this priority**: It is "management", and it is local-first by
construction, so it tests the whole store-write, enqueue, repaint path.

**Independent Test**: Against the mock CalDAV backend, run each verb offline
and online. Assert that the repaint precedes any network, that the queue
holds one operation per verb, that undo removes or reverts it, and that a
server conflict parks both versions.

**Acceptance Scenarios**:

1. **Given** Calendar open, **When** the person presses `c`, types a title and
   "thu 3pm", and presses `Return` (quick add) or `mod+s` (the terminal's
   editor), **Then** the event appears at once, with a
   sync mark until the server has it.
2. **Given** a recurring event, **When** the person deletes one occurrence,
   **Then** the picker asks "This event / This and following / All events",
   and the choice is applied as an exception or a truncation.
3. **Given** an event with attendees, **When** the person presses `mod+s`,
   **Then** no invitation is sent. **When** they press `mod+Return`, **Then**
   the invitation is sent after the undo window.
4. **Given** the account offline, **When** the person moves an event,
   **Then** it moves at once, and the strip shows the waiting change.
5. **Given** an event changed here and on the server, **When** sync meets
   both, **Then** non-overlapping field changes merge. An overlap shows the
   conflict state with both versions, and nothing is lost.

---

### User Story 4 - Sync calendars from a provider (Priority: P2)

A person whose mail account is iCloud, Fastmail or Google, or a CalDAV
server, turns on that account's calendars in Settings. Postio finds them,
syncs them, and keeps them current: CalDAV for every provider but Google,
and Google's Calendar API for Google (Q11).

**Why this priority**: It makes the calendar the person's real calendar. It
waits on US1 to US3 being solid on the local store, and on Q3.

**Independent Test**: Against an in-process CalDAV server written against
the wire (as `postio-account`'s IMAP test server is), and a server replaying
recorded Google Calendar API responses, assert discovery, the initial sync,
incremental sync by sync token, ETag conflicts, and deletion on both sides.
Live servers run only in `#[ignore]` cases, against test accounts.

**Acceptance Scenarios**:

1. **Given** an iCloud mail account, **When** the person turns on its
   calendars, **Then** Postio discovers them from the preset row with the
   same app password, and lists them with show and hide.
2. **Given** a synced calendar, **When** an event changes on the server,
   **Then** the next sync moves only that event, by sync token.
3. **Given** a provider with no preset row, **When** the person enters a
   CalDAV address or lets discovery find it (RFC 6764), **Then** it syncs
   like a preset.
4. **Given** Google (Q11), **When** the person turns on calendars, **Then**
   Postio asks for the calendar scope at that moment, and not at mail
   sign-in.
5. **Given** a Google calendar whose sync token the server no longer knows,
   **When** the next sync answers `410 Gone`, **Then** the calendar syncs in
   full, and nothing local is lost.
6. **Given** an iCloud account whose app password was revoked, **When** a
   sync fails, **Then** Settings ▸ Calendars says so with Update password,
   and the toolbar shows the account in orange until it is fixed.

---

### User Story 5 - Be reminded (Priority: P2)

Ten minutes before a meeting, a notification says "Standup · 09:30 · in 10
min", with Open and Snooze.

**Why this priority**: A calendar without reminders is half a calendar, but
reminders fire only while Postio runs (Q2 = A).

**Independent Test**: With a fake clock, assert each alarm's notification
text and time. Assert that snooze moves it, that an `EMAIL` alarm does
nothing, and that a missed alarm shows once on start.

**Acceptance Scenarios**:

1. **Given** an event with a 10-minute display alarm, **When** the clock
   reaches it, **Then** one notification shows, worded as above.
2. **Given** a notification, **When** the person chooses Snooze, **Then** it
   returns in 5 minutes.
3. **Given** an alarm that fell while no app ran, **When** Postio starts
   within 12 hours, **Then** "While Postio was closed: …" shows once.
4. **Given** an `EMAIL` alarm, **When** it falls due, **Then** no mail is
   sent and no notification shows.

---

### User Story 6 - Day, Week and Month (Priority: P2)

A person presses `1` for Day and reads the event under the cursor in the
panel beside it. `3` shows the week, `]` the next one, `.` today. `4` shows
the month; `Return` on a day opens its popover, and `Return` again opens
that day.

**Why this priority**: Plan answers "what is next"; these answer "what is on
that day" and "how full is the month". The handoff lifted Q4's hold (Q9).

**Independent Test**: Seed a month. Press `1`, `j`, `3`, `]`, `.`, `4`, `l`,
`Return`, `Return`, and assert after each the view, the day, the event or
day under the cursor, and what the panel or popover shows. At 1024 px,
assert the Day fallback.

**Acceptance Scenarios**:

1. **Given** a week with overlapping events, **When** Week shows it, **Then**
   overlapping events split the column, and `j` steps through them in start
   order.
2. **Given** Day on an event with attendees, **When** the cursor rests on it,
   **Then** the panel shows the people with their replies, the call link,
   and the related mail.
3. **Given** Month, **When** the person presses `Return` on a day, **Then**
   its popover lists its events; **When** they press `Return` again, **Then**
   Day opens on that date.
4. **Given** the window at 1024 px, **When** the person presses `3`, **Then**
   Day shows, and the footer says Week needs a wider window.

---

### User Story 8 - Add an event in plain words (Priority: P2)

A person presses `c` and types "Lunch with Ana thursday 12:30 at Harbor
Café". The panel shows each field it understood and where from, Ana matched
to her contact, the calendar D14 chose and why, and Thursday's strip around
12:30. `mod+Return` creates the event and invites Ana.

**Why this priority**: It is how events start in the handoff, and it keeps
the editor for the rare field.

**Independent Test**: A table of phrases with their expected fields, in the
parser's crate. One frontend case per path: `c`, type, `Return`; `c`, type,
`Tab`, change the calendar, `Return`; `c`, type, `mod+Return`.

**Acceptance Scenarios**:

1. **Given** the line above, **When** it is typed, **Then** What, When,
   Where, Calendar, Invite and Reminder show, each with its source.
2. **Given** a time that clashes, **When** the strip draws, **Then** the
   clash is written out.
3. **Given** invitees, **When** the person presses `Return`, **Then** the
   event is created and nothing is sent. **When** they press `mod+Return`,
   **Then** the invitation is sent after the undo window.

---

### User Story 9 - Tasks beside the calendar (Priority: P3) ⛔ tasks

A person sees their open tasks beside Plan, from Postio, Obsidian, Google
Tasks and, on the Mac, Reminders, and presses `b` to block time for one.

**Why this priority**: It is the handoff's planning half, and it comes in a
later slice (Q10). Its tasks are held.

---

### User Story 7 - Calendar beside mail, in two windows (Priority: P2)

A person planning their week wants mail and the calendar side by side. In
Calendar they press `mod+shift+o`. Calendar moves into its own window. They
put it beside the main window, which is back on the inbox. `g e` from mail
brings the Calendar window forward, and `g i` there brings mail forward.
Closing the Calendar window puts Calendar back where it was.

**Why this priority**: The maintainer asked for it with Q1. It needs US1, and nothing else in this spec.

**Independent Test**: In `focus_suite`, pop out, assert two windows and the
Calendar window focused with its cursor where it was. Press `g i` there and
assert the main window is focused on the inbox. Press `g e` and assert the
Calendar window is raised. Close it, and assert Calendar is a mode again,
with the date and cursor kept. Restart, and assert it reopens popped out with
its size.

**Acceptance Scenarios**:

1. **Given** Calendar on Thursday with the cursor on an event, **When** the
   person presses `mod+shift+o`, **Then** Calendar opens in its own window on
   Thursday at that event, and the main window returns to where Calendar was
   opened from.
2. **Given** Calendar popped out, **When** the person presses `g e` in the main
   window, **Then** the Calendar window is raised and focused, and the main
   window shows no Calendar mode.
3. **Given** the Calendar window at its root, **When** the person presses
   `Esc`, **Then** nothing closes.
4. **Given** the Calendar window, **When** the person presses `mod+shift+o` or
   closes it, **Then** Calendar is the main window's mode again, with the date
   and cursor it had.
5. **Given** Calendar popped out at quit, **When** Postio starts, **Then** the
   main window is usable first, and the Calendar window then opens at its
   remembered size.

---

### Edge Cases

- **Floating times** (no zone): shown at the same clock time in every zone,
  and marked so in the open event.
- **An event in another zone**: the grid and Agenda show local time, and the
  detail panel or open event also shows the event's own zone.
- **A daylight-saving day**: the grid draws the hours the clock shows. An
  event in the repeated hour keeps its own instant, and its card says so.
- **The person travels** (the system zone changes): occurrences re-resolve,
  and floating times stay put.
- **A recurring rule with no end**: occurrences are expanded only within a
  window (plan R4), and paging past it expands more.
- **A huge calendar** (10 years of history): the initial sync pulls a window
  first (from a year back to two years ahead), then the rest in the
  background, as backfill does.
- **A read-only calendar** (a subscription, a shared calendar without write
  access): verbs that would write are absent for its events, not refused
  after the fact.
- **The same event in two calendars** (invited on two accounts): shown once,
  with both calendars named (D15).
- **Many events at one time**: overlaps split the column; past what fits, a
  "+N" card opens Day at that hour. Month cells show three and "+N more".
- **A guest's change to time or guests**: not offered; it is Propose a time
  (screen 10).
- **A cancelled occurrence of an accepted series**: removed, and the Invite
  chip on its mail says "Cancelled".
- **Unknown properties and components** (VTODO, VJOURNAL, X- properties):
  kept byte-for-byte through an edit. VTODO is not shown until the tasks
  slice (D19).
- **Google's JSON** has no place for an unmodelled iCalendar property. An
  event Postio writes to Google keeps what the API keeps; the local object
  is rebuilt from Google's answer.
- **The server rejects a change** (403, 412): the change stays local with
  the failing state and "Retry" or "Discard my change". Nothing is silently
  dropped.

## Requirements *(mandatory)*

### Functional Requirements

**The surface and keys**

- **FR-001**: In the graphical apps, Calendar MUST be the second section of
  the window: `mod+1` MUST show Mail and `mod+2` Calendar, each where it was
  left. `g e` MUST also open Calendar, and is the terminal's way in, where
  Calendar stays a mode. `Esc` at Calendar's root MUST show Mail where it
  was.
- **FR-002**: The graphical apps MUST offer Day (`1`), Plan (`2`, the
  default), Week (`3`) and Month (`4`). The terminal MUST offer Agenda.
  `h` and `l` MUST move a day, `[` and `]` a week (a month in Month), and `.`
  MUST go to today.
- **FR-003**: Every calendar verb MUST be a registry command with a key, a
  command-bar row and an accessible action, in the one keymap and
  rebindable. Existing ids (`accept_invite`, `decline_invite`, `delete`)
  MUST be reused where the verb is the same.
- **FR-004**: A view MUST read only its range: Plan and Week seven days,
  Day one, Month its 35 or 42 days, Agenda a page. Each read MUST be a fixed number
  of statements, independent of the store's size, and MUST carry counting
  assertions.
- **FR-005**: Every state in "Every state" MUST be drawn as specified,
  including offline, failing and conflict.
- **FR-006**: Every interface that offers Calendar (GTK, terminal, macOS)
  MUST draw it from one view model, with behaviour in `postio-focus`. The
  grid's layout (columns, lanes, the all-day row, the now line, card content
  by size, load) MUST be pure functions in `postio-ui`. Across the Mac's
  boundary only strings, ids and integer offsets MUST cross, never a time
  library's type.
- **FR-006a**: Each day header MUST carry its load (D13) as a bar and as
  text. The footer MUST sum the period.
- **FR-006b**: An event on two calendars by one UID MUST be drawn once,
  naming both (D15).
- **FR-006c**: Every event MUST be an accessible button named "Title, time,
  calendar, your reply".
- **FR-007**: `pop_out` (`mod+shift+o`) MUST move Calendar into its own
  window in the same process, and `pop_in`, the same chord there, or closing
  that window MUST bring it back as a mode. The view, the date and the cursor
  MUST be kept both ways.
- **FR-008**: With Calendar popped out, `g e` and `mod+2` MUST raise and
  focus its window,
  and mail destinations pressed there MUST raise and focus the main window.
  Each window MUST keep its own History, and `Esc` MUST NOT close a window.
- **FR-009**: Whether Calendar is popped out, and the window's size, MUST be
  remembered. Its position MUST NOT be stored.

**Events**

- **FR-010**: Creating, editing, moving, duplicating and deleting an event
  MUST be a store write, then an enqueued remote operation, then an event,
  then a repaint. They MUST NOT await the network.
- **FR-011**: Each of those verbs MUST be undoable from the toast and
  `mod+z`.
- **FR-012**: A change to a recurring event MUST ask "Only this one / This
  and the ones after / Every one", each option saying what will happen, and
  MUST write an exception, a split series or a changed master to match. When
  the person organises it, the picker MUST offer whether the guests are
  emailed.
- **FR-016**: In the graphical apps, `c` MUST open quick add: one line in
  plain words, parsed on the device into fields that each name their
  source, with the day's strip and any clash, and the calendar D14 chose,
  shown and changeable.
- **FR-017**: A new event's calendar MUST follow D14, and MUST be shown
  before it is created.
- **FR-018**: Reschedule (`r`) and Propose a time (`p`) MUST suggest times
  from the person's own calendar only. Propose MUST send an iTIP `COUNTER`
  only after an undo window.
- **FR-019**: A guest MUST be able to change only their reply, their
  reminders and a private note. The private note MUST stay in the store and
  MUST NOT be written to any server or message.
- **FR-013**: Saving an event with attendees MUST NOT send anything.
  "Save and send" (`mod+Return`) MUST send invitations or updates only after
  an undo window, through the server's scheduling or by iTIP mail as the
  preset row says.
- **FR-014**: An edit MUST preserve, byte for byte, every property and
  component Postio does not model.
- **FR-015**: Times MUST be resolved with their zones, including Windows and
  Exchange zone names and zones with no VTIMEZONE (spec 007 R9's corpus).
  Floating times MUST stay floating.

**Invitations**

- **FR-020**: An Invite marker MUST show a clash with any overlapping local
  occurrence, computed locally when the message is filed and again when the
  calendar changes.
- **FR-021**: Accepting, declining or answering tentatively MUST write the
  event's participation to the person's calendar, and MUST send exactly one
  answer to the organiser: by the server's scheduling when the preset says
  the server schedules, otherwise by mail as spec 007 FR-102 does.
- **FR-022**: An invitation that arrives by sync MUST offer the same verbs
  in Calendar, and MUST be drawn hatched until answered.
- **FR-023**: `Return` on an unanswered invitation MUST open its popover,
  naming every overlap with the person's own events, and the invitation's
  message when it came by mail. An invitation by mail MUST be matched to its
  event by UID.
- **FR-024**: A Google event MUST be answered through the Calendar API, and
  never also by mail.

**Sync**

- **FR-030**: CalDAV MUST be the sync protocol for every provider but
  Google: discovery (RFC 6764 and current-user-principal), the initial sync
  of a time window and then the rest, incremental sync by sync token, and
  writes with ETag preconditions.
- **FR-030a**: Google MUST sync through the Calendar API v3 behind the same
  backend trait: incremental by `syncToken`, a full sync of the calendar on
  `410 Gone`, and writes guarded by `If-Match`.
- **FR-031**: Server settings MUST be data in the preset table's
  `[calendar]` table, protocol included. Code MUST NOT name a provider.
- **FR-032**: Credentials MUST be the account's own, from the OS keyring. An
  extra OAuth scope MUST be requested only when the person turns that
  account's calendars on.
- **FR-033**: A conflict MUST be merged field by field when the two sides
  changed different fields. Otherwise both versions MUST be kept, and the
  person MUST be able to choose per field, keep either whole, or save the
  mix (D16). Sync MUST NOT lose either.
- **FR-034**: Sync state MUST be visible per account in Settings ▸
  Calendars (healthy, waiting with a count, broken with its reason and fix),
  and a broken account MUST show in the toolbar until fixed.
- **FR-036**: Accounts MUST be polled every 60 seconds while a window is
  shown, and every 15 minutes while an app holds the store with none shown.
  Nothing MUST poll when no app holds the store.
- **FR-035**: "On this computer" MUST always exist, and MUST never sync.

**Reminders**

- **FR-040**: `DISPLAY` and `AUDIO` alarms MUST produce one desktop
  notification at their time while an app holds the store. An `EMAIL` alarm
  MUST NOT send mail or notify.
- **FR-041**: A notification MUST offer Open and Snooze, which are registry
  commands.
- **FR-042**: A reminder that fell due while no app held the store MUST be
  shown once on the next start, if it is less than 12 hours old.
- **FR-043**: Postio MUST NOT add a background process, an autostart entry or
  a helper for reminders (Q2 = A).

**Privacy**

- **FR-050**: Postio MUST NOT fetch any free/busy, conference page,
  attachment URL or map for an event, nor any URL in its text.
- **FR-051**: Logs MUST carry no event titles, locations, notes, attendees
  or calendar names: ids, counts and outcomes only.
- **FR-052**: Every calendar connection MUST be recorded in the egress log
  under its account, with the `caldav` or `google_calendar` subsystem value.
- **FR-053**: A Meet link MUST be created only when the person asks for one
  on that event, and a call link MUST be opened only by `mod+j` or a click.
  Each such call site MUST carry a `POSTIO-CONSENT:` marker.

### Key Entities

- **Calendar**: an account, or "On this computer"; a name and a colour;
  writable or read-only; shown or hidden; a default reminder; whether it is
  the default during or outside work hours (D14); its sync state (sync
  token, last synced, error).
- **Event**: one iCalendar object, identified by its UID. It holds the
  server's resource address and ETag, the raw object kept for byte-faithful
  edits, and the modelled fields: title, start and end with zone, all-day,
  recurrence rule and exceptions, location, notes, organiser, attendees with
  their participation, and alarms.
- **Occurrence**: one instance of an event in time, expanded within a
  window, which is what views page over.
- **Pending change**: a queued create, update or delete, with the base
  version it was made against, for the three-way merge.
- **Reminder**: an alarm's due instant for one occurrence, and whether it
  has fired, been snoozed or been missed.
- **Load**: for one day, the meeting hours, the focus hours and the free
  time in the working day (D13). Computed, never stored.
- **Private note**: a guest's own note on an event, kept only in the store.
- **Task** (later slice, D19): a title, notes, a due date with an optional
  time, a project, its source, a link to a message, and whether it is done.
  A task block is an event linked to a task.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: From anywhere in mail, a person reaches today's Plan in one
  chord (`mod+2`), and back to the same row in one (`mod+1`).
- **SC-002**: Creating, moving and deleting an event repaints within the
  interaction budget, online or offline, with no network wait. That is
  asserted as zero awaited connections before the repaint.
- **SC-003**: Every occurrence in the corpus's recurrence and zone fixtures
  lands at the instant a reference implementation gives: 100%.
- **SC-004**: Across sync tests, zero local or remote changes are lost in
  conflicts: every conflict either merges or keeps both versions.
- **SC-005**: Accepting an invitation sends exactly one answer to the
  organiser, in 100% of scheduling and non-scheduling cases.
- **SC-006**: Opening Calendar on a store with 50,000 occurrences reads a
  bounded number of statements, independent of the store's size.
- **SC-007**: No calendar action makes a connection to any host other than
  the person's calendar server. Asserted over the hostile event fixtures
  (URLs in notes, attachments, conference links).
- **SC-008**: Every phrase in quick add's table parses to its expected
  fields: 100%.
- **SC-009**: Every calendar key is listed in `docs/keybindings.md` with no
  collision in any context, and `?` shows it in Calendar.

## Assumptions

- CalDAV covers iCloud, Fastmail and generic servers. Google syncs through
  its Calendar API v3 (Q11). Microsoft 365 has no CalDAV; it waits on
  Microsoft Graph, which is unscheduled (`PRODUCT.md` §3), and is out of
  scope.
- JMAP Calendars is not assumed. If the Fastmail row's JMAP backend gains
  calendars, it is a second calendar backend behind the same trait, filed
  then.
- Tasks come in a later slice of this spec (Q10, D19): Postio's own,
  Obsidian's `Tasks.md`, Google Tasks, and Apple Reminders on the Mac
  (through EventKit, which needs an ADR when that slice starts). Until then
  VTODO is kept intact and not shown.
- Search is one query language over mail and events together (D9, Q7).
- Sharing calendars, managing other people's access and booking pages are
  out of scope.
- The terminal draws Agenda and the open event in character cells. Day,
  Plan, Week and Month in the terminal are a later question.
- Assumptions A1 to A7 (Clarifications, 2026-11-29) are defaults the
  maintainer can overturn.
