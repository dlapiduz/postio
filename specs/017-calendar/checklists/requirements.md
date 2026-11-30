# Specification Quality Checklist: Calendar

**Purpose**: Validate specification completeness and quality before proceeding to planning
**Created**: 2026-11-22
**Feature**: [spec.md](../spec.md)

## Content Quality

- [x] No implementation details (languages, frameworks, APIs)
- [x] Focused on user value and business needs
- [x] Written for non-technical stakeholders
- [x] All mandatory sections completed

## Requirement Completeness

- [x] No [NEEDS CLARIFICATION] markers remain
- [x] Requirements are testable and unambiguous
- [x] Success criteria are measurable
- [x] Success criteria are technology-agnostic (no implementation details)
- [x] All acceptance scenarios are defined
- [x] Edge cases are identified
- [x] Scope is clearly bounded
- [x] Dependencies and assumptions identified

## Feature Readiness

- [x] All functional requirements have clear acceptance criteria
- [x] User scenarios cover primary flows
- [x] Feature meets measurable outcomes defined in Success Criteria
- [x] No implementation details leak into specification

## Notes

- The spec names standards (CalDAV, iTIP, RFC 6764) and Postio's own rules
  (spec 007, ADR 0041) because they bound what a person sees. The crates and
  code are in `plan.md` only.
- The maintainer answered Q1 to Q4 on 2026-11-22, Q5 on 2026-11-23, Q6 to Q8
  on 2026-11-26, and Q9 to Q12 on 2026-11-29. They are recorded under
  Clarifications as decisions.
- **Re-checked 2026-11-29**, after the focus-calendar handoff was adopted:
  - every screen of the handoff (01 to 13) has a section in "The surface"
    and a row in its table, and every state names its screen where it has
    one;
  - every key the handoff names is either taken, or replaced by Mail's verb
    with the reason (Q12); `contracts/calendar-mode.md` lists every clash
    checked against `docs/keybindings.md`;
  - the defaults taken where nobody decided are A1 to A7, each overturnable;
  - four calls remain the maintainer's, as recommendations: O1 (where the
    results tabs go), O2 (the Calendars popover's key), O3 (opening the
    invitation's mail from its popover), O4 (calendar-only accounts). They
    are not [NEEDS CLARIFICATION] markers: each has a recommended default
    the build can use, and changing it later is small.
- `tasks.md` orders the handoff's work; the grid views are no longer held.
  The tasks slice is held (Q10).
