# Contract: Calendar's sections, views, keys, and pop out

The spec's D1 to D4, D12, D16, D17 and Q12, and FR-001 to FR-009, are the
behaviour. This file pins what the tests assert. Screen numbers are the
focus-calendar handoff's.

## Sections

| Platform | Drawn as | Keys |
|---|---|---|
| Mac | A segmented control in the unified toolbar: "Mail ⌘1", "Calendar ⌘2" | `mod+1`, `mod+2` |
| GTK | A view switcher with icons in the header bar: Mail, Calendar | `ctrl+1`, `ctrl+2` |
| Terminal | No sections: Calendar is a mode on `g e`, Agenda only | `g e`, `g i` |

- Each section keeps its own state: Mail its surface, cursor, scroll and
  History; Calendar its view, date, cursor and History.
- Contacts is a mode of Mail (assumption A2).
- With Calendar popped out, the main window shows Mail, and `mod+2` or the
  Calendar segment raises the Calendar window.

## Views

| View | Key | Columns | Cursor | Screen |
|---|---|---|---|---|
| Day | `1` | one day (616) and the 480-wide detail panel | an event | 02, 10 |
| **Plan** (default) | `2` | the anchor day (380) and the six after it | an event | 01, 13 |
| Week | `3` | seven equal, Monday to Sunday | an event | 03 |
| Month | `4` | 7×5 days, or 7×6 | a day | 04 |
| Agenda (terminal only) | — | a list under day headings | an occurrence | — |

The terminal offers no view key: Agenda is its only view.

## Commands (`postio-core::registry`)

Every row is in `Context::Calendar` and `Context::CalendarWindow` unless it
says otherwise. "Graphical" means the GTK app and the Mac, not the terminal.

### Sections and views

| Id | Title | Key | Where | Change |
|---|---|---|---|---|
| `go_to_mail` | Mail | `mod+1` | every context of both windows; graphical | new |
| `go_to_calendar` | Calendar | `mod+2`, `g e` | `mod+2` in every context of both windows, graphical; `g e` in the `GO_SURFACES` contexts, every app | gains `mod+2` |
| `calendar_day` | Day | `1` | graphical | new |
| `calendar_plan` | Plan | `2` | graphical | new |
| `calendar_week` | Week | `3` | graphical | new |
| `calendar_month` | Month | `4` | graphical | new |
| `calendar_agenda` | — | — | — | **retired**: `1` is Day, and the terminal's one view needs no key |

### Moving

| Id | Title | Key | Change |
|---|---|---|---|
| `calendar_previous_day`, `calendar_next_day` | Previous day, Next day | `h`, `l` | new |
| `calendar_previous`, `calendar_next` | Earlier, Later | `[`, `]` | a week; a month in Month |
| `calendar_today` | Today | `.` | **was `t`**, which tasks will take |
| `next_message`, `prev_message` (existing) | Next, Previous | `j`, `k` | in Month, a week |
| `first_message`, `last_message` (existing) | First, Last | `g g`, `G` | — |
| `open_message` (existing) | Open | `Return` | see "Behaviour" |
| `search` (existing) | Search | `/` | — |
| `cheat_sheet` (existing) | Keyboard shortcuts | `?` | **gains the Calendar contexts** (Q12) |
| `pop_out` | Open in its own window | `mod+shift+o` | Calendar; graphical |
| `pop_in` | Back into the main window | `mod+shift+o` | Calendar window; graphical |
| `close_window` (existing) | Close window | `mod+w` | — |
| `undo` (existing) | Undo | `z`, `mod+z` | — |

### Verbs

The verbs' rules are `event-verbs.md`'s. Their keys:

| Id | Title | Key | Change |
|---|---|---|---|
| `new_event` | New event | `c` | opens quick add in the graphical apps; the editor in the terminal |
| `edit_event` | Edit event | `mod+e` | for a guest, the reply, reminders and private note |
| `delete` (existing) | Delete event | `#`, `Delete` | — |
| `move_event` | Move to… | `v` | in the invitation popover, moves the clashing event the person organises |
| `reschedule_event` | Reschedule | `r` | new |
| `propose_time` | Propose a time | `p` | new |
| `accept_invite`, `decline_invite` (existing) | Accept, Decline | `y`, `Y` | — |
| `tentative_invite` (existing) | Maybe | `alt+y` | not the handoff's `?` |
| `email_attendees` | Email attendees | `E` | **was `alt+e`** |
| `join_call` | Join the call | `mod+j` | new; `POSTIO-CONSENT:` |
| `duplicate_event` | Duplicate | `mod+shift+d`, `alt+D` | — |
| `save_event` | Save | `mod+s`; `Return` in quick add | — |
| `save_and_send_event` | Save and send | `mod+Return`, `alt+Return` | — |
| `calendars_popover` | Calendars… | `C` (recommended, O2) | new |

### Inside the Calendars popover (`Context::CalendarsPopover`, new)

| Id | Title | Key |
|---|---|---|
| `toggle_calendar_1` … `toggle_calendar_9` | Show or hide calendar *n* | `1` … `9` |
| `show_all_calendars` | Show all | `0` |
| `add_account` (existing) | Add account | `mod+shift+n` (not the handoff's ⌘⇧A) |
| `settings` (existing) | Settings | `mod+,` |

Past nine calendars, `j`, `k` and `space` reach the rest.

### Inside the conflict dialog (`Context::EventConflict`, new)

| Id | Title | Key | Change |
|---|---|---|---|
| `keep_mine` | Keep mine | `1` | **was `m` in Calendar** on `feature/calendar` |
| `keep_theirs` | Keep theirs | `2` | **was `s` in Calendar** on `feature/calendar` |
| `save_mix` | Save the mix | `Return` | new |
| `next_message`, `prev_message` | Next, previous field that differs | `j`, `k` | — |
| `calendar_previous_day`, `calendar_next_day` | This computer's side, the other side | `h`, `l` | — |

The dialog is its own context because `1` and `2` are Day and Plan in
Calendar.

### The repeating-event picker

The existing `Context::Picker`: `1` Only this one, `2` This and the ones
after, `3` Every one, `space` the "email the guests" switch, `Return`
applies, `Esc` puts it back.

### Quick add

Its line is a text field, so single keys type. `Tab` edits a field,
`Return` is `save_event`, `mod+Return` is `save_and_send_event`, `Esc`
closes with nothing written.

### Reserved for the tasks slice (D19)

`t` (new task), `b` (block time), `x` (done), `mod+t` (Event or Task in
quick add). None is bound until that slice.

### Moved out of Calendar's way (O1, for the maintainer to confirm)

| Id | Title | Was | Recommended |
|---|---|---|---|
| `results_threads` | Show threads | `mod+1` | `mod+alt+1` |
| `results_files` | Show files | `mod+2` | `mod+alt+2` |
| `results_people` | Show people | `mod+3` | `mod+alt+3` |
| `results_events` | Show events | `mod+4` | `mod+alt+4` |

### Collisions checked (against `docs/keybindings.md`, 2026-11-29)

| Key | Calendar | Elsewhere | Verdict |
|---|---|---|---|
| `mod+1`, `mod+2` | sections | results tabs, Search results | **clash**: the tabs move (O1) |
| `m`, `s` | `keep_mine`, `keep_theirs` (`feature/calendar`) | Mute, Flag in Mail | **clash with the dialog's design**: they move to `1`, `2` in the dialog's context |
| `mod+Return` | `save_and_send_event` | the handoff's "open the invitation's mail" in the popover | **clash**: `Return` opens it (O3) |
| `1` | `calendar_agenda` today | Day | **clash**: `calendar_agenda` is retired |
| ⌘⇧A (handoff) | Add account | `archive`, `attach_file` alternates | not taken: `add_account` stays `mod+shift+n` |
| ⌘K (handoff's search keycap) | the one search | `command_palette` | not taken: the search field's keycap is `/` |
| `alt+1` … `alt+7` (handoff) | calendar toggles | saved searches 1 to 4 | not taken: digits inside the popover |
| `?` (handoff) | Maybe | `cheat_sheet` | not taken: Maybe is `alt+y` |
| `n`, `e`, `m` (handoff) | new, edit, move | — | not taken: `c`, `mod+e`, `v` |
| `h`, `l`, `r`, `p`, `.`, `E`, `C` | Calendar's | Remind if no reply, Add label, Reply, Previous in thread, More actions, —, Clear list mail: all in Mail contexts only | no clash: single keys are per section |
| `mod+j` | Join | — | free everywhere. On the Mac, the menu bar must not keep AppKit's "Jump to Selection" on ⌘J |
| `t`, `b`, `x` | reserved for tasks | Snooze, Toggle selection in Mail | no clash; unbound in Calendar until tasks |

## Behaviour (`postio-focus`)

| Given | When | Then |
|---|---|---|
| Mail, anywhere | `mod+2` or `g e` | Calendar on Plan, today, the cursor on the next event that has not ended; or where Calendar was left |
| Calendar | `mod+1` | Mail where it was left, cursor and scroll kept |
| Calendar at its root | `Esc` | Mail where it was left |
| Plan | `l` | the anchor moves a day; the wide column is that day |
| Plan or Week | `]` | a week later. `.` returns to today |
| Day, Plan, Week | `j` past the last event shown | the next day's first event; the view moves with it |
| Month | `j` | the same weekday a week later |
| Plan or Week, an event | `Return` | Day on its date, the event in the panel; `Esc` back to the view it came from |
| an unanswered invitation | `Return` | its popover; `Return` again opens its message in Mail (O3); `Esc` closes |
| Month, a day | `Return` | its popover; `Return` again opens Day on it |
| Calendar | `C` | the Calendars popover; `3` hides the third calendar; `0` shows all |
| an event with a conflict | `Return` | the conflict dialog; `1` keeps mine, `2` theirs, `Return` saves the mix |
| Calendar on a date with the cursor on an event | `mod+shift+o` | an own window on the same date and event. The main window shows Mail |
| Calendar popped out, the main window focused | `mod+2` or `g e` | the Calendar window is presented and focused |
| the Calendar window | `mod+1` or `g i` | the main window is presented and focused, on Mail or the inbox |
| the Calendar window at its root | `Esc` | nothing |
| the Calendar window | `mod+shift+o`, `mod+w`, or its X | Calendar is the main window's section again, with the same view, date and cursor |
| either window | `mod+q` | Postio quits, both windows |
| popped out at quit | the next start | the main window is usable first, then the Calendar window opens at its stored size |
| the terminal | `g e` | Agenda on today. `pop_out`, `mod+1`, `mod+2` and `1` to `4` are not offered |

## Layout (`postio-ui::calendar::grid`, pure functions)

Each is a unit case with numbers, not a frontend case (ADR 0049):

- Plan's columns: a 44 gutter, the anchor day 380, six sharing the rest;
  narrow, as many as fit at 96 or more.
- Lanes: overlapping events split the column; `j` order is start, then end,
  then title.
- Card content by size: at least 160 wide, title, then time and calendar,
  then location from 56 tall, then avatars from 84; narrower, title, then
  time from 34 tall.
- The now line on today only, with its gutter label.
- The all-day row, and an event spanning days.
- Load per day and the period's sum (D13).

## States

Every row of the spec's "Every state" table is one `postio-ui` unit case on
the strings, plus one frontend case per path a person takes (ADR 0049).

## Reads (counted)

- Plan's and Week's seven days, Day's one, and Month's 35 or 42 are each a
  fixed number of statements, independent of the store's size, at 50,000
  occurrences (`occurrences_in`, data-model).
- An Agenda page, as before (`crates/postio-host/tests/host_suite/calendar_agenda.rs`).

## Storyboards

- `storyboards/calendar/plan-walk.toml`: `mod+2`, `j` `j`, `l`, `Return` (Day
  with the panel), `Esc`, `3`, `]`, `.`, `4`, `Return`, `Esc`, `mod+1` back
  to the same inbox row. It replaces `agenda-walk.toml` in the graphical
  apps; the terminal keeps its own.
- `storyboards/calendar/invitation-popover.toml`: `mod+2`, `j` to a hatched
  invitation, `Return`, `v`, `Esc`, `Return`, `y`.
- `storyboards/calendar/pop-out.toml`: `mod+2`, `mod+shift+o`, `mod+1` in the
  Calendar window, `mod+2` from mail, `mod+shift+o` back.

Each is red on `main` before it is built and judged by `/ux-review`.
