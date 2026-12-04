# Architecture decision records

One file per decision, numbered in the order made, in the compact format below. The table says where each stands. History lives in git: when a decision changes, rewrite its ADR in place.

Format, at most about 250 words: `# ADR NNNN — title`, then `Status` (Accepted, Superseded by ADR XXXX, or Amended date) with the latest decision date, `Decision` (1-3 sentences), `## Rules` (what other work must obey), `## Why` (reasons, rejected alternatives in a clause each) and `## Revisit when`. A superseded ADR is a three-line tombstone. Number the next one in sequence and never renumber.

| ADR | Decision | Where it stands |
|---|---|---|
| [0001](0001-imap-library.md) | IMAP library: `io-imap` | Built (`postio-account`) |
| [0002](0002-extensible-command-vocabulary.md) | An extensible command vocabulary | Amended 2026-11-22: extension layer removed; the registry is the vocabulary |
| [0003](0003-rich-text-compose.md) | Rich-text (HTML) compose | Built |
| [0004](0004-composer-document-model.md) | The composer's document, and where it lives | Built (`postio-body`) |
| [0005](0005-multiple-accounts.md) | Multiple accounts and the unified inbox | Built |
| [0006](0006-oauth-and-provider-presets.md) | OAuth 2, and what "providers are data" has to mean | Built |
| [0008](0008-filters-and-rules.md) | Filters and rules: one language, two evaluators | Saved searches, `header:` and the digest-rule matcher built; the rules engine is on `feature/rules`, not on `main` |
| [0009](0009-ai-subsystem.md) | The AI subsystem | `postio-ai` built as the client for a local model Focus uses; summarise, draft and semantic search not built |
| [0010](0010-mcp-surface.md) | Exposing Postio over MCP | Built: `postio-mcp`; amended 2026-10-14 to allow archive, move and label; amended 2026-11-28 for counts, query writes and folders; amended 2026-11-30 for cleanup proposals |
| [0011](0011-docs-site.md) | The docs site | Built |
| [0012](0012-add-account-and-orientation.md) | Adding a second account, and orienting a first-time user | Built |
| [0013](0013-event-fanout.md) | Event fan-out: a hub between producers and subscribers | Built |
| [0014](0014-encryption-at-rest.md) | The local store encrypts itself | Built; the mechanism is ADR 0038's, the threat model is this one's |
| [0015](0015-threaded-list.md) | One row per thread, and the conversation pane | Built |
| [0016](0016-full-mailbox-backfill-by-default.md) | Full-mailbox backfill by default, folders optionally excluded | Built |
| [0017](0017-backfill-cost-attachments-memory-disk-encryption.md) | What "download everything" costs, and the four axes that pay for it | Built on Turso (ADR 0038); amended 2026-11-22 |
| [0018](0018-jmap-and-gmail-backends.md) | JMAP and Gmail REST backends, on Pimalaya crates | Built |
| [0019](0019-macos-frontend.md) | A native macOS frontend over `postio-session` | Built; rebuilt as Focus by `specs/009-focus-macos` |
| [0020](0020-where-message-bodies-live.md) | Message bodies live in the store; the blob store keeps attachments | Built; per-row zstd, no dictionary (see 0038) |
| [0021](0021-exactly-once-send.md) | Sending is at-most-once | Built |
| [0022](0022-extensions-contribute-rows-not-pixels.md) | Extensions contribute table rows, not pixels | Policy only; no extension layer exists |
| [0023](0023-reader-fonts-are-served-not-inlined.md) | The reader's fonts are served over a scheme, not inlined | Built |
| [0024](0024-layout-intent-and-constraint.md) | Layout intent is stored; the viewport's constraint is applied | Accepted; Focus and the terminal app follow the rule |
| [0025](0025-arbitrary-headers-are-indexed-rows.md) | Arbitrary headers are stored on the row and indexed as rows | Built |
| [0026](0026-a-saga-carries-its-own-coordinates.md) | A saga's remove phase carries its own coordinates | Built |
| [0027](0027-the-header-index-is-budgeted-per-message.md) | The header index is budgeted per message | Built |
| [0028](0028-a-rule-runs-the-same-verb-a-keystroke-does.md) | A rule runs the same verb a keystroke does | Decided; waits on the rules engine |
| [0029](0029-one-control-vocabulary.md) | One control vocabulary | Built |
| [0030](0030-a-rule-stages-where-it-can-be-carried-out.md) | A rule stages where it can be answered and carried out | Decided; waits on the rules engine |
| [0031](0031-the-settings-window-is-one-model-two-frames.md) | The settings window is one model in two frames | Built |
| [0032](0032-the-conversation-is-one-document.md) | The conversation is one document | Built; its screen-reader gate is still open |
| [0033](0033-a-reply-quotes-what-the-reader-shows.md) | A reply quotes what the reader shows | Built |
| [0034](0034-one-composer-in-the-pane-many-in-windows.md) | One composer in the pane, many in windows | Built |
| [0035](0035-mailbox-roles-are-mapped-per-account.md) | Mailbox roles are mapped per account | Built |
| [0036](0036-a-sidebar-row-is-a-folder-or-a-view.md) | A sidebar row is a folder or a view | Built |
| [0037](0037-a-misspelling-is-answered-with-a-suggestion.md) | A misspelling is answered with a suggestion | Built |
| [0038](0038-the-store-is-turso-not-sqlcipher.md) | The store is Turso, and ADR 0014 keeps its threat model | Built |
| [0039](0039-the-composer-is-a-native-surface-over-the-document.md) | The composer is a native surface over the document | Built (`postio-widgets`); replaces 0003 Q2 |
| [0040](0040-the-store-keeps-few-connections-maintains-its-counts-and-budgets-its-index.md) | The store keeps few connections, maintains its counts, and budgets its index | Proposed; the connection half (§1) landed with #1602, the rest awaits the maintainer |
| [0041](0041-one-app-opens-the-store-at-a-time.md) | One app opens the store at a time; each runs the host inside it | Built |
| [0042](0042-the-reading-renderer-is-disconnected-and-memory-safe.md) | The reading renderer is disconnected and memory-safe | Built |
| [0043](0043-focus-is-the-one-desktop-app.md) | Focus is the one desktop app, and the GTK it draws lives in `postio-widgets` | Built; the classic app was removed (T256; `specs/007-postio-focus/classic-parity.md`) |
| [0044](0044-every-frontend-is-observable-and-storyboarded.md) | Every frontend is observable and storyboarded | Accepted, with `specs/008-storyboards` |
| [0045](0045-focus-behaviour-lives-in-postio-focus.md) | Focus's behaviour lives in `postio-focus`; frontends draw its intents | Accepted, with `specs/009-focus-macos` |
| [0046](0046-content-identity-is-distinct-from-mailbox-identity.md) | Content identity is distinct from mailbox identity | Accepted, built in #1780 |
| [0047](0047-one-feature-set-for-the-workspace.md) | One feature set for the workspace: `postio-workspace-hack`, and a boundary is what a crate can call | Built |
| [0048](0048-per-contact-settings-are-the-one-home-of-sender-keyed-settings.md) | Per-contact settings are the one home of sender-keyed settings | Built for pins, markers, one-sender digests and the HTML treatment |
| [0049](0049-each-layer-asserts-its-own-question.md) | Each test layer asserts its own question: branches once, frontends assert composition | Built; enforced per surface (archived spec 012) |
| [0050](0050-a-folder-is-created-locally-first.md) | A folder is created, renamed and deleted locally first | Accepted (#2271), amended (#2275) |
| [0051](0051-ci-tests-what-a-change-reaches.md) | CI tests what a change reaches; the merge queue tests the combination | Accepted |
