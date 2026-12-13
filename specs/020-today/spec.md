# Feature Specification: Today — what needs you, in one place

**Feature Branch**: `feature/today`

**Created**: 2026-12-06

**Status**: Draft. Scheduled by the maintainer on 2026-12-06, to land before
0.9 with spec 018's local-model use cases. Q1 answered the same day
(slice F).

**Input**: The maintainer, 2026-12-06: "We should also create a 'day/plan'
view along with mail and calendar that uses the local model to show the
most pressing emails that are still in the inbox unanswered along with
calendar things. We can also add tracking for orders that are pending and
some other things."

## Context

Postio already knows most of what a day asks of a person, spread across
places:

| What exists | Where |
|---|---|
| **Needs-action markers** (a question or a to-do, with a due date when the text gives one), from the built-in detector or the model | spec 007 FR-104, FR-105; spec 018 D10 |
| **Replied state**: whether the person wrote in a thread after a message | spec 007 guards (FR-111), remind-if-no-reply |
| **Time-sensitive mail** (deliveries, bookings, check-ins, appointments) kept in the inbox for a day, then filtered | spec 007 FR-112 |
| **Calendar**, a section beside Mail with Day, Plan, Week and Month views, and invitations to answer | spec 017 |
| **The local model**, the person's runtime or the Mac's, with verified references | spec 018 D4, D9 |

What a person cannot do is see it together: what is still waiting on them,
what is on the calendar, and what is on its way to them. Mail sorts by
arrival, Calendar by time, and a parcel's three messages are three rows,
the last of them filtered away a day after it arrived.

"Plan" is already Calendar's default view (spec 017), so this section is
called **Today**.

## Decisions this spec takes

**D1. Today is a third section, beside Mail and Calendar.**

- Mac: a third segment in the toolbar, "Today ⌘3". GTK: a third view in the
  switcher, `ctrl+3`. Terminal: a mode on `g y`.
- It owns no data. Every row is a view of a message, an event or an order
  that lives elsewhere, and a verb on a row acts on that thing: Return opens
  the thread or the event, `r` replies, `e` marks done as in Mail.
- It keeps its own cursor and scroll, as each section does (spec 017).

**D2. Three parts, top to bottom.**

| Part | What it holds | Empty, it says |
|---|---|---|
| **Needs you** | Inbox mail waiting on the person, most pressing first (D3) | "Nothing is waiting on you." |
| **Calendar** | The rest of today's events, then tomorrow's first; invitations still unanswered | "Nothing else today." |
| **On the way** | Orders not yet delivered, and those delivered today (D5) | the part is hidden |

**D3. "Needs you" is mail still in the inbox that the person has not
answered, and that asks something of them.**

- **In**: a needs-action marker (a question or a to-do); a due date read
  from the text; an invitation not yet answered; time-sensitive mail still
  in its day (FR-112).
- **Out**: mail the person replied to after it arrived, filtered mail,
  digests, a snoozed thread until it wakes, a muted thread.
- **Out once it has passed** (the maintainer, 2026-12-11: "if a follow up
  to an email is past due it doesn't make sense to have it as pending"): a
  to-do a day after its due date, an invitation once its event has ended,
  and mail with no date in it 14 days after it arrived. A reminder the
  person set stays until they dismiss it. The mail stays in the inbox; only
  the Today row goes.
- **Order without the model**: a due date first, soonest first; then
  questions before to-dos; then senders the person writes to most; then
  oldest first. The order is the same tomorrow for the same mail.
- **With the model**: each row gets a one-line "why", which quotes the mail
  byte for byte as every statement does (spec 018 D4): "Asks for the slides
  before Thursday noon". The model may also order the part, but ordering is
  sorting mail the person did not point at, so it waits for E1's record as
  filing does (spec 018 D10). Until then the rule order stands and the model
  only writes the "why".

**D4. The calendar part is spec 017's data, read only.** Today's remaining
events and all-day items, tomorrow's first event, and a line for an overlap.
Accepting or declining an invitation from here is spec 017's verb on its
row.

**D5. An order is gathered from mail, and nothing is fetched.**

- **What makes one**: an order confirmation, a shipping notice, "out for
  delivery", "delivered", a cancellation or a return, from the same sender
  and order number. Messages without a number join an order by thread.
- **What it shows**: the merchant (the sender's display name), the order
  number, its status, what the mail says about when it arrives, and the
  latest message. Each of those is a byte-exact span of a message, whether
  rules or the model found it.
- **Never fetched**: Postio does not ask a carrier or a merchant where a
  parcel is. A tracking link in the mail opens in the browser on the
  person's click only (`POSTIO-CONSENT:`), as every link does.
- **It leaves "On the way"** a day after "delivered" or "out for delivery",
  at once when cancelled, when the person dismisses it (`e`, done as in
  Mail, undoable), and when nothing has been heard of it for 30 days. Its
  mail is never deleted and stays where filtering put it; only the Today
  row goes.
- **A delivery whose notice was deleted is done** (the maintainer,
  2026-12-12): a delivered order leaves once its latest mail is in the
  Trash. An order still on its way stays whatever became of its mail: people
  who delete shipping notices as they read them still want the parcel
  watched.
- **What arrived is not in transit**: the part and the header count what is
  still moving, what is out today and what was delivered, each for what it
  is ("1 in transit · 5 delivered").
- **An order with no number is told apart by what its mail names**: the
  part of its latest subject after the colon ("Delivered 2 items: Clothing,
  Swimwear" is "Clothing, Swimwear"). A subject that names nothing adds
  nothing.
- **A receipt is not on the way** (the maintainer, 2026-12-11): an order
  whose only mail is a confirmation that says nothing about arrival is not
  shown. It appears when its mail says when it arrives or that it shipped.
- **A progress strip says nothing.** Mail that prints every stage ("Ordered,
  Shipped, Out for delivery, Delivered") names none of them as the status;
  the strips are data, as the phrases are.
- **Mail with no number and no thread** is closed by the same sender's later
  unnumbered mail that is further along: "delivered" closes the "shipped"
  that came before it.
- **Filtered mail still counts.** A shipping notice is filtered a day after
  it arrives (FR-112), and its order stays in Today. This is where filtered
  delivery mail stays useful.

**D6. Today works without a model.** Rules make every part: markers from
the detector, the rule order, orders from subject phrases and number
patterns that are data (as `senders.toml` is). The model adds the "why",
dates and items rules miss, and, after E1, the order.

**D7. Nothing waits.** Today draws from the store at once and under the
interaction budget. Model work runs off the UI path and fills rows in as it
answers. Opening Today never starts a model question that is already
answered for the same message.

## Clarifications

### Answered

- **Q1. What else belongs in Today?** The maintainer, 2026-12-06: all four
  candidates, each a widget of its own that shows only when it has
  something, so a quiet day shows only what it has. Making the widgets
  customizable (which show, and in what order) is planned in its own spec,
  022, and not built for 0.9.
  - **A: Coming up**: bookings, check-ins, flights and appointments found in
    mail in the next seven days and not yet in the calendar, each offering
    "Add to calendar" (spec 018 C25). Shown only while one falls in the
    next seven days.
  - **B: Bills due**: statements and invoices with a due date read from the
    mail, until paid or dismissed. Shown only while one is unpaid.
  - **C: Follow-ups**: questions the person sent that got no answer (spec 018
    C9). Shown only while one is waiting.
  - **D: Catch me up**: the brief of what was decided while they were away
    (spec 018 C2), at the top when they have been away a day or more.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - See what needs me today (Priority: P1)

A person presses `mod+3` in the morning. Needs you lists four messages, the
one with a deadline today first. The calendar part shows two meetings and
an unanswered invitation. On the way shows a parcel "Out for delivery".
They press `r` on the first row, reply, and the row leaves.

**Why this priority**: it is the request: one place for what is waiting,
built from what Postio already knows.

**Independent Test**: Over a corpus mailbox and a calendar, assert each
part's rows and their order, that a reply removes its row, that filtered,
digested, snoozed and muted mail never appears, and that opening Today reads
the store under budget with a counted number of statements.

**Acceptance Scenarios**:

1. **Given** three unanswered messages with markers and one with a due date
   today, **When** the person opens Today, **Then** the dated one is first,
   then the questions, then the to-dos.
2. **Given** a row, **When** the person replies to it, **Then** the row
   leaves Needs you.
3. **Given** a thread the person replied in after the last message,
   **When** Today opens, **Then** it is not in Needs you.
4. **Given** nothing waiting, **When** Today opens, **Then** Needs you says
   "Nothing is waiting on you."

---

### User Story 2 - Track orders on their way (Priority: P1)

A person orders a lamp. The confirmation, the shipping notice and "Out for
delivery" make one row in On the way: "Lamp Shop · order 4821 · Out for
delivery · arriving today". The shipping notice was filtered after a day,
and the row stays. A day after "Delivered" it leaves.

**Why this priority**: the second thing asked for, and the place where
filtered delivery mail stops being lost.

**Independent Test**: Over corpus fixtures for one order's messages (made up,
`example.com`), assert that they gather into one order, the status follows
the newest message, every shown field is a span of its message, nothing
connects anywhere, and the order leaves on time and on dismissal.

**Acceptance Scenarios**:

1. **Given** a confirmation and a shipping notice with the same order
   number, **When** Today opens, **Then** one row shows status "Shipped".
2. **Given** "Delivered", **When** a day has passed, **Then** the order
   leaves On the way.
3. **Given** an order, **When** the person presses `e`, **Then** it leaves,
   and undo brings it back.
4. **Given** a tracking link in the mail, **When** Today is drawn, **Then**
   nothing is fetched, and the link opens only on a click.

---

### User Story 3 - Today without a model (Priority: P2)

With no `[focus.model]`, Today still shows every part, in the rule order,
with no "why" lines.

**Why this priority**: every feature keeps its path without a model (spec
018 D2).

**Independent Test**: With no model, assert the parts and order of US1 and
US2, and zero model connections.

**Acceptance Scenarios**:

1. **Given** no model, **When** Today opens, **Then** the parts show, ordered
   by rule, and no row has a "why".

---

### User Story 4 - The model says why (Priority: P2)

With a model, each Needs-you row has a line saying what is asked, quoting the
mail. Pressing the line opens the message at that passage.

**Why this priority**: it turns a list of subjects into a list of what to do,
and it is what "uses the local model" asks for first.

**Independent Test**: With the fake model, assert each "why" quotes its
message byte for byte, a fabricated quote is dropped, the rule order holds
until E1's record exists, and markup in an answer is drawn as text.

**Acceptance Scenarios**:

1. **Given** a model, **When** Today opens, **Then** rows draw at once and
   their "why" lines fill in.
2. **Given** a "why" whose quote is not in the message, **When** it is
   shown, **Then** that row has no "why".
3. **Given** no E1 record for ordering, **When** the model proposes an
   order, **Then** the rule order stands.

---

### Edge Cases

- **Several accounts**: Needs you and On the way cover every account, each
  row marked with its account as Mail marks it.
- **An order whose number appears in two merchants' mail**: orders are keyed
  by sender domain and number, so they stay apart.
- **An order with no number**: it joins by thread; a lone message with no
  number and no thread is its own order, which the sender's later unnumbered
  mail closes when it is further along (D5).
- **A long time away**: Needs you shows the 20 most pressing and a count of
  the rest, with "Show all" opening Mail filtered to them.
- **Midnight**: the calendar part rolls to the new day without a restart.
- **Encrypted mail** (spec 016) is never read for an order or a "why".

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Today MUST be a section beside Mail and Calendar, on
  `mod+3` in the graphical apps and `g y` in the terminal (D1).
- **FR-002**: Today MUST show Needs you, Calendar and On the way, each with
  its empty state (D2).
- **FR-003**: Needs you MUST hold only inbox mail the person has not answered
  that carries a marker, a due date, an unanswered invitation, or is
  time-sensitive and within its day; and MUST exclude filtered, digested,
  snoozed and muted mail, a to-do a day past due, an invitation whose event
  has ended, and undated mail older than 14 days (D3).
- **FR-004**: Without E1's record for ordering, Needs you MUST be in the rule
  order of D3, and that order MUST be stable for the same mail.
- **FR-005**: A "why" MUST quote its message byte for byte, or MUST NOT be
  shown (spec 018 D4).
- **FR-006**: An order MUST be gathered from mail only. Postio MUST NOT
  connect to a carrier or merchant for it (D5).
- **FR-007**: Every field of an order MUST be a span of one of its messages.
- **FR-008**: An order MUST leave On the way a day after delivery or "out for
  delivery", at once on cancellation, on dismissal and after 30 days with no
  news; a confirmation that says nothing of arrival MUST NOT be shown; an
  unnumbered order MUST leave when its sender's later unnumbered mail is
  further along. Dismissal MUST be undoable, and no mail is deleted by any
  of them.
- **FR-009**: An order MUST stay in Today when its messages are filtered.
- **FR-010**: Today MUST draw without waiting on a model, and MUST keep the
  interaction and local-read budgets (constitution V), with a counted read.
- **FR-011**: Order phrases and number patterns MUST be data, never named
  merchants or carriers in code (constitution VII, providers are data).
- **FR-012**: Each model use in Today MUST have its switch in
  `[focus.model]`: `today_why` (on demand, on by default) and
  `today_order` (background, off by default, and used only with E1's
  record).

### Key Entities

- **Order**: an account, the sender's domain, an order number or a thread,
  a status (ordered, shipped, out for delivery, delivered, cancelled,
  returned), what the mail says about arrival, its messages, and whether it
  was dismissed.
- **Order event**: a message, the order it belongs to, the status it says,
  and the spans it was read from.
- **Today row**: a message, an event or an order, with its part, its place
  in the order, and an optional "why".

## Success Criteria *(mandatory)*

- **SC-001**: Today opens within the 100 ms local-read budget at 100,000
  messages, asserted as a count of statements.
- **SC-002**: Across the corpus, Needs you holds zero filtered, digested,
  snoozed, muted or answered messages.
- **SC-003**: Zero connections are made for orders, in every test.
- **SC-004**: Every shown order field and every "why" is found byte for byte
  in its message, in 100% of cases across the corpus and the fake model.
- **SC-005**: One key from anywhere reaches Today, and one key acts on a row.

## Assumptions

- Calendar's data and verbs are spec 017's; Today adds no calendar storage.
- Orders are read from mail the person already has; no account at a
  merchant or carrier is involved.
- The model is spec 018's: the person's runtime or the Mac's (D9), under its
  rules.
- Nothing here is designed for iOS, which is on hold.
