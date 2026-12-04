# postio-gtk

The Linux desktop app (`postio`, Focus UI). Draws intents from `postio-focus` using `postio-widgets`; no SQL and no mail protocol in direct dependencies (ADR 0041, ADR 0045).

## Key files
- `src/window.rs`: `FocusWindow` shell, intent dispatch, surface lifecycle
- `src/startup.rs`: window-first startup, store opener, MCP agent socket listener
- `src/open.rs`, `src/reading_pane.rs`, `src/thread_bar.rs`: message & thread view
- `src/list/row.rs`, `src/results.rs`, `src/results_files.rs`: inbox and search rows
- `src/calendar/grid.rs`, `src/contacts/view.rs`, `src/digest.rs`: secondary surfaces
- `src/keys.rs`, `src/verbs.rs`: keyboard forwarding into `postio-focus`

## Tests & traps
- Suite: `cargo nextest run -p postio-gtk --test focus_suite [case]` (Linux / GTK4 host only)
- Packaging: `cargo nextest run -p postio-gtk --test packaging`
- Read `docs/gotchas/gtk.md` and `docs/gotchas/tests.md` before changing widgets, CSS, or tests.
