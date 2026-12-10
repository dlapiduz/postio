# Tasks: Validation codes

**Input**: Design documents from `/specs/018-validation-codes/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/validation-code.md, quickstart.md

**Tests**: Required by the constitution. Write each test first and observe it fail before the implementation task that makes it pass.

**Organization**: Grouped by user story so each is implementable and testable alone.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: parallel (different files, no dependencies)
- **[Story]**: US1, US2, US3. Include exact file paths.

## Phase 1: Setup (Shared Infrastructure)

- [ ] T001 Add the internal `postio-body` dependency to `crates/postio-sync/Cargo.toml`; confirm the crate-boundary check accepts the edge.
- [ ] T002 [P] Add `validation_code` module/export in `crates/postio-body/src/lib.rs` and create `crates/postio-body/src/validation_code.rs` with the public detection signature only.
- [ ] T003 [P] Add the `validation_code` test module to `crates/postio-body/tests/body_suite/main.rs` and create `crates/postio-body/tests/body_suite/validation_code.rs`.

---

## Phase 2: Foundational (Blocking Prerequisites)

**CRITICAL**: No user story starts until this phase is complete.

- [ ] T004 Write failing storage migration tests in `crates/postio-storage/tests/storage_suite/migrations.rs` for `validation_code`, `validation_checked_at`, and `auto_filing_pending`.
- [ ] T005 Add the three columns to `HEAD` in `crates/postio-storage/src/schema.rs`, snapshot the old head into `crates/postio-storage/tests/schemas/<old-fingerprint>.sql`, and append the migration.
- [ ] T006 [P] Write failing message-row tests in `crates/postio-storage/tests/storage_suite/messages.rs` for setting/reading the code and check timestamp.
- [ ] T007 Add `validation_code` to `MessageListRow` and `MessageSummary` in `crates/postio-storage/src/repository/messages.rs` and `crates/postio-model/src/listing.rs`; update `LIST_COLUMNS`, `read_list_row_at`, and runtime `summarise`/`summarise_thread` in `crates/postio-runtime/src/store/local.rs`.
- [ ] T008 Fix every `MessageSummary`, `ThreadSummary`, `MessageListRow`, and `RowFfi` literal across the workspace so the new field compiles, keeping production values sourced from the row.
- [ ] T009 [P] Write a failing zero-body-read/list-statement test in `crates/postio-storage/tests/storage_suite/list_statement_count.rs` proving a page of coded messages reads no `message_contents` body.
- [ ] T010 Add the list count assertion support and verify `MessageRepository::page` and thread pages still use one bounded list statement.

**Checkpoint**: Schema, row model, and bounded list projection are ready.

---

## Phase 3: User Story 1 - Copy a code without hunting for it (Priority: P1) 🎯 MVP

**Goal**: A code is visible and copyable in the inbox row and open message on GTK and macOS.

**Independent Test**: Deliver a supported code message; the row and open message show the same code, and each Copy code action places exactly that code on the clipboard.

### Tests for User Story 1

- [ ] T011 [P] [US1] Write failing detection cases in `crates/postio-body/tests/body_suite/validation_code.rs`: numeric, labeled alphanumeric, subject-only, HTML/plain, quoted history, signature, hidden HTML, order/tracking/date/price/URL/phone negatives, and ambiguous multiple candidates.
- [ ] T012 [US1] Implement conservative detection in `crates/postio-body/src/validation_code.rs` until T011 passes.
- [ ] T013 [P] [US1] Write failing sync body-write tests in `crates/postio-sync/tests/sync_suite/backfill.rs` proving a fetched body persists its code/check timestamp and a non-code body records checked-with-no-code.
- [ ] T014 [US1] Call `postio_body::validation_code` from both body-fetch paths in `crates/postio-sync/src/backfill.rs` and persist via `MessageRepository` in the existing write phase.
- [ ] T015 [P] [US1] Write failing body-stage catch-up tests in `crates/postio-host/src/tests.rs` proving an already-stored body gains the same code without a new body load.
- [ ] T016 [US1] Extend `crates/postio-host/src/focus/body.rs` to compute and persist the code in the existing blocking parse/transaction.
- [ ] T017 [P] [US1] Write failing FFI tests in `crates/postio-ffi/tests/ffi_suite/` proving `RowFfi`, `FocusRowFfi`, and `FocusMessageViewFfi` expose the code and shared `Copy code` label.
- [ ] T018 [US1] Add `validation_code`/`copy_code_label` fields to `crates/postio-ffi/src/list.rs`, `crates/postio-ffi/src/focus_list.rs`, and `crates/postio-ffi/src/focus_message.rs`; add shared words in `crates/postio-ui/src/focus_row.rs` and `crates/postio-ui/src/reader/header.rs`.
- [ ] T019 [P] [US1] Write failing GTK row and open-message tests in `crates/postio-gtk/tests/focus_suite/` asserting the visible code and exact clipboard text from each surface.
- [ ] T020 [US1] Render the code and keyboard-focusable Copy button in `crates/postio-gtk/src/list/row.rs` and `crates/postio-gtk/src/open.rs`, writing the exact code to the GDK clipboard.
- [ ] T021 [P] [US1] Write failing Swift model tests in `macos/Tests/PostioKitTests/FocusRowModelTests.swift` and `macos/Tests/PostioKitTests/MessageWindowWordsTests.swift` for code/label presence and absence.
- [ ] T022 [US1] Draw the row and message-window Copy controls in `macos/Sources/PostioAppKit/`, write `NSPasteboard.general` with exactly the code, and add an AppKit pasteboard test.
- [ ] T023 [US1] Run quickstart scenarios 1-4 and 10 against the implemented surfaces.

**Checkpoint**: User Story 1 works independently on GTK and macOS.

---

## Phase 4: User Story 2 - Keep a code email in the inbox (Priority: P1)

**Goal**: Automatic Focus filing waits for the body check and never files a detected code away; explicit user rules still apply.

**Independent Test**: Deliver code and non-code messages through arrival filing and a sweep; automatic filing waits then keeps code mail, while an explicit rule moves its match immediately.

### Tests for User Story 2

- [ ] T024 [P] [US2] Write failing filing tests in `crates/postio-sync/tests/sync_suite/focus_filing.rs`: unchecked body defers automatic filing; explicit hold/rule runs immediately; detected code suppresses automatic filing on resume and sweep; non-code behavior is unchanged.
- [ ] T025 [P] [US2] Write failing body-failure tests in `crates/postio-sync/tests/sync_suite/backfill.rs` and `crates/postio-sync/tests/sync_suite/focus_filing.rs`: definitive failure releases the deferral, transient interruption leaves it pending.
- [ ] T026 [P] [US2] Write a failing muted-thread test in `crates/postio-host/src/focus/reply_wakes.rs` proving a code reply is not archived before its body check.
- [ ] T027 [US2] Add the deferred-filing gate and `auto_filing_pending` writes in `crates/postio-sync/src/filing/focus.rs`; keep explicit `hold` behavior immediate and suppress automatic moves for stored codes.
- [ ] T028 [US2] Add the resume-deferred-filing query and pass in `crates/postio-sync/src/filing/focus.rs` (or a focused sibling module), clearing the pending flag and applying only the deferred automatic decision.
- [ ] T029 [US2] Mark definitive body failure as checked-with-no-code in `crates/postio-sync/src/backfill.rs`; leave transient failures unchecked.
- [ ] T030 [US2] Make `crates/postio-host/src/focus/reply_wakes.rs` and mute archiving respect pending/code state.
- [ ] T031 [US2] Schedule the resume pass from `crates/postio-host/src/maintenance.rs` and add a host-level test in `crates/postio-host/tests/host_suite/`.
- [ ] T032 [US2] Run quickstart scenarios 5-6.

**Checkpoint**: User Stories 1 and 2 both work independently.

---

## Phase 5: User Story 3 - Let a code email expire (Priority: P2)

**Goal**: A code message moves to Trash 30 minutes after arrival and follows normal Trash retention.

**Independent Test**: With a controlled clock, only code messages at or past the 30-minute boundary move to Trash; the queued operation is a delete, never a purge.

### Tests for User Story 3

- [ ] T033 [P] [US3] Write failing expiry-selection tests in `crates/postio-storage/tests/storage_suite/expiry.rs` for the exact cutoff, non-code exclusion, Trash/Drafts/Sent exclusion, and deleted-row exclusion.
- [ ] T034 [P] [US3] Write failing session tests in `crates/postio-session/tests/session_suite/validation_expiry.rs` for before/at/after 30 minutes, idempotence, `Operation::Delete` rather than `Operation::Purge`, and normal Trash retention.
- [ ] T035 [P] [US3] Write a failing host startup test in `crates/postio-host/tests/host_suite/validation_expiry.rs` proving an overdue message moves when idle passes start after downtime.
- [ ] T036 [US3] Implement the paged due-code selection in `crates/postio-storage/src/repository/expiry.rs` with a query-plan/count assertion and any needed index in `crates/postio-storage/src/schema.rs`.
- [ ] T037 [US3] Implement `crates/postio-session/src/validation_expiry.rs`, grouping by account/source mailbox and calling `actions::relocate(..., Relocation::Trash, now)` under the background write gate; export it from `crates/postio-session/src/lib.rs`.
- [ ] T038 [US3] Schedule startup plus one-minute expiry passes in `crates/postio-host/src/maintenance.rs`, independent of the six-hour auto-empty policy.
- [ ] T039 [US3] Run quickstart scenarios 7-9.

**Checkpoint**: All three stories work independently.

---

## Phase N: Polish & Cross-Cutting Concerns

- [ ] T040 [P] Run `cargo fmt --check`, `scripts/check.sh`, and the crate-boundary check in the feature worktree; fix any failure.
- [ ] T041 [P] Run Rust tests for `postio-body`, `postio-storage`, `postio-sync`, `postio-session`, `postio-host`, and `postio-ffi`.
- [ ] T042 [P] Run GTK `focus_suite` and the relevant Swift tests via `scripts/macos-test.sh`; run the macOS app build.
- [ ] T043 Verify no TUI source or snapshots changed and no code value appears in logs or test output.
- [ ] T044 Update `specs/018-validation-codes/checklists/requirements.md` if implementation reveals a spec correction, then run every quickstart scenario once more.
- [ ] T045 Commit per task with `Refs: specs/018-validation-codes` and the task id, push `feature/validation-codes`, and open one PR against `main`.

---

## Dependencies & Execution Order

- Setup, then Foundational (blocks all stories), then stories in priority order (US1, US2, US3), then Polish.
- Within a story: tests first, then detection/model/storage/service, then frontend surfaces.
- US2 depends on the persisted code/check fields from Foundational and on detection from US1. US3 depends on the code field but can follow US1 independently of US2.
- [P] tasks in a phase touch different files and may run in parallel; tasks without [P] share a file or depend on an earlier task.

## Parallel Opportunities

- T002/T003 can run together.
- T006/T009 can run together after T004/T005.
- T011/T013/T015/T017/T019/T021 are independent test-writing tasks once the foundational model compiles.
- T024/T025/T026 can run together.
- T033/T034/T035 can run together.
- T040/T041/T042 are independent verification lanes after implementation.

## Implementation Strategy

- MVP first: Setup, Foundational, User Story 1, then stop and validate copying from row and reader.
- Add User Story 2 next because it protects the code from automatic filing.
- Add User Story 3 last, then run the full verification matrix and open one PR.

## Notes

- Commit after each task or logical group.
- Never load a whole mailbox; keep list and expiry reads paged and count-asserted.
- Do not add a `CommandId` or TUI rendering for this feature.
- Use reserved fixture domains only and never log a detected code.
