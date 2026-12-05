//! One binary for `postio-host`'s integration tests.
//!
//! Each file in `tests/` gets its own executable from cargo, and each links
//! this workspace's dependency stack whether it uses it or not, so cases
//! live here as modules and share one link.
//!
//! **A case that needs its own process does not belong here**: one that sets
//! a process-global (`set_var`, a global subscriber or allocator), runs
//! itself again as a child by test name. Give
//! it a file of its own in `tests/` and say why at its top.

mod auto_empty;
mod backend_choice;
mod calendar_agenda;
mod calendar_privacy;
mod calendar_range;
mod calendar_reminders;
mod e2e;
mod gnupg_keyring;
mod key_import;
mod measurement;
mod oauth;
mod oauth_signin;
mod printing;
mod reclaim;
mod search_index;
mod source_view;
mod trust_anchors;
mod validation_expiry;
mod validation_filing;
