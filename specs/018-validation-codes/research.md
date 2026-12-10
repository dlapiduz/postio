# Research: Validation codes

All decisions are grounded in `origin/main` at `c8a6a53a8`. The feature adds one derived, short-lived code to a message; it does not add a credential store or a second rules language.

## R1. Detect in `postio-body`, from what the reader shows

**Decision**: Add `postio_body::validation_code`, a pure function over `MessageBody` and the subject. It calls `own_text` for the visible newest content, then applies conservative labeled-code rules. The subject is a separate input because `MessageBody` does not carry it.

**Rationale**: `postio-body` already owns HTML sanitization, quote removal, signature removal, and hidden-content handling (ADR 0004). `postio-classify` and the frontends already consume it. A code in quoted history must not count, so reusing `own_text` is safer than scanning raw MIME.

**Detection shape**:

- A numeric candidate is 4 to 8 ASCII digits with clear sign-in, verification, security, confirmation, or one-time-code wording nearby.
- An alphanumeric candidate is 4 to 12 ASCII letters/digits, contains at least one letter and one digit, and must be immediately adjacent to an explicit label such as `code`, `passcode`, or `PIN`.
- A labeled subject can supply the code when the body does not.
- Reject candidates embedded in longer tokens, URLs, email addresses, order/tracking/account identifiers, dates, times, prices, and phone numbers.
- At most one code is returned. If the message presents two different supported candidates without a clear primary, return none.

**Alternatives considered**:

- Raw body/HTML regex: rejected; quoted history, hidden text, and markup create false positives.
- `postio-model`: rejected; ADR 0004 keeps HTML parsing out of the model.
- A `MarkerKind`: rejected; markers are persisted, synced, dismissible, and shown as questions/to-dos, while a code is a short-lived row property with a different action.

## R2. Store the derived code on the message row

**Decision**: Add `messages.validation_code TEXT`, nullable, plus `messages.validation_checked_at INTEGER`, nullable. The first is the one displayed/copied value; the second records that detection ran even when it found nothing. Add a third nullable/boolean `auto_filing_pending` to remember that Focus deferred an automatic decision for this arrival. Add the code to the list projection and to `MessageListRow` and `MessageSummary`.

**Rationale**: `LIST_COLUMNS` is the bounded list read path. Adding one small column keeps row reads to one statement and does not load bodies. `validation_checked_at` is needed to distinguish "not checked yet" from "checked, no code", which is what lets filing resume safely when a body is unavailable. `auto_filing_pending` distinguishes a new arrival that was deliberately deferred from old inbox mail, so the resume pass does not become a surprise sweep of the whole inbox.

**Write points**:

- `postio-sync` adds a dependency on the pure `postio-body` leaf. Whole-body and section-body fetches in `backfill.rs` already have the parsed `MessageBody`; they run detection and persist the code/check timestamp in the same write phase as the body.
- Focus's existing body stage in `postio-host/src/focus/body.rs` remains a catch-up path for bodies already stored before this feature or written by another path. It computes the code in the same blocking parse as `own_line`.
- The detection write is idempotent: setting the same code/check timestamp again is harmless. A body refetch at the same parser version rewrites the same derived value.
- A definitive body failure marks `validation_checked_at` with no code so deferred automatic filing can resume. Transient network interruptions leave it unchecked and retryable.

**Alternatives considered**:

- A separate `validation_codes` table: rejected for the first slice; a one-to-one table adds joins and write paths without a second consumer.
- `markers`: rejected in R1.
- Computing from `preview`: rejected; previews are truncated and may omit the code.

## R3. Filing waits for the body, then exempts only automatic decisions

**Decision**: Split Focus's filing decision into the explicit user-rule part and the automatic part. New inbox arrivals whose body has not been checked are not automatically filed yet; `auto_filing_pending` records that fact. A resume pass runs after body checks and applies only the deferred automatic decisions. An explicit user rule still runs immediately.

**How it fits the existing pipeline**:

- `FocusFiling::plan` currently asks one `Outcome` for both `hold` (digest/user rule) and `filter` (automatic). Keep the user-rule `hold` path immediate.
- Before applying an automatic `outcome.filter` to an arrival, check whether the message's body has been checked. The check is a property of the stored message, not a new classifier fact.
- If the body is unchecked, set `auto_filing_pending` and leave the message in the inbox without recording a `FilterDecision` or `$PostioFiltered` keyword.
- The resume pass selects only `auto_filing_pending` rows whose `validation_checked_at` is now set, reruns the automatic decision, clears the flag, and applies the result. A code suppresses the move. A body failure that sets `validation_checked_at` releases the deferral normally.
- `FocusFiling::sweeping` also treats a detected code as never an automatic-filing candidate. A manual sweep must not move code mail that is already in the inbox.
- Once a code is found, automatic filing is suppressed regardless of which automatic reason (spam, promotion, notification, receipt, shipping, social, model) produced it. An explicit user rule remains authoritative.
- Muted-thread archiving and other automatic movers must consult the same stored code/pending state, so a reply cannot be archived before its body check.

**Why not a `Guards` fact**: `Guards` runs before bodies and can only answer from `Facts`. Making "has a code" a fact would require a store read during the optimistic pass and would conflate an explicit user rule with an automatic guard. The filing pass already has the stored row, so the gate belongs at the point where it applies `outcome.filter`.

**Alternatives considered**:

- File first, restore after body detection: rejected; the user sees mail disappear and reappear, and server moves/undo become noisy.
- Subject-only detection at filing: rejected by the maintainer; the body must be checked.
- Let every message wait for a body forever: rejected; failed bodies must fall back to normal filing.

## R4. A dedicated row/reader value and copy action, not a command

**Decision**: Add `validation_code: Option<String>` and a shared `copy_code` label to the row/reader view models. GTK and macOS each render a button/action that writes that exact string to the platform clipboard. Do not add a `CommandId` in the first slice.

**Rationale**: The action is present only when a code exists, so it is data-dependent rather than a global verb. `ReaderAction::ALL` is a fixed four-verb array; adding an optional fifth would change every reader layout. A dedicated `CopyCode` value beside the code keeps the normal toolbar stable. Keyboard reachability comes from a real button in each toolkit, with the shared accessible name `Copy code`.

**Frontend shape**:

- `postio-ui`: `validation_code` words: label `Code`, action `Copy code`, accessible name `Copy code`, and a row form that shows the code and action.
- GTK: `postio-gtk/src/list/row.rs` draws the row value/button and writes with `gdk::Display::clipboard().set_text(code)`. `postio-gtk/src/open.rs` draws the same beside the open message and uses the same clipboard call.
- macOS: `FocusRowFfi` and `FocusMessageViewFfi` carry `validation_code: Option<String>` and `copy_code_label: String`. `PostioAppKit` draws the button and writes `NSPasteboard.general`. `PostioKit` stays AppKit-free; the clipboard write belongs to AppKit.
- TUI: no rendering changes. The shared model field is inert there.

**Alternatives considered**:

- A registry `CommandId::CopyValidationCode`: rejected for this slice; it would require a command that is usually disabled, a dynamic target, menu/palette entries, and frontend dispatch, while the visible requirement is a contextual button.
- Extending `ReaderAction::ALL`: rejected; it would show a dead action on every message.

## R5. A 30-minute maintenance pass moves to Trash

**Decision**: Add `postio_session::validation_expiry::run(database, now)` and a host idle task that runs at startup and on a short interval. It selects code messages with `received_at <= now - 30 minutes`, excluding Trash/Drafts/Sent and rows already deleted locally, and calls `postio_storage::actions::relocate(..., Relocation::Trash)` grouped by account and source mailbox.

**Rationale**: `ExpiryRepository::expired_in` is role-and-age based but only returns `(mailbox, message)` and is used for purging. The new pass needs an account's Trash destination and must use `Relocation::Trash`, which queues `Operation::Delete` and preserves normal Trash retention. It must not use `purge`.

**Scheduling**:

- Run once when idle passes start, so a message that expired while the app was closed moves promptly.
- Then wake every minute. A one-minute granularity is enough for a 30-minute lifetime and avoids a per-message timer.
- Use the same background write gate and bounded pages as auto-empty. `now` is injected in tests; production passes `Timestamp::now()`.
- The exact SQL cutoff is `received_at <= cutoff` (30 minutes inclusive). The spec's "exactly 30 minutes" case is covered with a fake clock.

**Scope decision**: Expiry applies only to messages that are still in a received-mail mailbox (inbox, archive, junk, regular). It does not touch Trash, Drafts, or Sent. A message filed by an explicit user rule into a regular folder still expires; one already in Trash is left alone. `validation_user_moved` records a person's own Archive/Move command, including a move back out of the inbox; expiry leaves that message where they put it. Automatic filing, explicit-rule filing, sweeps, restores, and expiry never set the marker, and moving a message back to the inbox clears it.

**Alternatives considered**:

- Reuse `auto_empty`: rejected; it purges and is role/age policy, not a Trash move.
- Per-message timers: rejected; they do not survive restarts and multiply tasks.
- Delete only from the inbox: rejected; it would leave rule-filed code mail behind.

## R6. Test strategy

- `postio-body`: table-driven detection corpus, including numeric, alphanumeric, HTML/plain, quoted history, signatures, order/tracking/date/price/URL/phone negatives, multiple candidates, and subject-only.
- `postio-storage`: migration/schema fidelity, list projection carries the code without body reads, count assertions unchanged, expiry selection boundaries and exclusions.
- `postio-sync`: filing waits for an unchecked body, explicit rules do not wait, a detected code suppresses automatic filing, unavailable body releases the gate, sweep respects the same rule.
- `postio-session`: expiry moves exactly the due code messages to Trash, queues `Operation::Delete` and not `Operation::Purge`, keeps normal Trash rows, and handles offline/queued semantics.
- `postio-host`: idle pass runs at startup and catches a message that expired while no app was running.
- `postio-ffi`: row and message views expose code and shared copy words. `RowFfi` (the shared list
  model used by the conversation surface) carries `validation_code` and `copy_code_label`;
  `FocusRowFfi` and `FocusMessageViewFfi` additionally carry `code_label`.
- GTK: one row surface and one open-message surface test, asserting visible code and clipboard text.
- Swift: `FocusRowModelTests`/`MessageWindowWordsTests` assert the code and label; an AppKit clipboard test asserts the pasteboard value.
- TUI: existing tests remain unchanged.

## R7. Mode-independent detection without a historical backfill

**Decision**: Detect every newly fetched body in every mode, in sync's body write path. In
addition, Focus's body stage checks recent stored bodies whose `validation_checked_at` is still
`NULL`, even when they already have a current Body-stage classifier record. Do not add a global
startup scan of every stored body.

**Rationale**: FR-018 requires detection, row display, copy, and expiry in every mode. New mail
satisfies that through the mode-independent sync path. The spec's Assumptions explicitly reject a
historical backfill, so the remaining gap is only old mail in a non-Focus session, which has no
body-stage catch-up. The Focus backlog is bounded (recent inbox, newest first) and exists because
Focus otherwise would defer filing on a body it already holds; it is not a global backfill.
