# Data Model: Validation codes

## Message (extended)

| Field | Type | Meaning |
|---|---|---|
| `validation_code` | nullable text | The single code to show and copy. `NULL` means no code is exposed. |
| `validation_checked_at` | nullable integer (UTC ms) | When detection last ran. `NULL` means the body has not been checked; a non-NULL value with `validation_code = NULL` means checked and no code. |
| `auto_filing_pending` | boolean, default false | Focus deferred this arrival's automatic filing until its body check. Cleared when the deferred decision is applied. |

All three fields belong to the message occurrence, not the shared `message_contents`: two occurrences of the same payload may be in different mailboxes and have different expiry/filing state. They are derived locally and are not synced as server keywords.

### Validation rules

- `validation_code` is 4 to 8 ASCII digits, or 4 to 12 ASCII alphanumerics with at least one letter and one digit.
- The value is stored exactly as displayed, with no surrounding whitespace or label.
- At most one code per message.
- `validation_checked_at` is set only after a body was available and detection completed, or after the body path has definitively failed and automatic filing must be released.

## State transitions

```text
not checked (validation_code NULL, validation_checked_at NULL)
    ├─ body available, code found ───────> (code, checked_at)
    ├─ body available, no code ──────────> (NULL, checked_at)
    └─ body definitively unavailable ────> (NULL, checked_at)  [release filing]

auto_filing_pending = true (Focus only, body unchecked at arrival)
    └─ body check completes ─────────────> resume automatic decision, clear pending

(code, checked_at) ── 30 min after received_at ──> moved to Trash
(NULL, checked_at) ── 30 min after received_at ──> no expiry action
```

A later successful body fetch may replace `(NULL, checked_at)` with a code. A code already found is recomputed from the same body and does not change. Expiry does not clear the code; Trash retains the row and its normal retention behavior.

## List projection

`MessageListRow` and `MessageSummary` gain `validation_code: Option<String>`. The code is read from the same list statement as `preview`; no body table is joined. `ThreadSummary.representative` carries the representative message's code, so a conversation row shows the code of the message it opens.

## Expiry selection

A code message is due when all hold:

- `validation_code IS NOT NULL`;
- `received_at <= now - 30 minutes`;
- `deleted_locally = 0`;
- its mailbox role is not `trash`, `drafts`, or `sent`;
- it is not already in the account's Trash.

The pass groups due rows by account and source mailbox, resolves the account's Trash, and applies normal `Relocation::Trash` semantics. It queues one `Operation::Delete` per source group and updates the local rows in the same transaction. It never calls `purge`.

## Invariants

- A message exposes at most one code.
- `auto_filing_pending` is set only for an automatic Focus decision; explicit user rules never set it.
- A non-code message never expires through this feature.
- A code message already in Trash is never moved again by this feature.
- No list read joins `message_contents` or reads body text to draw a row.
- The code is not written to logs.
