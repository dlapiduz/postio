# Specification Quality Checklist: AI assistance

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

- The spec names Postio's own rules (the constitution's Scope, ADR 0009,
  spec 007 FR-165 to FR-175) because they bound what a person sees and what
  leaves the machine. The crates and code are in `plan.md` only.
- The four questions only the maintainer can answer are constitution
  amendments, written as Q1 to Q4 under Clarifications with options, rather
  than as inline markers. Q1 blocks scheduling; Q2 and Q3 default to A, and
  nothing in the spec needs more. Q4 was answered A on 2026-12-05
  (constitution 1.6.0).
- The catalog (C1 to C29) is a list of candidates held to D1 to D11. Six of
  them are written out as US7 to US12; the rest become stories when they are
  scheduled.
- D9 names Apple Intelligence because it is what a person sees in Settings.
  Apple's frameworks and their API are named in `plan.md` only.
- Roadmap spec: `tasks.md` is deliberately absent until it is scheduled.
