# postio-host

In-process store owner and request handler serving each frontend over `postio-client` (ADR 0041): paging, reading, search, compose, contacts, calendar, settings, and upkeep.

## Key files
- `src/lib.rs`, `src/startup.rs`: `Host` lifecycle, client dispatch loop, store lock
- `src/reading.rs`, `src/threads.rs`, `src/source.rs`, `src/parts.rs`: message/thread loading and attachments
- `src/compose.rs`, `src/contacts.rs`, `src/search.rs`, `src/settings.rs`: domain handlers
- `src/focus/`: Focus-specific host feeds and contact/setting caches
- `src/maintenance.rs`, `src/proposals.rs`, `src/notify.rs`: background upkeep and notifications

## Tests & traps
- Suite: `cargo nextest run -p postio-host --test host_suite [case]`
- Unit: `cargo nextest run -p postio-host --lib`
- Frontends should talk to `postio-host` via `postio-client`, never open `postio-storage` directly.
