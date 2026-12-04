# Implementation Plan: Validation codes

**Branch**: `feature/validation-codes` | **Date**: 2026-12-04 | **Spec**: [spec.md](spec.md)

**Input**: `specs/018-validation-codes/spec.md`; maintainer clarifications on surfaces, Focus precedence, Trash semantics, arrival-time expiry, row/reader placement, detection breadth, all-mode scope, and waiting for the body check.

## Summary

Detect one conservative one-time code per message in the pure body layer, persist it as a small message-row projection, and expose it through the existing list/FFI models. Focus waits for a new arrival's body check before automatic filing, then keeps code messages in the inbox unless an explicit user rule applies. A background pass moves code messages to Trash 30 minutes after `received_at`. GTK and macOS draw the code and a Copy code button in the row and open message; the terminal is unchanged.

The implementation is split into four slices: detection and persistence; filing and expiry; shared/FFI plumbing; GTK and macOS surfaces. Each slice starts with failing tests.

## Technical Context

**Language/Version**: Rust 1.100, edition 2024; Swift for macOS.

**Primary Dependencies**: existing `postio-body`, `postio-storage`, `postio-sync`, `postio-session`, `postio-host`, `postio-ui`, `postio-ffi`, GTK4/libadwaita, AppKit. No new third-party dependency.

**Storage**: Turso. Add nullable `messages.validation_code` and `messages.validation_checked_at`, plus `auto_filing_pending`, with a migration from the current schema fingerprint. Add an index for the expiry/deferred scans if the query plan needs it.

**Testing**: `postio-body` unit/corpus tests; storage migration/list/expiry tests with counting; sync filing tests; session expiry tests; host idle-pass test; FFI tests; GTK `focus_suite`; Swift `FocusRowModelTests` and `MessageWindowWordsTests` plus an AppKit pasteboard test.

**Target Platform**: Linux GTK and macOS graphical apps. No TUI behavior.

**Performance Goals**:

- Row reads stay one bounded list statement; no body join and no per-row body read.
- Detection runs once per body, off the interactive path.
- Expiry reads a bounded page and writes in a background transaction.
- Copy is a direct local clipboard write.

**Constraints**:

- No network on detection, display, copy, or expiry after the body is local.
- No code in logs.
- Explicit user rules remain authoritative.
- No permanent purge in this feature.

**Scale/Scope**: one nullable code per message; a bounded expiry page per pass; all accounts.

## Constitution Check

| Principle | How this plan meets it |
|---|---|
| I. Local-first | Detection and expiry write locally and enqueue normal remote effects. Copy and display never await the network. Trash move is undoable/normal delete semantics. |
| II. Keyboard is a system | The contextual Copy code control is a real toolkit button, keyboard reachable, with a shared accessible name. It is not a global command because it exists only when a code is present. |
| III. One query language | No new search grammar or rule language. |
| IV. Test-first | Each slice begins with red tests at the layer that owns the behavior. |
| V. Performance | The list projection adds one scalar column, not a body read. Expiry is paged. Counting assertions cover the list and expiry reads. |
| VI. Privacy | Codes stay local, are never logged, and no network request is added. Clipboard writes happen only on explicit activation. |
| VII. Boundaries | Detection stays in pure `postio-body`. Storage owns SQL. Frontends only draw and perform platform clipboard writes. `postio-ffi` carries shared words. |

**Gate result**: pass. No new third-party dependency, no provider branch, no TUI change, no inference, and no body read in list queries. `postio-sync` gains one internal edge to the pure `postio-body` leaf so detection happens when a body lands.

## Project Structure

### Documentation (this feature)

```text
specs/018-validation-codes/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   └── validation-code.md
├── checklists/
│   └── requirements.md
└── tasks.md              # /speckit-tasks, not created by /speckit-plan
```

### Source Code (repository root)

```text
crates/postio-body/src/
├── lib.rs                         # export validation_code
└── validation_code.rs             # pure detection + unit tests

crates/postio-model/src/
├── listing.rs                     # MessageSummary field
└── message.rs                     # Message field if needed by write path

crates/postio-storage/
├── src/schema.rs                  # HEAD columns + migration
├── src/repository/messages.rs     # LIST_COLUMNS, row read, set_validation
├── src/repository/expiry.rs       # code expiry selection
└── tests/storage_suite/           # migration, list count, expiry

crates/postio-sync/src/
├── backfill.rs                    # detect on body fetch, persist with the body
├── filing/focus.rs                # defer automatic filing, resume, code exemption
└── filing/mod.rs                  # filing semantics

crates/postio-session/src/
├── validation_expiry.rs           # 30-minute Trash pass
├── auto_empty.rs                  # unchanged; reference for paging/gates
└── lib.rs                         # module export

crates/postio-host/src/
├── maintenance.rs                 # schedule expiry and deferred-filing passes
└── focus/body.rs                  # catch-up detection for stored bodies

crates/postio-ui/src/
├── focus_row.rs                   # row code words
└── reader/header.rs               # reader code words (dedicated value)

crates/postio-ffi/src/
├── focus_list.rs                  # FocusRowFfi code + label
├── focus_message.rs               # FocusMessageViewFfi code + label
└── list.rs                        # RowFfi code

crates/postio-gtk/src/
├── list/row.rs                    # row code + Copy button
└── open.rs                        # reader code + Copy button

crates/postio-gtk/tests/focus_suite/ # row and reader surfaces

macos/Sources/
├── PostioAppKit/                  # row/reader buttons + NSPasteboard
└── PostioKit/                     # no AppKit; model values only if needed

macos/Tests/                       # row/message words + pasteboard behavior
```

**Structure Decision**: Keep detection in the pure body crate, persistence in storage, policy in sync/session, words in `postio-ui`, and platform clipboard writes in GTK/AppKit. The FFI row remains a rendering model, not a place where detection happens.

## Phase 0: Research

Complete in [research.md](research.md). Key decisions: `postio-body` detection called from sync when the body lands; nullable row projection plus checked timestamp and a deferred-filing flag; filing waits for body but explicit rules do not; a resume pass applies only deferred automatic decisions; dedicated contextual copy action rather than a global command; a separate expiry pass using `Relocation::Trash`.

## Phase 1: Design & Contracts

- [data-model.md](data-model.md): fields, state transitions, expiry selection, invariants.
- [contracts/validation-code.md](contracts/validation-code.md): detection contract, FFI fields, GTK/macOS surface contract, expiry contract.
- [quickstart.md](quickstart.md): end-to-end validation scenarios using fake clocks and reserved fixture domains.

## Post-Design Constitution Re-check

Pass. The design keeps the list read bounded, adds no body join, uses existing delete/relocation semantics, and leaves the terminal untouched. The only new background work is a paged maintenance pass. Clipboard writes are explicit user actions and stay in the platform layer.

## Complexity Tracking

No constitution violations.
