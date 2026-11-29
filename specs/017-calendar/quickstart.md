# Quickstart: seeing each slice work

How to see each slice working, and which test proves it. Nothing here touches
the network: sync runs against the fake backend or the in-process wire server.

## Slice A: local calendar and Agenda (the terminal's view since Q9)

```bash
scripts/test-fast.sh                                          # postio-calendar expansion, postio-ui agenda rows
cargo nextest run -p postio-host --test host_suite calendar_agenda
cargo nextest run -p postio-gtk --test focus_suite calendar
scripts/storyboards.sh calendar/agenda-walk
```

In the app (`scripts/run-isolated.sh`, the demo store with its invitations):

1. press `g e`. Agenda opens on today;
2. `j` and `k` walk it, and `Return` opens an event;
3. `Esc` `Esc` returns to the inbox row;
4. press `y` on an invitation in the inbox. Its event appears in Agenda, and a
   clashing invitation's marker says "Clashes with …".

## Slice A2: pop out

```bash
cargo nextest run -p postio-gtk --test focus_suite calendar_pop_out
scripts/storyboards.sh calendar/pop-out
```

In the app:

1. in Calendar, press `mod+shift+o`. Calendar is in its own window;
2. `g i` there focuses mail, and `g e` in mail focuses Calendar;
3. close the Calendar window. Calendar is a mode again, on the same date.

`POSTIO_HEADLESS=0` shows both windows.

## Slice B: management

```bash
cargo nextest run -p postio-host --test host_suite calendar_verbs
```

1. Press `c`, type "Dentist", tab to the time, type "thu 3pm", and press
   `mod+s`.
2. Press `v`, then "Next week".
3. Press `#`, then `z`. Each step repaints at once.

## Slice C: CalDAV sync

```bash
cargo nextest run -p postio-dav --test dav_suite
cargo nextest run -p postio-sync --test sync_suite calendar
```

A live check against a real account is `cargo nextest run -p postio-dav
--run-ignored only live_`, with credentials in the environment. It is never
run in CI.

## Slice D: reminders

```bash
cargo nextest run -p postio-host --test host_suite calendar_reminders   # fake clock, start_paused
```

## Slice E: the grids, read-only (the focus-calendar handoff)

```bash
scripts/test-fast.sh                                          # postio-ui grid layout, focus behaviour
cargo nextest run -p postio-host --test host_suite calendar_range
cargo nextest run -p postio-gtk --test focus_suite calendar
scripts/storyboards.sh calendar/plan-walk
```

In the app:

1. press `mod+2`. Plan opens on today, wide, with the next six days beside
   it and a load bar on each;
2. `j` and `k` walk the events, `l` moves a day, `]` a week, `.` back to
   today;
3. `1`, `3` and `4` show Day, Week and Month; `Return` on a Month day opens
   its popover;
4. `mod+1` returns to the inbox row.

On the Mac, the same from `macos/` (`macos/CLAUDE.md`). Each screen is
compared with the handoff's PNG at 1440×900.

## Slices F to H

Quick add, the panel and popovers, the accounts' surfaces and Google follow
`tasks.md`'s Phases 11 to 14. Google runs only against recorded responses;
a live check uses a test account, never CI. Tasks are held.
