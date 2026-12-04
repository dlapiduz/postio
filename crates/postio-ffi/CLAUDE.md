# postio-ffi

UniFFI boundary for the native Swift macOS app (`macos/`, ADR 0019). Builds and tests on Linux and macOS; `postio-uniffi-bindgen` generates Swift bindings from its `cdylib` metadata; the `staticlib` and `cdylib` are built only by `scripts/macos-build.sh` and `scripts/ffi-bindgen.sh`.

## Key files
- `src/session.rs`: exported `Session`, lifecycle, store open, agent socket
- `src/event.rs`: append-only `UiEvent` stream drained by Swift `nextEvent()`
- `src/focus*.rs`: bridges to `postio-focus` surfaces (list, search, calendar, contacts, compose, reader, rules)
- `src/registry.rs`: command metadata and `INTERCEPTED` agreement with `PostioKit`
- `src/stack.rs`: dedicated engine stack for Swift cooperative threads (512 KiB default)

## Tests & traps
- Suite: `cargo nextest run -p postio-ffi --test ffi_suite [case]`
- Mac build: `scripts/macos-build.sh --lib-only` then `scripts/macos-test.sh`
- Read `macos/CLAUDE.md` and `docs/gotchas/macos.md` before changing exported signatures.
