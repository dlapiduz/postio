# postio-widgets

Reusable GTK4/libadwaita widgets drawn outside the main window (ADR 0043): Blitz reader view, native `GtkTextView` composer, settings, pickers, chips, and keycaps. No store, protocol, host, or `postio-gtk` dependency.

## Key files
- `src/composer/mod.rs`, `src/editor.rs`: native composer view over `postio_body::Document` (ADR 0039)
- `src/body_view/`, `src/reader/`: memory-safe Blitz message renderer (ADR 0042, no WebKit)
- `src/settings.rs`, `src/present/settings/`: settings sheets and presenters
- `src/onboarding.rs`, `src/capture.rs`, `src/widgets/`: onboarding, Obsidian capture, shared controls
- `src/style.rs`: CSS loading and token styling

## Tests & traps
- Suite: `cargo nextest run -p postio-widgets --test widgets_suite [case]` (Linux / GTK4 host only)
- Read `docs/gotchas/gtk.md` and `docs/gotchas/composer.md` before changing the editor or CSS.
- Never add `blocking::now` calls (`scripts/checks/check-blocking-now-sites.py`).
