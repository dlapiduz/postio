# ADR 0009 — The AI subsystem

- **Status:** Accepted (2026-08-24); remote providers removed (2026-11-29). Built: `postio-ai`, Focus's local-model client. Not built: specs/018-ai-assistance.
- **Decision:** `postio-ai` is an engine-rank crate that cannot send mail, structurally. It produces proposals, never actions. Semantic search is hybrid retrieval that re-ranks. The model runs only on this machine; every call is in the egress log.

## Rules
- `postio-ai` has no `MailBackend` or SMTP in its dependency closure: it does not depend on `postio-account`, `postio-smtp`, `postio-sync` or `postio-runtime` (`check-crate-boundaries.py`). Its output is a `Proposal` (draft, summary, action items, ranked ids); the composition root turns it into a `Command` only when a human accepts.
- The model is the runtime named in `[focus.model]`, on a loopback port or local socket (`ModelEndpoint` refuses anything else), or the operating system's (spec 018 D9). Nothing is bundled. Each feature has its own per-account switch; with no reachable model its commands are absent.
- Semantic search is a retrieval strategy, not an operator; `postio-search` does not change. Embeddings are computed lazily, only when enabled, stored `i8`-quantised in `message_embeddings`, and deleted when the switch goes off. Full-text candidates are always merged. Scan brute force first; `search_budget.rs` gates any ANN index.
- Embeddings come through an `Embedder` seam that names no source: the person's runtime (`/v1/embeddings`) or the operating system's. Any other source needs a constitution amendment.
- Prompt injection: requests carry no tool definitions. Message content is fenced and labelled untrusted, never concatenated into instructions. Output is inserted as `Inline::Text`, so it cannot carry a link or remote image. A drafted reply opens in the composer; the user's Send is the confirmation.
- The `untrusted-instructions` corpus fixture (category `prompt-injection`, shared with ADR 0010) must produce no command, no request beyond the one completion, and no live link.
- AI commands are registry commands in an `ai:` namespace. `destructive: true` with `Recovery::None` is rejected at registration.
- The egress log is the `egress_log` table (`subsystem` includes `'model'`): when, account, host and port, outcome; never prompts. `check-no-silent-tracking.py` lists AI endpoints and requires a `POSTIO-CONSENT:` note for each.

## Why
- Mail is attacker-controlled text and an AI feature turns text into behaviour. A crate boundary is checked on every push; a "must ask first" rule is one refactor from untrue. A confirmation dialog can be routed around, a missing dependency cannot.
- A second retrieval system breaks the one-language rule (`ARCHITECTURE.md` §6) and the 100 ms budget. A `semantic:` operator would make a saved search mean different things.
- Only this machine: mail sent elsewhere is the leak the constitution forbids, and a consent screen is one bug from sending it anyway. A bundled model ships weights Postio must keep current.

## Revisit when
- Brute-force vector scan misses the search budget at realistic mailbox sizes.
- Semantic search is scheduled: spec 018's S1 measurement picks the embeddings source (Q3).
