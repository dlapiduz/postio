---
description: "Task list for spec 020, Today"
---

# Tasks: Today

**Input**: `specs/020-today/`: [spec.md](spec.md), [plan.md](plan.md).

**This file is the tracker.** No issues per task (CLAUDE.md, spec-driven
work). Tick a box in the commit that finishes it. The branch lands in slices
with `scripts/issue-land.sh --detach --title 'feat(today): …'`.

**Scheduled**: 2026-12-06, to land before 0.9. Q1's parts are held until
the maintainer chooses them.

## Conventions

- Tests first; a test green on arrival is a guard and says so.
- Commits end with `Refs: specs/020-today` and the task ids.
- Comments follow CLAUDE.md; no FR or task ids in code.
- Fixtures are made up, on `example.com`; nothing connects anywhere.
- A new key ships with a storyboard seen red on `main`, and `/ux-review`.

## Slice A: orders data (US2)

- [x] T001 [P] Corpus fixtures for one order's life: confirmation, shipped,
  out for delivery, delivered; a cancelled order; two merchants with the same
  number (`/add-fixture`).
- [x] T002 `postio-classify/data/orders.toml`: phrases to status and number
  patterns, validated at build time, with a load error that names the entry.
- [x] T003 `postio-storage`: `orders` and `order_events` by migration, and
  their repository (record, gather, dismiss, undo, leave after delivery).
- [x] T004 `postio-sync`: record an order event at filing, gathering by
  sender domain and number, else by thread; spans kept.

## Slice B: Today, rules only (US1, US3)

- [x] T005 `postio-storage`: the Needs-you query, with a counted read at
  100,000 messages.
- [x] T006 `postio-core`: `go_to_today` (`mod+3`, `g y`); a storyboard seen
  red on `main`.
- [x] T007 `postio-focus`: the Today surface: parts, cursor, the rule order,
  row verbs reusing Mail's commands.
- [x] T008 `postio-ui`: `today.rs`: rows, parts, empty states, strings.
- [x] T009 GTK: the third view in the switcher, and the surface.
- [x] T010 Mac: the third toolbar segment, and the surface.
- [x] T011 Terminal: the `g y` mode.

## Slice C: On the way (US2)

- [x] T012 The part: one row per order, status, arrival, latest message.
- [x] T013 `dismiss_order` (`e`, done as in Mail) with undo; leaving a day after delivery.
- [x] T014 The tracking link opens only on a click, with its
  `POSTIO-CONSENT:` line; a test that drawing Today connects nowhere.

## Slice D: the why (US4)

- [x] T015 `postio-ai`: `Pressing`, its schema and verifier; D6's inputs.
- [x] T016 `postio-storage`: `today_why`, deleted with its switch.
- [x] T017 Host: ask for rows without a cached "why", off the UI path; rows
  fill in; `today_why` switch.
- [x] T018 Frontends: the "why" line, opening the message at its passage.

## Slice E: the model's reading and order

- [x] T019 `postio-ai`: `OrderReader` behind the `orders` switch (off by
  default), spans verified.
- [x] T020 E1 gains pressingness labels; `today_order` uses the model's
  order, from a cache so the read never waits; the Mac's model only with a
  passing record, a configured runtime without one.
- [x] T021 An order with no news for 30 days leaves On the way (D5); its mail
  stays where filtering put it; the same counted read.

## Slice F: widgets that show only with something in them (Q1)

Each is a part of its own, hidden while it has nothing to show, drawn by
every frontend from `postio_ui::today`; the Mac drawing of each is the Mac
session's.

- [ ] T022 Coming up: bookings, check-ins, flights and appointments read
  from mail for the next seven days and not already in the calendar,
  through spec 018 C25's verified event reading; "Add to calendar" on
  Return; hidden when nothing falls in the week.
- [x] T023 Bills due: statements and invoices with a due date read from the
  mail (rules first, the model's reading with byte-exact spans after E1),
  until paid or dismissed (`e`); hidden when none is unpaid.
- [x] T024 Follow-ups: questions the person sent with no answer, from spec
  018 C9's scan; Return opens the thread; hidden when none waits.
- [x] T025 Catch me up: spec 018 C2's brief, at the top after a day or
  more away; hidden otherwise.
- [x] T026 Mac: the four widgets. The Mac draws every part from the one
  screen (title, the brief's "Since" line, rows, hidden when the controller
  leaves it out); `POSTIO_DEMO=small:today` seeds a bill, an awaited reply
  and a brief, from `postio-demo` as GTK's storyboards do. Coming up is
  drawn by the same code and joins the demo when T022's seeding exists.
