# postio-storage

Encrypted local store over Turso (ADR 0014, ADR 0038) plus encrypted blob store for attachments. Only this crate and `postio-index` execute SQL.

## Key files
- `src/store.rs`, `src/sql.rs`, `src/key.rs`: database open, checkout pool, encryption key handling
- `src/schema.rs`, `src/schema/`: migrations and schema versioning
- `src/repository/messages.rs`, `src/repository/threads.rs`, `src/repository/contacts.rs`: core CRUD & list pages
- `src/blob.rs`, `src/body_codec.rs`: attachment blobs and per-row zstd message body storage
- `src/test_support.rs`: temp stores and `counting` query/scan assertions

## Tests & traps
- Suite: `cargo nextest run -p postio-storage --test storage_suite [case]`
- Unit: `cargo nextest run -p postio-storage --lib`
- Read `docs/gotchas/store.md` and `docs/PERFORMANCE.md` before touching SQL or indexes; every read-path change needs a count/scan assertion.
