# postio-session

Headless composition root: wires store, runtime, sync/search/calendar/signature engines, and the verb vocabulary without any toolkit.

## Key files
- `src/lib.rs`, `src/engine.rs`: session open, wiring, store key & refusal handling
- `src/actions.rs`, `src/actions/`: verb implementations and undo recording
- `src/extraction.rs`, `src/attachment_text.rs`: out-of-process `postio-extract-helper` runner
- `src/search.rs`, `src/reading.rs`, `src/list_mail.rs`: query execution and mail reads
- `src/onboarding.rs`, `src/provision.rs`, `src/signin.rs`: account setup and presets

## Tests & traps
- Suite: `cargo nextest run -p postio-session --test session_suite [case]`
- Unit: `cargo nextest run -p postio-session --lib`
- Read `docs/gotchas/store.md` and `docs/gotchas/sync.md` before changing actions or startup.
