# Feature Specification: Search by meaning at any mailbox size

**Feature Branch**: `feature/meaning-index` (not created)

**Created**: 2026-12-06

**Status**: Planned, not scheduled. The maintainer, 2026-12-06: "Lets create
a spec for this but not build it yet." Not part of 0.9.

**Input**: Spec 018 slice D measured the brute-force scan (spike S1) and
capped it; above the cap a mailbox searches by words only.

## Context

Search by meaning is part of every search, not a separate one: the main
search box, "Ask your mail" and Today all run spec 018's hybrid search,
which keeps every full-text hit and adds the nearest messages by meaning
(reciprocal rank fusion, `postio-index` `executor/hybrid.rs`).

The nearest messages are found by scanning every stored vector (ADR 0009
Q3). Spike S1, on a release build with 768-dimension `vector8` vectors:

| Messages embedded in an account | Scan |
|---|---|
| 50,000 | about 90 ms |
| 100,000 | about 180 ms |
| 250,000 | 1.0 to 1.5 s |

Local search has a 100 ms budget (constitution), so `SCAN_CAP` (50,000)
turns meaning off for an account above it, and that account's search is
words only. People with large mailboxes, who most need to find mail by
meaning, lose it.

## Decisions this spec takes

**D1. An approximate nearest-neighbour index on this machine.** Vectors
stay in the store; an index beside them answers "the nearest k" without a
full scan. No crate links an inference engine (constitution 1.6.0); an
index is not one.

**D2. The index is derived data.** It is rebuilt from `message_embeddings`
whenever it is missing, stale or from another model family, and deleted
with the switch, as the vectors are. A lost index costs a rebuild, never a
result.

**D3. Exact below the cap, approximate above it.** Under 50,000 vectors the
scan stays (it is exact and within budget); the index takes over above it.
The hybrid merge does not change: it gets k candidates either way.

## Open questions

- **Q1. Which index?** Candidates: an HNSW graph in a Rust crate, stored as
  a file beside the store and encrypted like it; the store engine's own
  vector index if it gains a real one; or IVF with product quantisation.
  Measured against: build time for 250,000 vectors, query time, recall
  against the exact scan, disk and memory.
- **Q2. Until it is built**: answered by the maintainer, 2026-12-06 (option
  B). Meaning runs up to 250,000 messages in two steps: full-text results
  first, within budget, and the scan's results joining the list when it
  answers (spec 018 T051). The index replaces the scan's second step.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Meaning in a large mailbox (Priority: P1)

A person with 180,000 messages in one account searches "lease renewal" and
finds the message that says "the apartment contract is up in March",
within the search budget.

**Independent Test**: a corpus of 250,000 synthetic vectors; the index's
top 10 against the exact scan's, and the query's wall time on the nightly
bench.

### User Story 2 - The index looks after itself (Priority: P2)

After a macOS upgrade changes the embedding family, or after the index
file is deleted, search keeps working by words and meaning returns once
the index is rebuilt in the background.

### Edge Cases

- An account crossing the cap while the person searches.
- An index built for one model family queried with another's vector.
- The store and the index out of step after a crash.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Search by meaning MUST answer within the local search budget
  at 250,000 embedded messages in an account.
- **FR-002**: The index's top 10 MUST match the exact scan's in at least 9
  of 10 places on the measurement corpus.
- **FR-003**: The index MUST be rebuilt, not trusted, when it is missing,
  stale or from another model family, and deleted with the switch.
- **FR-004**: Every full-text hit MUST still be kept (spec 018 FR-022).
- **FR-005**: The index MUST be stored encrypted, as the store is, and never
  leave the machine.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: Meaning search under 100 ms at 250,000 embedded messages, on
  the nightly bench.
- **SC-002**: Recall at 10 of 0.9 or better against the exact scan.
- **SC-003**: The index costs no more disk than the vectors themselves.

## Assumptions

- Spec 018 slice D (vectors, backfill, hybrid merge) is on main.
- 768-dimension `vector8` vectors, as S1 measured.
