# Feature Specification: Validation codes

**Feature Branch**: `018-validation-codes`

**Created**: 2026-12-04

**Status**: Draft

**Input**: User description: "Validation-code emails must never be automatically filtered out of the inbox. A Copy code action must appear next to the code in the open email. The email must be deleted after 30 minutes. The code must also be visible and copyable directly from the inbox row." Clarifications: Linux and macOS graphical apps only, not the terminal; override Focus's automatic spam/automated filing, not explicit user rules; move to Trash after 30 minutes; start the timer at arrival; show the code in the row and the open message; detect numeric and clearly labeled alphanumeric codes with conservative false-positive guards.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Copy a code without hunting for it (Priority: P1)

A person receives an email containing a one-time sign-in or verification code. The code is visible in the inbox row. They can copy it directly from that row, or open the message and copy it from beside the code in the message.

**Why this priority**: Finding and transcribing a short-lived code is the central task. Copying it removes transcription errors and saves time.

**Independent Test**: Deliver a message with a supported code; verify that the same code appears in its inbox row and open message, and that each Copy code action places exactly that code on the system clipboard.

**Acceptance Scenarios**:

1. **Given** an arriving message with a clearly presented numeric one-time code, **When** it appears in the inbox, **Then** the row shows the code and a Copy code action.
2. **Given** that message is open, **When** the person views it, **Then** the same code is shown with a Copy code action beside it.
3. **Given** the code is shown in either place, **When** the person activates Copy code, **Then** the clipboard contains exactly the code and no surrounding label, whitespace, or other message text.
4. **Given** the person has copied the code, **When** they paste into another application, **Then** the pasted value is that code.
5. **Given** a message without a supported code, **When** it appears in the inbox or is opened, **Then** no code or Copy code action is shown.

### User Story 2 - Keep a code email in the inbox (Priority: P1)

A message carrying a supported one-time code arrives while Focus is filing routine mail automatically. The message remains in the inbox so the person can find it. A rule the person explicitly created can still move it.

**Why this priority**: A code is useless if automatic filing hides the message before the person sees it.

**Independent Test**: Deliver supported code messages through arrival filing and an inbox sweep; verify automatic filing leaves them in the inbox while an explicitly created matching rule still applies.

**Acceptance Scenarios**:

1. **Given** automatic spam or automated filing would move an arriving code message out of the inbox, **When** the message is filed, **Then** it remains in the inbox.
2. **Given** an inbox sweep would automatically move a code message out of the inbox, **When** the sweep runs, **Then** the message remains in the inbox.
3. **Given** an explicitly created user rule matches a code message, **When** the rule runs, **Then** the rule's action applies normally.
4. **Given** an ordinary message without a supported code, **When** automatic filing runs, **Then** its filing behaviour is unchanged.

### User Story 3 - Let a code email expire (Priority: P2)

A code email is temporary. Thirty minutes after it arrives, Postio moves it to Trash. It then follows the account's normal Trash retention and deletion behaviour.

**Why this priority**: Codes are short-lived and sensitive, and expired code emails are clutter. Expiry keeps the inbox tidy without bypassing normal recovery and retention.

**Independent Test**: With a controlled clock, deliver code and non-code messages, advance to the expiry boundary, and verify only the code message moves to Trash and retains normal Trash behaviour.

**Acceptance Scenarios**:

1. **Given** a code message arrived less than 30 minutes ago, **When** expiry runs, **Then** it stays where it is.
2. **Given** a code message arrived exactly 30 minutes ago, **When** expiry runs, **Then** it moves to Trash.
3. **Given** a code message has moved to Trash, **When** the person looks for it, **Then** it is available in Trash and is not permanently purged by this feature.
4. **Given** a message without a supported code, **When** 30 minutes pass, **Then** this feature does not move it.
5. **Given** the app was not running at the 30-minute boundary, **When** it next runs expiry, **Then** the expired code message moves to Trash.

### Edge Cases

- A message contains several numbers or code-like strings: only a code supported by clear verification context may be shown; ambiguity must not turn order numbers, dates, prices, tracking numbers, or identifiers into copyable codes.
- A message contains both a numeric code and a labeled alphanumeric code: show one code only when the message makes the intended choice clear.
- A code appears in quoted history or a signature rather than the newest message content: it must not be presented as the code for the new message.
- A message says a code expires or asks the recipient to ignore a message they did not request: the expiry rule still uses the message's arrival time, not a lifetime stated in its text.
- A sender puts a code in the subject but not the body: the message may still expose the code when the subject clearly labels it as a one-time code.
- A code message is filed by an explicit user rule before 30 minutes: expiry still moves it to Trash at the same deadline.
- The account is offline at the deadline: the local move to Trash and its queued server effect follow normal local-first delete behaviour.
- A code message has already been moved to Trash or another mailbox by the person: expiry does not move it again or change that choice.
- A message has no usable received time: it is not expired by this feature.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The system MUST detect a numeric one-time code of 4 to 8 digits when the message clearly presents it as a sign-in, verification, security, confirmation, or one-time code.
- **FR-002**: The system MUST detect an alphanumeric one-time code only when an explicit code label is adjacent to the candidate and the candidate is 4 to 12 letters or digits with at least one letter and one digit.
- **FR-003**: Detection MUST use the visible subject and newest message content, excluding quoted history, signatures, and non-visible content.
- **FR-004**: Detection MUST conservatively reject dates, times, prices, order numbers, tracking numbers, account identifiers, phone numbers, URLs, and other code-like text without clear one-time-code context.
- **FR-005**: A message MUST expose at most one detected code. When more than one candidate remains, the system MUST choose only a candidate made clear by the message's wording; otherwise it MUST expose no code.
- **FR-006**: The inbox row for a message with a detected code MUST show the code and a Copy code action without requiring the message body to be opened.
- **FR-007**: The open message MUST show the detected code with a Copy code action beside it.
- **FR-008**: Activating Copy code from either surface MUST place exactly the detected code on the system clipboard, without labels or surrounding whitespace.
- **FR-009**: The Copy code action MUST be reachable by pointer and keyboard on Linux and macOS, with an accessible name that identifies it as copying the code.
- **FR-010**: Automatic Focus spam or automated filing MUST NOT move a message with a detected code out of the inbox, whether filing happens on arrival or during a later automatic sweep.
- **FR-011**: Explicit user-created rules MUST continue to apply to code messages exactly as they do to other messages.
- **FR-012**: The system MUST move a code message to the account's Trash when 30 minutes have elapsed since its received time.
- **FR-013**: Expiry MUST use the message's received time, not its body text, the time it was opened, or the time detection completed.
- **FR-014**: Expiry MUST run when an app next has the opportunity after the deadline, including when no app was running at the exact deadline.
- **FR-015**: Moving a code message to Trash MUST use normal message deletion semantics, preserve normal Trash retention, and MUST NOT permanently purge it.
- **FR-016**: Expiry MUST NOT move a code message that is already in Trash, and MUST NOT affect messages in Drafts or Sent.
- **FR-017**: Messages without a detected code MUST retain existing filing, display, and expiry behaviour.
- **FR-018**: Detection, row display, Copy code, and expiry MUST run in every mode, not only Postio Focus. Only the automatic-filing exemption is Focus-specific.
- **FR-019**: Automatic Focus filing of a new inbox arrival MUST wait until the local body check for a validation code has completed. Explicit user-created rules MUST NOT wait for that check.
- **FR-020**: If the body cannot be made available for the code check, the arrival MUST resume normal automatic filing rather than remain in the inbox indefinitely.
- **FR-021**: Detection, row display, copy, filing exemption, and expiry MUST work without network access once the message and its visible content are available locally.

### Key Entities

- **Detected validation code**: The single code a message presents for one-time use, together with the message it belongs to and the time that message was received. It is derived from message content and is not a credential store.
- **Code message**: A message with a detected validation code. It remains subject to explicit user rules and normal Trash retention, but not automatic Focus filing out of the inbox.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In the supported-code acceptance corpus, every message with an intended code exposes exactly that code, and every message without a supported code exposes none.
- **SC-002**: A person can copy a code from the inbox row or the open message in one activation, with no selection or editing of message text.
- **SC-003**: All supported code messages remain in the inbox after automatic spam filing and automatic inbox sweeps; all matching explicit user rules still run.
- **SC-004**: Every code message that remains in scope reaches Trash at or after 30 minutes from its received time, and no non-code message is moved by this feature.
- **SC-005**: The inbox continues to load without retrieving full message bodies for every row.

## Assumptions

- Detection, row display, Copy code, and expiry apply in every mode. Only automatic Focus filing is mode-specific.
- Automatic filing may wait for a new arrival's body check so a code is not missed. Explicit user rules run without waiting; a body that cannot be fetched does not block automatic filing forever.
- The feature applies to messages received while it is available, using the received timestamp supplied by the account or server. It does not require a historical backfill of existing mail.
- "Automatic Focus spam or automated filing" means filing decisions made without an explicit user rule or user action. Explicit rules and deliberate moves take precedence.
- The 30-minute lifetime is fixed for this feature; no preference or per-message duration is introduced.
- A code is displayed only while its message is in a list or open surface that already has the detected code available. The feature does not turn message lists into a credential history.
- Normal account Trash behaviour, including retention and permanent deletion after the account's configured period, remains unchanged.
- Notification, compose, search, and terminal surfaces are unchanged.
