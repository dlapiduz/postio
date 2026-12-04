# postio-ui

Toolkit-free presentation logic shared by GTK, macOS, and TUI (ADR 0019): keymaps, tokens, labels, verb scope, paging window, and reader HTML assembly. No GTK, no SQL, no engine.

## Key files
- `src/scope.rs`: single source of truth for message vs thread verb scope (`target`, `footer`)
- `src/times.rs`: single home for user-facing clock formatting (`check-times-have-one-home.py`)
- `src/keymap.rs`, `src/shortcuts.rs`, `src/cheatsheet.rs`: bindings and hint derivation
- `src/list.rs`, `src/focus_row.rs`, `src/focus_state.rs`, `src/selection.rs`: windowed list & rows
- `src/reader/document.rs`, `src/reader/thread.rs`, `src/reader/authenticity.rs`: reader HTML + CSP
- `src/search_view.rs`, `src/contacts_view.rs`, `src/tokens.rs`: surface view models & design tokens

## Tests & traps
- Suite: `cargo nextest run -p postio-ui --test ui_suite [case]`
- Unit: `cargo nextest run -p postio-ui --lib`
- Never format clock hours outside `src/times.rs`, and keep tokens in sync with `Design/_ds`.
