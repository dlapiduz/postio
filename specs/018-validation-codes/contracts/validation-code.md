# Contract: Validation code

## Detection contract

Input: optional subject, `postio_model::MessageBody` (plain and/or HTML).

Output: `Option<String>`.

- `Some(code)` only when exactly one supported candidate is made clear by the visible subject/newest content.
- `None` when no candidate is supported, when the candidate is rejected by a false-positive guard, or when multiple candidates are ambiguous.
- The returned string is exactly what the UI shows and the clipboard receives.
- Detection is pure and deterministic. It performs no I/O.

### Supported forms

| Form | Shape | Required context |
|---|---|---|
| Numeric | 4–8 ASCII digits | Nearby sign-in, verification, security, confirmation, or one-time-code wording |
| Alphanumeric | 4–12 ASCII letters/digits, at least one letter and one digit | Explicit adjacent code/passcode/PIN label |
| Subject-only | Same as above | The subject clearly labels the candidate as a one-time code |

### Rejected forms

Dates, times, prices, order numbers, tracking numbers, account identifiers, phone numbers, URLs, email addresses, bare numbers without code context, and candidates embedded in longer tokens. Quoted history, signatures, hidden HTML, and image alt text are not evidence.

## FFI contract

`FocusRowFfi` (conversation/message rows):

```text
validation_code: Option<String>
copy_code_label: String        # "Copy code"
code_label: String             # "Code"
```

`FocusMessageViewFfi`:

```text
validation_code: Option<String>
copy_code_label: String        # "Copy code"
code_label: String             # "Code"
```

`RowFfi` (shared list model):

```text
validation_code: Option<String>
copy_code_label: String        # "Copy code"
```

Rules:

- `validation_code` is `None` for digest rows, non-code messages, and when no code is exposed.
- The action and code labels come from `postio-ui`; Swift does not invent them.
- The code is the exact clipboard payload.

## GTK surface contract

- Inbox row: when `validation_code` is present, show the code and a button labeled `Copy code`.
- Open message: show the same code and a button labeled `Copy code` beside it.
- Activating either button calls the platform clipboard with exactly the code.
- Both buttons are keyboard focusable and expose the accessible name `Copy code`.
- No code UI is drawn when the value is absent.

## macOS surface contract

- Inbox row: when `validation_code` is present, show the code and a `Copy code` button.
- Message window: show the same code and a `Copy code` button beside it.
- `PostioAppKit` writes `NSPasteboard.general` with exactly the code on activation.
- `PostioKit` remains AppKit-free; it may carry values but does not write the pasteboard.
- Both controls expose the accessibility label `Copy code`.

## Filing contract

- A new inbox arrival is not automatically filed while `validation_checked_at` is NULL; `auto_filing_pending` records the deferral.
- Explicit user-created rules still run while the body is unchecked and never set `auto_filing_pending`.
- When the body check completes, the deferred automatic decision is applied once and the pending flag is cleared.
- A message with a non-NULL `validation_code` is not moved by automatic Focus filing, on arrival, resume, or sweep.
- If the body is definitively unavailable, `validation_checked_at` is set and normal automatic filing resumes. Transient network interruptions remain retryable.
- Muted-thread archiving obeys the same pending/code state.
- Non-code mail keeps existing filing behavior.

## Expiry contract

- A message is due when `validation_code IS NOT NULL` and `received_at <= now - 30 minutes`.
- Due messages are moved to the account's Trash with normal `Relocation::Trash` semantics.
- The operation queued is `Operation::Delete`; `Operation::Purge` is never queued by this feature.
- Trash, Drafts, Sent, queued/sending mail, and already-deleted rows are excluded.
- A user Archive/Move sets `validation_user_moved`; expiry leaves such a message where the person put it. Automatic/rule filing does not set it, and moving back to the inbox clears it.
- A pass is bounded and idempotent: running it twice at the same `now` moves nothing the second time.
- Running after downtime catches all due messages.

## Scope and timing

- Detection runs for every newly fetched body in every mode; row display, Copy code, and expiry
  are mode-independent. Only the automatic-filing exemption is Focus-specific.
- No historical backfill is required by the spec. The stored-body `validation_unchecked` catch-up
  runs in Focus's body stage, so a body stored before the feature can be checked while Focus is on;
  other modes rely on detection at body-fetch time.
- Expiry uses `received_at`, not the time detection completed.
- A code message the person moved to a non-inbox folder is left where they put it; automatic and
  explicit-rule filing do not set the marker, and moving a message back to the inbox clears it.
