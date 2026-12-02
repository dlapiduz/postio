# Gotchas: the composer

Read before touching the native composer surface (`postio-widgets`'s `composer/native`).

- **A `GtkTextView` can't remove an overlay.** `gtk_text_view_remove` knows only anchored children; for an `add_overlay` child it warns "is not a child" and leaves it drawn. Move overlays with `move_overlay` and hide spares (the composer's `overlays.rs`).
- **An empty text-view line draws no paragraph background.** GTK skips a line with no characters, tag or not, so the composer paints an empty code line's ground as an overlay. Prove drawing with pixels from `WidgetPaintable`, not with `has_tag`.
- **A text field keeps `shift+Return` and `Tab` from the window's resolver.** A command bound to such a key is run by the field's own capture controller (the composer's `body_key_command`).
- **A draft round-trips through HTML or `format=flowed`.** Spaces HTML collapses, a block's last `<br>`, a newline after `<pre>`, a space before a hard break: each is lost unless written specially. After touching `parse`, `to_html` or `flowed`, run `edit_sequences` with `POSTIO_EDIT_SEQUENCES=20000`.
- **A text-view tag made later outranks one made earlier.** A per-table tag made at retag time beats every named tag, so a property a named tag must win (a block's bottom margin) cannot live on it; it goes on a named tag made before the winner (`table-row` before `block-end`).
- **A popover measures nothing until it is shown.** To choose a side before `popup`, measure its child (the picker frame's `side_with_room`).
- **Overlays sit one level down.** `add_overlay` children are a `GtkTextViewChild`'s, not the view's; a test walking `view.first_child()` siblings finds none of them.
