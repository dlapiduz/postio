# Feature Specification: Today's widgets, chosen and ordered by the person

**Feature Branch**: `feature/today-widgets` (not created)

**Created**: 2026-12-06

**Status**: Planned, not scheduled. The maintainer, 2026-12-06: "We should
plan on making it customizable", and "create a spec for the customization
and punt it". Not part of 0.9.

**Input**: Spec 020 Q1's answer: Today shows top mail, the day's agenda and
insights (orders, coming up, bills, follow-ups, catch me up), each a widget
that shows only when it has something.

## Context

Spec 020 fixes Today's widgets and their order: Needs you, Calendar, then
On the way, with slice F's Coming up, Bills due, Follow-ups and Catch me up
each hidden while empty. Everyone sees the same page in the same order.

## Decisions this spec takes

**D1. Widgets are the person's to show, hide and order.** Every widget spec
020 defines can be turned off or moved; none can be added that Postio does
not define.

**D2. The choice lives in `config.toml`.** A `[today] widgets` list names
the widgets in order; a widget not listed is hidden. No list means spec
020's order. The file is the one settings store (ADR 0031), edited through
Settings or by hand.

**D3. Hidden while empty still holds.** A widget the person keeps still
shows only when it has something.

**D4. One place to change it, every frontend.** A Today pane in Settings
(GTK and Mac) and the terminal's settings both write the list through
`postio-config`'s patcher; Today redraws on the file's change.

## Open questions

- **Q1. Reordering by keyboard on Today itself** (move a widget up or down
  where it is drawn), or only in Settings?
- **Q2. Per-account widgets** (Bills due for one account only), or one list?

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Hide a widget (Priority: P1)

A person who never shops online turns off On the way in Settings; Today no
longer shows it, even when a shipping notice arrives.

**Independent Test**: the config patcher writes the list; the controller
test draws Today without the widget.

### User Story 2 - Put what matters first (Priority: P2)

A person moves Calendar above Needs you; Today draws it first, in every
frontend.

### Edge Cases

- A list naming a widget this build does not know: ignored, said in
  Settings.
- An empty list: Today shows the sentence that nothing is chosen, and how
  to choose.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Today MUST draw only the widgets in `[today] widgets`, in its
  order, or spec 020's order when the list is absent.
- **FR-002**: A widget MUST stay hidden while it has nothing to show,
  whether or not the person chose it.
- **FR-003**: Settings MUST change the list through `postio-config`, leaving
  the rest of the file byte for byte.
- **FR-004**: The keys on Today MUST NOT change with the widgets shown; a
  hidden widget's verbs are absent, not dead.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A change in Settings redraws Today within the interaction
  budget.
- **SC-002**: The same list draws the same page in GTK, the terminal and
  the Mac.

## Assumptions

- Spec 020, slice F included, is on main.
