# Quickstart: Validation codes

These scenarios validate the feature end to end. Use reserved fixture domains only. No scenario requires network access.

## Prerequisites

- A built workspace and the relevant test suites.
- A test store with an account, Inbox, Archive, and Trash.
- A controlled clock where the scenario names a time.

## Scenario 1: Numeric code appears in row and reader

1. Deliver a message to Inbox with visible body: `Your verification code is 483920. It expires in 10 minutes.`
2. Read the inbox page.
3. Open the message view.

**Expected**:

- The row exposes `483920` and a `Copy code` action.
- The open message exposes the same code and action.
- Activating either action yields exactly `483920` on the clipboard.

## Scenario 2: Labeled alphanumeric code

1. Deliver a message with body: `Use passcode A7K9Q2 to finish signing in.`
2. Read the row and open message.

**Expected**: both expose `A7K9Q2`; copy yields exactly `A7K9Q2`.

## Scenario 3: False positives stay quiet

Deliver messages whose visible content contains only:

- `Order 483920 ships tomorrow`
- `Total: $48.39`
- `Call 415-555-0134`
- `https://example.com/orders/483920`
- `Meeting on 2026-12-04 at 16:30`

**Expected**: no row or reader exposes a code or Copy code action.

## Scenario 4: Quoted history does not leak a code

1. Deliver a reply whose own text is `Thanks, that worked.` and whose quoted history contains `Your verification code is 483920`.
2. Read the row and open message.

**Expected**: no code is exposed.

## Scenario 5: Automatic filing waits and then keeps the code

1. Configure Focus automatic filtering that would file the sender away.
2. Deliver a code message whose body has not yet been checked.
3. Observe filing before the body check, then after detection.

**Expected**:

- No automatic move occurs while the body is unchecked.
- After detection, the message remains in Inbox.
- An explicit user rule matching the same message still applies immediately.

## Scenario 6: Body failure releases automatic filing

1. Deliver a message that automatic filing would move.
2. Make the body unavailable/fail the body fetch.
3. Complete the body-check failure path.

**Expected**: the message is checked with no code and normal automatic filing proceeds; it is not stuck in Inbox.

## Scenario 7: Expiry moves to Trash at 30 minutes

1. At `12:00`, deliver a code message.
2. Run expiry at `12:29:59`.
3. Run expiry at `12:30:00`.
4. Inspect the message location and queued operation.

**Expected**:

- At `12:29:59`, the message remains in Inbox.
- At `12:30:00`, it is in Trash.
- The queue contains `Operation::Delete`, not `Operation::Purge`.
- A second pass at `12:30:00` moves nothing.

## Scenario 8: Expiry survives the app being closed

1. Deliver a code message at `12:00`.
2. Do not run expiry until `13:15`.
3. Start the host idle passes.

**Expected**: the startup pass moves the message to Trash.

## Scenario 9: Non-code and already-Trash messages are untouched

1. Have a non-code message older than 30 minutes and a code message already in Trash.
2. Run expiry.

**Expected**: neither message is moved or purged by this feature.

## Scenario 10: List reads do not fetch bodies

1. Fill a page with code and non-code messages whose bodies are not resident in the list path.
2. Read the inbox page under statement/row counting.

**Expected**: the page returns the code values with the same bounded list-query shape; no `message_contents` body read occurs per row.
