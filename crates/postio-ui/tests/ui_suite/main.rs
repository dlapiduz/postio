//! A case that sets a process-global (`set_var`, crate attributes) does not belong in this binary:
//! it would change what its neighbours see.

mod calendar_accounts;
mod calendar_agenda;
mod calendar_conflict;
mod calendar_detail;
mod calendar_grid;
mod calendar_popover;
mod calendar_quick_add;
mod calendar_screen;
mod calendar_sync;
mod composer_conformance;
mod editor_session;
mod hostile_mail;
mod keybindings_doc;
mod keymap_api;
mod keymap_defaults;
mod keymap_live;
mod keymap_sheet;
mod one_keymap;
mod reader_tokens;
mod remote_blocked_document;
mod sender_authenticity;
mod shortcuts;
mod source_view;
mod tokens;
