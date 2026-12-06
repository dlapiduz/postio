# Implementation Plan: Today

**Branch**: `feature/today` | **Date**: 2026-12-06 | **Spec**: [spec.md](spec.md)

**Input**: `specs/020-today/spec.md`; spec 007 FR-104 to FR-112; spec 017's
sections and invitations; spec 018 D4, D9, D10 and E1.

## Summary

Today is a third section that reads what the store already holds:
needs-action markers and replied state for **Needs you**, spec 017's
events for **Calendar**, and a new, small **orders** table filled at filing
time for **On the way**. Rules build every part; the model adds a quoted
"why" per row and, after E1, the order of Needs you. Nothing is fetched.

## Technical Context

- **Storage**: `orders` (id, account, sender domain, number or thread,
  status, arrival text and span, dismissed, delivered at) and `order_events`
  (message, order, status, spans), by migration; `today_why` (message,
  model, why, quote), deleted with its switch.
- **Extraction**: order phrases and number patterns in
  `postio-classify/data/orders.toml`, validated at build time as
  `senders.toml` is; read at filing, beside the filing decision.
- **Model**: `postio-ai` gains `Pressing` (the "why", one row: `why`,
  `quote`) and `OrderReader` (status, number, arrival, each with its quote).
  Both are `Model` questions, so they run on the person's runtime or the
  Mac's.
- **Testing**: corpus fixtures for an order's life (confirmation, shipped,
  out for delivery, delivered, cancelled), made up on `example.com`; the
  fake model; counted reads; storyboards for `mod+3`, `g y` and the row
  verbs.

## Constitution Check

| Principle | Status |
|---|---|
| I. Local-first | Today reads the store; dismissal is a store write with undo |
| II. Keyboard | `go_to_today` and `dismiss_order` are registry commands; row verbs are Mail's |
| III. One query language | "Show all" opens Mail on a query in the one language |
| V. Performance | One counted read per part; model work off the UI path |
| VI. Privacy | No carrier or merchant is contacted; model inputs are spec 018 D6's for one message |
| VII. Providers are data | Merchants and carriers are never named in code; phrases and patterns are data |

## Phase 0: Research

### R1. Where it lives

The section switch spec 017 built (`go_to_mail`, `go_to_calendar`) gains
`go_to_today`. Today is a surface of the `postio-focus` controller, with a
view model in `postio-ui` (`today.rs`) that the three frontends draw. Row
verbs reuse Mail's commands on the row's message.

### R2. Needs you

One query over inbox messages with a marker, a due date or an unanswered
invitation, joined to the thread's last message from the person, excluding
filtered, digested, snoozed and muted threads. It is served by an index on
markers and one on the inbox's threads, and its statements are counted in a
test at 100,000 messages.

### R3. Orders

- **At filing**: a message whose subject or first lines match an order
  phrase (`order confirmation`, `has shipped`, `out for delivery`,
  `delivered`, `cancelled`, `return`) records an order event with the status
  the phrase says. The order number comes from a pattern (`order #`, `order
  number`, a run of digits and letters after it); the span is kept.
- **Gathering**: by sender domain and number, else by thread.
- **The model**, behind a background switch that is off by default, reads
  what rules miss (the arrival date, the items) as spans, and is verified as
  every answer is.
- **Leaving**: a day after "delivered", on "cancelled", on dismissal.

### R4. The "why"

`Pressing` asks about one message at a time: its own text, the sender's
name and the subject (spec 018 D6), returning `why` and `quote`. A quote not
found byte for byte drops the "why". Answers are cached in `today_why` by
message and model, so opening Today twice asks nothing twice.

### R5. Ordering by the model

A list of candidates with their "why" lines, ranked by the model, is used
only with E1's record for `today_order` (spec 018 D10). E1's labelled set
gains a pressingness order; the bar is the rule order's agreement with the
labels.

## Phasing

| Slice | What | Stories, FRs | Depends on |
|---|---|---|---|
| **A. Orders data** | Fixtures, `orders.toml`, the tables, extraction at filing | US2; FR-006 to FR-009, FR-011 | — |
| **B. Today, rules only** | The section and its key; Needs you and Calendar parts; the view model; GTK, Mac and terminal | US1, US3; FR-001 to FR-004, FR-010 | — |
| **C. On the way** | The part, dismissal and undo, the tracking link's consent | US2; FR-006 to FR-009 | A, B |
| **D. The why** | `Pressing`, the cache, the switch, filling rows in | US4; FR-005, FR-012 | B; spec 018 slice M |
| **E. The model's reading and order** | `OrderReader`; model ordering behind E1 | US4; FR-004, FR-012 | C, D; spec 018 E1 |
| *Q1's parts* | As the maintainer chooses | — | Q1 |

## Crate placement

| Crate | What it gains |
|---|---|
| `postio-classify` | `orders.toml` and the order phrase matcher |
| `postio-storage` | `orders`, `order_events`, `today_why`; the Needs-you query |
| `postio-sync` | Recording order events at filing |
| `postio-ai` | `Pressing`, `OrderReader` |
| `postio-config` | Switches `today_why`, `today_order`, `orders` |
| `postio-focus` | The Today surface and `go_to_today`, `dismiss_order` |
| `postio-ui` | `today.rs`: rows, parts, empty states, strings |
| `postio-gtk`, `postio-tui`, `postio-ffi`, `macos/` | Drawing |

## Risks

| Risk | Mitigation |
|---|---|
| Order phrases miss a merchant's wording | Phrases are data; the model reads what rules miss, as spans |
| Needs you grows long after time away | The 20 most pressing and a count; "Show all" opens Mail |
| The model's order is worse than the rules' | It is used only with E1's record |
