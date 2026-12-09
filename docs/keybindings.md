# Keyboard reference

<!-- Generated from `postio-core`'s command registry and the one
box's mode table by `crates/postio-ui/tests/ui_suite/keybindings_doc.rs`.
Do not edit by hand:
change the registry and run `POSTIO_UPDATE_DOCS=1 cargo test -p postio-ui`. -->

Every command below is also in the `Ctrl+K` palette and the `?` cheat
sheet of every app that offers it, because all three are generated
from one table.

Every Postio app has this one keymap. A command only some apps offer
says which in the Where column, and keeps its key free in the others.
`docs/PRODUCT.md` §8 records how the keys were settled; this table is
the registry.

## Rebinding

Every binding is overridable from the `[keys]` section of
`config.toml`, keyed by the command id in the last column. A list
replaces the command's default key, and may hold several; `[]` leaves
the command with no key:

```toml
[keys]
archive = ["w"]
first_message = ["g g"]
prev_message = ["k", "p"]
flag = []
```

A chord joins modifiers to a key with `+` (`ctrl+k`); a sequence
separates chords with a space (`g g`). Shift is written into the
character, so `A` is what you get by holding shift — `a` and `A` are
different bindings. An override that cannot be used, or that collides
with a key already taken in the same place, is reported in the settings
panel and the command keeps its default.

`mod` is the primary accelerator: Control here, Command on macOS.
Every default above uses it, which is why the same `config.toml`
means the same thing on both. Writing `ctrl` instead pins the
binding to Control everywhere.

While you are typing, single-key bindings do not fire. Only `Escape`,
the function keys, and chords holding `Ctrl`, `Alt` or `Super` reach a
command from inside a text field.

## Bindings

| Keys | Command | Where | Undo | Id |
|---|---|---|---|---|
| `j` or `Down` | Next message | List, thread, reader, search, digest, Filtered view, search results, thread outline, calendar, calendar window |  | `next_message` |
| `k` or `Up` | Previous message | List, thread, reader, search, digest, Filtered view, search results, thread outline, calendar, calendar window |  | `prev_message` |
| `g g` | First message | List, thread, reader, search, search results, calendar, calendar window |  | `first_message` |
| `G` | Last message | List, thread, reader, search, search results, calendar, calendar window |  | `last_message` |
| `Return` or `o` | Open message | List, thread, reader, search, digest, Filtered view, search results, thread outline, calendar, calendar window |  | `open_message` |
| `x` | Toggle selection | List, thread, reader, search, Filtered view, search results |  | `toggle_selection` |
| `J` or `shift+Down` | Extend selection down | List, reader, search, Filtered view |  | `extend_selection_down` |
| `K` or `shift+Up` | Extend selection up | List, reader, search, Filtered view |  | `extend_selection_up` |
| `* a` or `ctrl+a` or `X` | Select all | List, thread, reader, search, Filtered view, search results |  | `select_all` |
| `u` | Previous view | List, thread, reader |  | `prev_view` |
| `Escape` | Back | Everywhere |  | `back` |
| `alt+o` | Toggle result order | Search, search results |  | `toggle_result_order` |
| `]` or `n` or `alt+Down` | Next message in thread | List, thread, reader |  | `next_in_thread` |
| `[` or `p` or `alt+Up` | Previous message in thread | List, thread, reader |  | `prev_in_thread` |
| `Z` | Fold or unfold this message | Thread |  | `toggle_fold` |
| `ctrl+o` | View original | List, thread, reader |  | `view_original` |
| `ctrl+shift+o` or `alt+o` | Reader view | List, thread, reader |  | `toggle_reader_view` |
| `alt+d` | Darken this message | List, thread, reader (not the terminal) |  | `darken_message` |
| `O` | Show original or app colours | Reader (not the terminal) |  | `switch_treatment` |
| `ctrl+f` | Find in message | List, thread, reader, source |  | `find_in_message` |
| `ctrl+g` or `F3` | Next match | List, thread, reader |  | `find_next` |
| `ctrl+shift+g` or `shift+F3` | Previous match | List, thread, reader |  | `find_previous` |
| `ctrl+plus` or `ctrl+equal` or `ctrl+KP_Add` | Zoom in | List, thread, reader (not the terminal) |  | `zoom_in` |
| `ctrl+minus` or `ctrl+KP_Subtract` | Zoom out | List, thread, reader (not the terminal) |  | `zoom_out` |
| `ctrl+0` or `ctrl+KP_0` | Actual size | List, thread, reader (not the terminal) |  | `zoom_reset` |
| `;` or `ctrl+shift+e` | Expand all | Thread |  | `expand_all` |
| `r` or `ctrl+r` | Reply | List, thread, reader, composer, search results |  | `reply` |
| `a` or `ctrl+shift+r` | Reply to all | List, thread, reader, composer |  | `reply_all` |
| `f` or `ctrl+shift+f` | Forward | List, thread, reader, composer |  | `forward` |
| `e` or `ctrl+shift+a` | Archive | List, thread, reader, digest, search results | Undoable | `archive` |
| `#` or `Delete` | Delete | List, thread, reader, Filtered view, search results, calendar, calendar window | Undoable | `delete` |
| `v` | Move to… | List, thread, reader, search results | Undoable | `move` |
| `s` | Flag | List, thread, reader, Filtered view | Undoable | `flag` |
| `I` or `U` | Mark read or unread | List, thread, reader, Filtered view, search results | Undoable | `toggle_read` |
| `b` | Snooze | List, thread, reader, search results | Undoable | `snooze` |
| `B` | Unsnooze | List, thread, reader | Undoable | `unsnooze` |
| `h` or `ctrl+h` | Remind if no reply… | List, thread, reader, composer | Undoable | `remind_if_no_reply` |
| `l` | Add label… | List, thread, reader, search results | Undoable | `add_label` |
| `y` | Accept invitation | List, thread, reader, calendar, calendar window | Undo briefly | `accept_invite` |
| `Y` | Decline invitation | List, thread, reader, calendar, calendar window | Undo briefly | `decline_invite` |
| `d` | Digest rule… | List, thread, reader, digest |  | `digest_rule` |
| `D` | Stop digesting this sender | Reader, digest | Undoable | `stop_digesting_sender` |
| `V` | Source and verification | List, thread, reader |  | `view_source` |
| `ctrl+p` | Print… | List, thread, reader |  | `print` |
| `t` | Translate | Reader |  | `translate_message` |
| `S` | Summarise thread | List, thread, reader |  | `summarise_thread` |
| `g h` | Catch me up | List, thread, reader, search |  | `catch_me_up` |
| `g m` | Show what was sent | List, thread, reader |  | `show_model_input` |
| `A` | Open attachment or link… | List, thread, reader |  | `open_attachment_or_link` |
| `-` | Dismiss marker | List, thread, reader | Undoable | `dismiss_marker` |
| `=` | Dismiss order | List, thread, reader | Undoable | `dismiss_order` |
| `plus` | Dismiss bill | List, thread, reader | Undoable | `dismiss_bill` |
| `_` | Dismiss warning | Reader |  | `dismiss_warning` |
| `.` | More actions | Reader |  | `more_actions` |
| `F8` | Read beside the list or over it | List |  | `toggle_reading_pane` |
| `/` or `alt+ctrl+f` | Search | List, thread, reader, search, folder list, search results, thread outline, calendar, calendar window |  | `search` |
| `ctrl+s` | Save search as folder | Search, search results |  | `save_search` |
| `ctrl+BackSpace` or `alt+BackSpace` | Back to words | Search, search results |  | `back_to_words` |
| `ctrl+Return` | Show all results | Search (not the terminal) |  | `show_all_results` |
| `alt+Delete` | Forget recent search | Search (not the terminal) |  | `forget_recent` |
| `alt+Return` | Exclude suggestion | Search (not the terminal) |  | `exclude_suggestion` |
| `ctrl+bracketleft` | Back in history | List, search results (not the terminal) |  | `history_back` |
| `ctrl+bracketright` | Forward in history | List, search results (not the terminal) |  | `history_forward` |
| `ctrl+alt+1` | Show threads | Search results (not the terminal) |  | `results_threads` |
| `ctrl+alt+2` | Show files | Search results (not the terminal) |  | `results_files` |
| `ctrl+alt+3` | Show people | Search results (not the terminal) |  | `results_people` |
| `ctrl+alt+4` | Show events | Search results (not the terminal) |  | `results_events` |
| `alt+f` | Filter by sender | Search results (not the terminal) |  | `filter_from` |
| `alt+t` | Filter by recipient | Search results (not the terminal) |  | `filter_to` |
| `alt+d` | Filter by date | Search results (not the terminal) |  | `filter_date` |
| `alt+w` | Filter by folder | Search results (not the terminal) |  | `filter_anywhere` |
| `alt+l` | Filter by label | Search results (not the terminal) |  | `filter_label` |
| `alt+Left` | Earlier month | Search results (not the terminal) |  | `step_range_back` |
| `alt+Right` | Later month | Search results (not the terminal) |  | `step_range_forward` |
| `space` | Quick Look | Search results (not the terminal) |  | `quick_look` |
| `]` | Next match | Search results (not the terminal) |  | `next_match` |
| `[` | Previous match | Search results (not the terminal) |  | `prev_match` |
| `1` | Run looser search 1 | Search results (not the terminal) |  | `pick_relaxation_1` |
| `2` | Run looser search 2 | Search results (not the terminal) |  | `pick_relaxation_2` |
| `3` | Run looser search 3 | Search results (not the terminal) |  | `pick_relaxation_3` |
| `4` | Run looser search 4 | Search results (not the terminal) |  | `pick_relaxation_4` |
| `ctrl+Down` | Save file | Search results (not the terminal) |  | `save_file` |
| `c` or `ctrl+n` | Compose | List, thread, reader |  | `compose` |
| `ctrl+Return` or `alt+s` or `alt+Return` | Send | Composer | Undo briefly | `send` |
| `ctrl+shift+Return` or `alt+S` | Schedule send… | Composer |  | `schedule_send` |
| `ctrl+s` | Save draft | Composer |  | `save_draft` |
| `ctrl+d` | Discard draft | Composer | Asks first | `discard_draft` |
| `ctrl+shift+m` or `alt+m` | Mark as sent | List, composer |  | `mark_sent` |
| `ctrl+shift+y` or `alt+r` | Retry send | List, composer |  | `retry_send` |
| `ctrl+shift+x` or `alt+x` | Cancel send | List, composer |  | `cancel_send` |
| `ctrl+shift+a` or `alt+a` | Attach file… | Composer |  | `attach_file` |
| `ctrl+shift+c` or `alt+c` | Cc and Bcc | Composer |  | `copy_fields` |
| `ctrl+shift+g` or `alt+g` | Insert image… | Composer |  | `insert_image` |
| `ctrl+shift+e` or `alt+shift+e` | Edit in external editor | Composer (terminal) |  | `edit_externally` |
| `ctrl+shift+p` or `alt+p` | Toggle preview | Composer (terminal) |  | `toggle_preview` |
| `ctrl+b` | Bold | Composer |  | `bold` |
| `ctrl+i` or `alt+i` | Italic | Composer |  | `italic` |
| `ctrl+alt+1` or `alt+1` | Heading 1 | Composer |  | `heading_1` |
| `ctrl+alt+2` or `alt+2` | Heading 2 | Composer |  | `heading_2` |
| `ctrl+alt+3` or `alt+3` | Heading 3 | Composer |  | `heading_3` |
| `ctrl+alt+4` or `alt+4` | Heading 4 | Composer |  | `heading_4` |
| `ctrl+alt+5` or `alt+5` | Heading 5 | Composer |  | `heading_5` |
| `ctrl+alt+6` or `alt+6` | Heading 6 | Composer |  | `heading_6` |
| `ctrl+alt+0` or `alt+0` | Normal text | Composer |  | `normal_text` |
| `ctrl+shift+8` or `alt+8` | Bulleted list | Composer |  | `bullet_list` |
| `ctrl+shift+7` or `alt+7` | Numbered list | Composer |  | `numbered_list` |
| `ctrl+shift+k` or `alt+k` | Insert link… | Composer |  | `insert_link` |
| `ctrl+shift+j` or `alt+j` | Suggest a subject | Composer |  | `suggest_subject` |
| `ctrl+shift+9` or `alt+9` | Quote block | Composer |  | `quote_block` |
| `ctrl+shift+s` or `alt+asciitilde` | Strikethrough | Composer |  | `strikethrough` |
| `ctrl+e` or `alt+grave` | Inline code | Composer |  | `inline_code` |
| `ctrl+alt+c` or `alt+C` | Code block | Composer |  | `code_block` |
| `ctrl+alt+C` | Code language | Composer (not the terminal) |  | `code_language` |
| `ctrl+shift+6` or `alt+t` | Task list | Composer |  | `task_list` |
| `ctrl+alt+x` or `alt+X` | Done or not done | Composer |  | `toggle_task` |
| `ctrl+bracketright` or `alt+greater` | Indent | Composer |  | `indent` |
| `ctrl+bracketleft` or `alt+less` | Outdent | Composer |  | `outdent` |
| `ctrl+alt+minus` or `alt+minus` | Divider | Composer |  | `divider` |
| `shift+Return` | Line break | Composer (not the terminal) |  | `line_break` |
| `ctrl+shift+t` or `alt+bar` | Table | Composer |  | `table` |
| `ctrl+backslash` or `alt+backslash` | Clear formatting | Composer |  | `clear_formatting` |
| `1` | Add row below | Table picker (not the terminal) |  | `table_row_below` |
| `2` | Add row above | Table picker (not the terminal) |  | `table_row_above` |
| `3` | Add column right | Table picker (not the terminal) |  | `table_column_right` |
| `4` | Add column left | Table picker (not the terminal) |  | `table_column_left` |
| `5` | Delete row | Table picker (not the terminal) |  | `table_delete_row` |
| `6` | Delete column | Table picker (not the terminal) |  | `table_delete_column` |
| `l` | Align column left | Table picker (not the terminal) |  | `table_align_left` |
| `c` | Align column center | Table picker (not the terminal) |  | `table_align_center` |
| `r` | Align column right | Table picker (not the terminal) |  | `table_align_right` |
| `Delete` | Delete table | Table picker (not the terminal) |  | `table_delete` |
| `ctrl+alt+v` or `alt+V` | Paste as Markdown | Composer (not the terminal) |  | `paste_markdown` |
| `ctrl+alt+f` or `alt+F` | Formatting | Composer (not the terminal) |  | `formatting` |
| `ctrl+alt+s` | Edit as Markdown or rich text | Composer (not the terminal) |  | `toggle_markdown_source` |
| `ctrl+alt+i` or `alt+I` | Download and attach image | Composer |  | `attach_remote_image` |
| `z` or `ctrl+z` | Undo | List, thread, reader, account list, digest, Filtered view, search results, calendar, calendar window |  | `undo` |
| `ctrl+k` | Command palette | Everywhere |  | `command_palette` |
| `?` | Keyboard shortcuts | List, thread, reader, calendar, calendar window |  | `cheat_sheet` |
| `ctrl+comma` or `alt+comma` | Settings | Everywhere |  | `settings` |
| `ctrl+shift+n` or `alt+n` | Add account | Everywhere |  | `add_account` |
| `ctrl+e` | Edit configuration | List, thread, reader |  | `edit_config` |
| `ctrl+q` | Quit Postio | Everywhere |  | `quit` |
| `alt+i` | Show remote images | List, thread, reader |  | `show_images` |
| `alt+I` | Always show images from this sender | List, thread, reader |  | `always_show_images` |
| `M` | Unsubscribe from this list | List, thread, reader, digest |  | `unsubscribe` |
| `C` | Clear what the list sent | List, thread, reader, digest | Undoable | `clear_list_mail` |
| `g l` | Go to folders | List, thread, reader, search |  | `go_to_folders` |
| `g i` | Go to inbox | List, thread, reader, search, folder list, digest, Filtered view, calendar, calendar window |  | `go_to_inbox` |
| `g d` | Go to drafts | List, thread, reader, search, folder list, calendar, calendar window |  | `go_to_drafts` |
| `g t` | Go to sent | List, thread, reader, search, folder list, calendar, calendar window |  | `go_to_sent` |
| `g s` | Go to flagged | List, thread, reader, search, folder list, calendar, calendar window |  | `go_to_flagged` |
| `g a` | Go to archive | List, thread, reader, search, folder list, calendar, calendar window |  | `go_to_archive` |
| `g b` | Go to snoozed | List, thread, reader, search, folder list, calendar, calendar window |  | `go_to_snoozed` |
| `g o` | Go to outbox | List, thread, reader, search, folder list, calendar, calendar window |  | `go_to_outbox` |
| `g j` | Go to junk | List, thread, reader, search, folder list, calendar, calendar window |  | `go_to_junk` |
| `g #` | Go to trash | List, thread, reader, search, folder list, calendar, calendar window |  | `go_to_trash` |
| `g f` | Go to Filtered | List, thread, reader, search, folder list, calendar, calendar window |  | `go_to_filtered` |
| `g r` | Go to digest rules | List, thread, reader, search, folder list, calendar, calendar window |  | `go_to_digest_rules` |
| `alt+1` | Saved search 1 | List, thread, reader, search, folder list, calendar, calendar window |  | `saved_search_1` |
| `alt+2` | Saved search 2 | List, thread, reader, search, folder list, calendar, calendar window |  | `saved_search_2` |
| `alt+3` | Saved search 3 | List, thread, reader, search, folder list, calendar, calendar window |  | `saved_search_3` |
| `alt+4` | Saved search 4 | List, thread, reader, search, folder list, calendar, calendar window |  | `saved_search_4` |
| `!` | Show only what has an action | List, search results |  | `toggle_has_action` |
| `Return` | Enable or disable account | Account list |  | `toggle_account_enabled` |
| `Delete` | Remove account | Account list | Undoable | `remove_account` |
| `c` | Update account credential | Account list |  | `update_credential` |
| `r` | Rebuild search index | Account list |  | `rebuild_account_index` |
| `m` | Set as default account | Account list |  | `set_default_account` |
| `M` | Map mailbox role | Account list | Undoable | `map_mailbox_role` |
| `F2` | Rename folder | List, folder list, picker | Undoable | `rename_folder` |
| `F7` | New folder | List, folder list | Undoable | `create_folder` |
| `shift+F7` | Delete folder | List, folder list, picker | Undoable | `delete_folder` |
| `g n` | Next scope | List, folder list |  | `next_scope` |
| `F5` | Refresh | List, thread, reader |  | `refresh` |
| `Page_Down` or `space` | Scroll reading pane down | List, thread, reader |  | `scroll_reader_down` |
| `Page_Up` or `shift+space` | Scroll reading pane up | List, thread, reader |  | `scroll_reader_up` |
| `0` | Choose option 0 | Picker |  | `picker_choose_0` |
| `1` | Choose option 1 | Picker |  | `picker_choose_1` |
| `2` | Choose option 2 | Picker |  | `picker_choose_2` |
| `3` | Choose option 3 | Picker |  | `picker_choose_3` |
| `4` | Choose option 4 | Picker |  | `picker_choose_4` |
| `5` | Choose option 5 | Picker |  | `picker_choose_5` |
| `6` | Choose option 6 | Picker |  | `picker_choose_6` |
| `7` | Choose option 7 | Picker |  | `picker_choose_7` |
| `8` | Choose option 8 | Picker |  | `picker_choose_8` |
| `9` | Choose option 9 | Picker |  | `picker_choose_9` |
| `tab` | Type a date | Picker |  | `picker_type_date` |
| `space` | Toggle option | Picker |  | `picker_toggle` |
| `Return` | Confirm | Picker |  | `picker_confirm` |
| `]` | Next reference | Digest |  | `next_reference` |
| `[` | Previous reference | Digest |  | `prev_reference` |
| `tab` | Summary or messages | Digest |  | `toggle_digest_summary` |
| `R` | Restore to inbox | Filtered view | Undoable | `restore_filtered` |
| `1` | Reason 1 | Filtered view |  | `filtered_tab_1` |
| `2` | Reason 2 | Filtered view |  | `filtered_tab_2` |
| `3` | Reason 3 | Filtered view |  | `filtered_tab_3` |
| `4` | Reason 4 | Filtered view |  | `filtered_tab_4` |
| `5` | Reason 5 | Filtered view |  | `filtered_tab_5` |
| `6` | Reason 6 | Filtered view |  | `filtered_tab_6` |
| `7` | Reason 7 | Filtered view |  | `filtered_tab_7` |
| `1` | Verification | Source |  | `source_tab_verification` |
| `2` | Headers | Source |  | `source_tab_headers` |
| `3` | Raw | Source |  | `source_tab_raw` |
| `ctrl+c` | Copy all | Source |  | `copy_source` |
| `ctrl+s` | Save as .eml… | Source |  | `save_source` |
| `Return` | Show | Source |  | `unfold_part` |
| `a` | Accept this key | Source | Undoable | `accept_key` |
| `x` | Forget this key | Source | Undoable | `forget_key` |
| `i` | Import key… | Source |  | `import_key` |
| `F` | Filter what is in the inbox… | List | Undoable | `sweep_inbox` |
| `T` | Capture a task… | List, thread, reader, capture sheet |  | `capture_task` |
| `N` | Capture a note… | List, thread, reader, capture sheet |  | `capture_note` |
| `ctrl+p` | Change project | Capture sheet |  | `capture_change_project` |
| `alt+s` | Use the subject instead | Capture sheet |  | `capture_use_subject` |
| `ctrl+Return` or `alt+Return` | Add to the vault | Capture sheet |  | `capture_write` |
| `L` | Digest mail like this | List |  | `digest_like_this` |
| `E` | Event from this message | Reader (not the terminal) |  | `event_from_message` |
| `P` | Contact from this signature | Reader (not the terminal) |  | `contact_from_signature` |
| `ctrl+alt+a` | Add what the notice offers | Reader (not the terminal) | Undoable | `accept_offer` |
| `ctrl+j` | Suggest a reply | Composer (not the terminal) |  | `suggest_reply` |
| `ctrl+alt+w` | Rewrite shorter | Composer (not the terminal) |  | `rewrite_shorter` |
| `ctrl+alt+k` | Rewrite friendlier | Composer (not the terminal) |  | `rewrite_friendlier` |
| `ctrl+alt+p` | Rewrite more formal | Composer (not the terminal) |  | `rewrite_formal` |
| `ctrl+alt+g` | Fix spelling and grammar | Composer (not the terminal) |  | `fix_grammar` |
| `ctrl+shift+l` | Translate my reply | Composer (not the terminal) |  | `translate_reply` |
| `ctrl+alt+j` | Use the suggestion | Composer (not the terminal) |  | `use_suggestion` |
| `ctrl+alt+d` | Dismiss the suggestion | Composer (not the terminal) |  | `dismiss_suggestion` |
| `g c` | Contacts | List, thread, reader, search, folder list, calendar, calendar window (not the terminal) |  | `open_contacts` |
| `i` | Contact popover | List, thread, reader, search results (not the terminal) |  | `contact_popover` |
| `ctrl+i` | Open card |  (not the terminal) |  | `contact_open_card` |
| `ctrl+Return` | Add contact |  (not the terminal) | Undoable | `contact_add` |
| `ctrl+BackSpace` | Ignore sender |  (not the terminal) | Undoable | `contact_ignore` |
| `Left` | Arrival: previous |  (not the terminal) |  | `contact_arrival_prev` |
| `Right` | Arrival: next |  (not the terminal) |  | `contact_arrival_next` |
| `0` | Choose where this sender's mail arrives |  (not the terminal) | Undoable | `contact_set_arrival` |
| `Return` or `o` | Show mail |  (not the terminal) |  | `contact_show_mail` |
| `c` | Write to |  (not the terminal) |  | `contact_compose` |
| `/` | Filter contacts |  (not the terminal) |  | `contacts_filter` |
| `[` | Previous kind tab |  (not the terminal) |  | `contacts_tab_previous` |
| `]` | Next kind tab |  (not the terminal) |  | `contacts_tab_next` |
| `v e` | Everyone from mail |  (not the terminal) |  | `contacts_toggle_everyone` |
| `m` | Merge |  (not the terminal) | Undoable | `contact_join` |
| `plus` | Add address |  (not the terminal) | Undoable | `contact_add_address` |
| `-` | Detach address |  (not the terminal) | Undoable | `contact_detach_address` |
| `P` | Use this address first |  (not the terminal) | Undoable | `contact_set_preferred` |
| `ctrl+shift+n` | New contact |  (not the terminal) | Undoable | `contact_new` |
| `ctrl+e` | Edit contact |  (not the terminal) | Undoable | `contact_edit` |
| `ctrl+s` | Save contact |  (not the terminal) | Undoable | `contact_save` |
| `d` or `Delete` | Delete |  (not the terminal) | Undoable | `contact_delete` |
| `r` | Restore contact |  (not the terminal) | Undoable | `contact_restore` |
| `v d` | Deleted contacts |  (not the terminal) |  | `contacts_toggle_deleted` |
| `g w` | Review contacts | List, thread, reader, search, folder list, calendar, calendar window (not the terminal) |  | `contacts_suggestions` |
| `n` | Not the same person |  (not the terminal) |  | `suggestion_dismiss` |
| `g n` | New group |  (not the terminal) | Undoable | `contact_group_new` |
| `R` | Rename group |  (not the terminal) | Undoable | `contact_group_rename` |
| `l` | Add to group |  (not the terminal) | Undoable | `contact_group_add` |
| `L` | Remove from group |  (not the terminal) | Undoable | `contact_group_remove` |
| `v i` | Import contacts |  (not the terminal) |  | `contacts_import` |
| `v x` | Export contacts |  (not the terminal) |  | `contacts_export` |
| `Right` | Expand thread | List, Filtered view, search results (not the terminal) |  | `expand_thread` |
| `Left` | Collapse thread | List, Filtered view, search results (not the terminal) |  | `collapse_thread` |
| `{` | First message in thread | Reader (not the terminal) |  | `first_in_thread` |
| `}` | Latest message in thread | Reader (not the terminal) |  | `latest_in_thread` |
| `g u` | First unread message in thread | Reader, thread outline (not the terminal) |  | `first_unread_in_thread` |
| `u` | First unread message | Thread outline (not the terminal) |  | `outline_first_unread` |
| `alt+t` | Thread outline | List, reader (not the terminal) |  | `thread_outline` |
| `alt+period` | Thread menu | Reader (not the terminal) |  | `thread_menu` |
| `alt+e` | Reply to latest message | List, reader, composer, search results (not the terminal) |  | `reply_to_latest` |
| `m` | Mute thread | List, reader, search results (not the terminal) | Undoable | `mute_thread` |
| `alt+shift+s` | Split into its own thread | Reader (not the terminal) | Undoable | `split_thread` |
| `alt+v` | Move this message | List, reader, search results (not the terminal) | Undoable | `move_this_message` |
| `alt+Delete` | Delete this message | List, reader, search results (not the terminal) | Undoable | `delete_this_message` |
| `1` | Forward this message | Forward chooser (not the terminal) |  | `forward_what_1` |
| `2` | Forward the whole thread | Forward chooser (not the terminal) |  | `forward_what_2` |
| `3` | Forward the attachments | Forward chooser (not the terminal) |  | `forward_what_3` |
| `ctrl+shift+Down` | Show newer messages | Composer (not the terminal) |  | `show_newer` |
| `ctrl+shift+q` | Expand quoted text | Composer (not the terminal) |  | `expand_quoted` |
| `g e` or `ctrl+2` | Calendar | List, thread, reader, search, folder list, search results, calendar, calendar window |  | `go_to_calendar` |
| `[` | Earlier | Calendar, calendar window |  | `calendar_previous` |
| `]` | Later | Calendar, calendar window |  | `calendar_next` |
| `.` | Today | Calendar, calendar window |  | `calendar_today` |
| `ctrl+1` | Mail | List, thread, reader, search, folder list, search results, calendar, calendar window (not the terminal) |  | `go_to_mail` |
| `g y` or `ctrl+3` | Today | List, thread, reader, search, folder list, search results, calendar, calendar window |  | `go_to_today` |
| `1` | Day | Calendar, calendar window (not the terminal) |  | `calendar_day` |
| `2` | Plan | Calendar, calendar window (not the terminal) |  | `calendar_plan` |
| `3` | Week | Calendar, calendar window (not the terminal) |  | `calendar_week` |
| `4` | Month | Calendar, calendar window (not the terminal) |  | `calendar_month` |
| `h` | Previous day | Calendar, calendar window (not the terminal) |  | `calendar_previous_day` |
| `l` | Next day | Calendar, calendar window (not the terminal) |  | `calendar_next_day` |
| `ctrl+shift+o` | Open in its own window | Composer, calendar (not the terminal) |  | `pop_out` |
| `ctrl+shift+o` | Back into the main window | Calendar window, composer window (not the terminal) |  | `pop_in` |
| `ctrl+w` | Close window | Everywhere (not the terminal) |  | `close_window` |
| `c` | New event | Calendar, calendar window | Undoable | `new_event` |
| `ctrl+e` | Edit event | Calendar, calendar window | Undoable | `edit_event` |
| `v` | Move to… | Calendar, calendar window | Undoable | `move_event` |
| `ctrl+shift+d` or `alt+D` | Duplicate | Calendar, calendar window | Undoable | `duplicate_event` |
| `alt+y` | Accept tentatively | List, thread, reader, calendar, calendar window | Undo briefly | `tentative_invite` |
| `ctrl+s` | Save | Calendar, calendar window | Undoable | `save_event` |
| `ctrl+Return` or `alt+Return` | Save and send | Calendar, calendar window | Undo briefly | `save_and_send_event` |
| `E` | Email attendees | Calendar, calendar window (not the terminal) |  | `email_attendees` |
| `r` | Reschedule | Calendar, calendar window (not the terminal) |  | `reschedule_event` |
| `p` | Propose a time | Calendar, calendar window (not the terminal) |  | `propose_time` |
| `ctrl+j` | Join the call | Calendar, calendar window (not the terminal) |  | `join_call` |
| `C` | Calendars… | Calendar, calendar window (not the terminal) |  | `calendars_popover` |
| `1` | Show or hide calendar 1 | The Calendars popover (not the terminal) |  | `toggle_calendar_1` |
| `2` | Show or hide calendar 2 | The Calendars popover (not the terminal) |  | `toggle_calendar_2` |
| `3` | Show or hide calendar 3 | The Calendars popover (not the terminal) |  | `toggle_calendar_3` |
| `4` | Show or hide calendar 4 | The Calendars popover (not the terminal) |  | `toggle_calendar_4` |
| `5` | Show or hide calendar 5 | The Calendars popover (not the terminal) |  | `toggle_calendar_5` |
| `6` | Show or hide calendar 6 | The Calendars popover (not the terminal) |  | `toggle_calendar_6` |
| `7` | Show or hide calendar 7 | The Calendars popover (not the terminal) |  | `toggle_calendar_7` |
| `8` | Show or hide calendar 8 | The Calendars popover (not the terminal) |  | `toggle_calendar_8` |
| `9` | Show or hide calendar 9 | The Calendars popover (not the terminal) |  | `toggle_calendar_9` |
| `0` | Show all calendars | The Calendars popover (not the terminal) |  | `show_all_calendars` |
| `j` or `Down` | Next field that differs | The conflict dialog (not the terminal) |  | `conflict_next_field` |
| `k` or `Up` | Previous field that differs | The conflict dialog (not the terminal) |  | `conflict_previous_field` |
| `h` or `Left` | Choose this computer's | The conflict dialog (not the terminal) |  | `conflict_choose_mine` |
| `l` or `Right` | Choose the other side's | The conflict dialog (not the terminal) |  | `conflict_choose_theirs` |
| `1` | Keep mine | The conflict dialog (not the terminal) |  | `keep_mine` |
| `2` | Keep theirs | The conflict dialog (not the terminal) |  | `keep_theirs` |
| `Return` | Save the mix | The conflict dialog (not the terminal) |  | `save_mix` |
| `g p` | Go to cleanup proposals | List, thread, reader, search, folder list, calendar, calendar window |  | `go_to_proposals` |
| `#` or `Delete` | Accept the cleanup | A cleanup proposal | Undoable | `accept_proposal` |
| `-` | Dismiss the cleanup | A cleanup proposal |  | `dismiss_proposal` |
| `j` or `Down` | Next proposal | A cleanup proposal |  | `next_proposal` |
| `k` or `Up` | Previous proposal | A cleanup proposal |  | `previous_proposal` |

## The one box

`/` opens one box in the header, and it answers more than one
question. Typing searches mail; a character typed into an empty box
chooses what else to ask, and is absorbed into a marker on the field
rather than staying in the query. Backspace at the start gives the
mode back and keeps what was typed.

| Typed | What it does |
|---|---|
| *(nothing)* | Search all mail |
| `>` | Run a command |
| `#` | Go to a folder |
| `@` | Find a correspondent |
| `+` | Add a label |
