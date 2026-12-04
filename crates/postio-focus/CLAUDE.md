# postio-focus

Sans-IO Focus controller (ADR 0045). Owns cursor, selection, surface stack, and key resolution. Frontends (`postio-gtk`, `postio-tui`, `postio-ffi`) send `Input` and apply `Intent`; never add toolkit, store, or runtime dependencies here.

## Key files
- `src/lib.rs`: `FocusController`, `Input`, `Intent`, `Effect`, `Policy`
- `src/keys.rs`, `src/verbs.rs`, `src/folder_verbs.rs`: key and verb resolution
- `src/results.rs`, `src/bar.rs`, `src/dropdown.rs`: search bar and results state
- `src/calendar.rs`, `src/calendar_grid.rs`, `src/contacts.rs`, `src/rules.rs`, `src/digest.rs`: surface controllers
- `src/perform.rs`: maps `Request` to `postio_client::Client`

## Tests & traps
- Suite: `cargo nextest run -p postio-focus --test controller_suite [case]`
- Unit: `cargo nextest run -p postio-focus --lib`
- New Focus behaviour goes here with a controller test before updating any frontend driver (`scripts/checks/driver-parity-baseline.txt`).
