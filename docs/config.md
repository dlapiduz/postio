# Configuration reference

<!-- Generated from `postio-config`'s schema by
`crates/postio-config/tests/config_suite/config_doc.rs`. Do not edit by hand:
change the schema and run `POSTIO_UPDATE_DOCS=1 cargo test -p postio-config`. -->

`~/.config/postio/config.toml` is the settings -- there is no separate
store. A missing or empty file is not an error: every key below has a
working default, and Postio writes a starter file on first run so
there is something to find and edit rather than a blank buffer. The
file is watched and re-parsed live; a key this build does not
recognise survives a round trip untouched, in case a newer Postio
wrote it.

## `[ui]`

| Key | Type | Default | Description |
|---|---|---|---|
| `density` | string | `"airy"` | Message-list row height: `airy`, `comfortable` or `compact`. |
| `theme` | string | `"system"` | Light/dark preference: `system` (follows the desktop), `light` or `dark`. |
| `show_hover_actions` | boolean | `true` | Show per-row actions when the pointer rests over a row. |
| `sender_avatars` | boolean | `true` | Show each row's sender-initials chip. |

The macOS app's appearance. The desktop app and the terminal read none of these: they follow the system's light and dark, and draw rows at fixed heights.

## `[reader]`

| Key | Type | Default | Description |
|---|---|---|---|
| `zoom` | integer | `100` | Message size in percent, from 50 to 300; another value loads as the nearest step. |

## `[sync]`

| Key | Type | Default | Description |
|---|---|---|---|
| `check_for_mail` | string | `"idle"` | How Postio learns of new mail: `idle` (push on INBOX), `poll` (every `poll_interval_secs`) or `manual`. |
| `poll_interval_secs` | integer | `300` | Polling interval for folders without `IDLE`, in seconds. |
| `max_connections` | integer | `5` | Maximum simultaneous IMAP connections per account. |
| `sync_on_startup` | boolean | `true` | Start a sync as soon as the app opens. |
| `body_fetch` | string | `"lazy"` | When message bodies are downloaded: `lazy` (headers first, bodies backfilled) or `eager`. |
| `attachment_fetch` | string | `"on_open"` | When an attachment's bytes are downloaded: `on_open`, `eager`, or `never`. |
| `max_inline_bytes` | integer | `262144` | The largest inline part fetched with the text, so `cid:` images read offline; `0` turns this off. |
| `initial_sync_messages` | integer or string | `5000` | How many messages the first sync reaches back for, newest first, or `"all"` for everything the server has. |
| `notify` | boolean | `true` | Master switch for desktop notifications on new mail. |
| `notify_roles` | array of strings | `["inbox"]` | Which mailbox roles produce a notification when mail arrives in them. |
| `badge` | boolean | `true` | Show the unread inbox thread count on the app's icon (the Dock, on the Mac); nothing at zero. |
| `empty_junk_after_days` | integer | `0 (never)` | Delete Junk older than this many days, here and on the server. Flagged mail stays. 0 keeps all. |
| `empty_trash_after_days` | integer | `0 (never)` | Delete Trash older than this many days, here and on the server. Flagged mail stays. 0 keeps all. |

## `[storage]`

| Key | Type | Default | Description |
|---|---|---|---|
| `max_bytes` | integer | `unset (no limit)` | Ceiling on the local blob store, in bytes; omit for no limit. The store is a cache: it evicts only what is refetchable. |
| `max_bytes` | integer | `unset (no limit)` | Ceiling on the local blob store, in bytes. Omit for no limit; the store is a cache and evicts only what is refetchable, never message text or drafts. |

## `[compose]`

| Key | Type | Default | Description |
|---|---|---|---|
| `signature_on_reply` | string | `"above_quote"` | Where the signature goes on a reply: `above_quote` or `below_quote`. |
| `signature_on_forward` | string | `"above_quote"` | Where the signature goes on a forward. |
| `editor` | string | `""` | The editor a draft is handed to: an application name (`"BBEdit"`), a bundle identifier (`"com.apple.TextEdit"`) or a path. Empty means the desktop's text editor. A terminal program (`vim`) cannot be opened. |

## `[tui]`

| Key | Type | Default | Description |
|---|---|---|---|
| `preview` | string | `"toggle"` | How the terminal composer previews the message: `toggle` (one key swaps) or `split`. |
| `mouse` | boolean | `true` | Whether the terminal frontend takes the mouse. `false` leaves the terminal's own text selection; every key still works. |
| `colors` | table | `{}` | Terminal colours by role: `text`, `dim`, `accent`, `selection`, `focus`, `unread`, `flagged`, `link`, `quote`, `code`, `error`, `warning`, `success`. A value is a colour name, a palette number or `#rrggbb`. `NO_COLOR` overrides every one. |

## `[logging]`

| Key | Type | Default | Description |
|---|---|---|---|
| `level` | string | `"info"` | How much to say, when `filter` does not say something more specific: `off`, `error`, `warn`, `info`, `debug` or `trace`. |
| `filter` | string | `""` | A per-target override in `EnvFilter` syntax, e.g. `"postio_sync=debug,io_imap=trace"`. Empty means "just use `level`". |
| `timestamps` | boolean | `true` | Prefix each log line with the time it was emitted. |

## `[focus]`

| Key | Type | Default | Description |
|---|---|---|---|
| `filtering` | boolean | `true` | Focus files spam and automated updates away as they arrive. `false` stops filing new mail; what is filtered stays. |
| `reading` | string | `"dialog"` | Where Enter opens a message in Focus: `dialog`, over the list, or `pane`, beside it. A window under 980 px uses the dialog. F8 switches it. |
| `after_unsubscribe` | string | `"archive"` | What the notice after you unsubscribe (M) offers for the list's mail: `archive` or `delete`. |

Focus's settings: what it files away, what it holds into digests, and the model and vault it may use. The desktop app and the terminal read them; the macOS app reads none. The contract they are built to is [`specs/007-postio-focus/contracts/config.md`](../specs/007-postio-focus/contracts/config.md).

Focus writes to this file itself, as the settings window does, and keeps what it does not own as written. A running app picks up a change as it would an edit in `$EDITOR`.

Every table below, filled in:

```toml
[focus]
filtering = true
reading = "dialog"

[focus.filter]
never = ["ada@example.com", "@example.org"]
stop_markers = [{ sender = "grace@example.net", kind = "question" }]

[[focus.digests]]
name = "Newsletters"
match = ["from:news@example.org", "from:digest@example.net"]
cadence = "weekly"
day = "saturday"
at = "09:00"

[focus.model]
endpoint = "http://127.0.0.1:11434/v1"
model = "a-small-model"
needs_action = true
digest_summary = true
like_this = true
commands_from_words = true
attachment_summary = true
reply_suggestion = true
rewrite = true
short_replies = true
text_recognition = false
rules_from_words = true
event_from_prose = true
contact_from_signature = true
follow_ups = false
scam_warnings = false
gist = false
transcription = false

[focus.vault]
path = "~/Notes"
tasks_note = "Tasks.md"
projects = "Projects"
```

## `[focus.filter]`

| Key | Type | Default | Description |
|---|---|---|---|
| `never` | array of strings | `[]` | Senders never filed away. An entry is an address (`ada@example.com`) or a whole domain (`@example.com`). |
| `stop_markers` | array of tables | `[]` | Marker kinds stopped per sender, each `{ sender, kind }` with `kind` `question` or `todo`. Written after three dismissals; undo removes it. |

Validation reports an entry that is not an address or a whole domain, or a stopped marker with no sender or an unknown kind. It names the entry by position, never content, and ignores it.

## `[[focus.digests]]`

| Key | Type | Default | Description |
|---|---|---|---|
| `name` | string | `none (required)` | What the digest row and the rules list call it. Unique among the rules. |
| `match` | array of strings | `none (required)` | Queries in the one search language; any match holds the message. |
| `cadence` | string | `none (required)` | `daily`, `weekly` or `monthly`. |
| `day` | string or integer | `unset` | A weekday for a weekly rule, 1 to 28 for a monthly one, absent for a daily one. |
| `at` | string | `none (required)` | The local time it comes due, as `HH:MM`. |

One table per rule, matched in file order; the first match holds the message. Mail with an invitation, a question or a to-do in it is never held, and neither is a thread you have written in.

**When a rule comes due.** The next delivery is the first time the cadence, day and `at` name after the previous delivery, or after the rule was made, in the local time zone. Days are calendar days, so a weekly digest keeps its time across clock changes. A skipped time is pushed forward by the gap; a repeated one comes due once. Monthly days stop at 28, so every month has one. A delivery due while Focus was closed is made once when it opens; one with nothing held is not made.

A rule that does not validate is not applied; the others still are. Validation reports a missing or repeated name, a missing, empty or unreadable query, an unknown cadence, a day that does not fit it, and a bad time.

## `[focus.model]`

| Key | Type | Default | Description |
|---|---|---|---|
| `endpoint` | string | `none (required)` | Where the model runs, on this computer: `http://127.0.0.1:<port>/v1` (or `[::1]`, `localhost`), `unix:<socket path>` or `system`. Anything else is refused. |
| `model` | string | `none (required)` | The model's name, as the runtime serves it; none for `system`. |
| `needs_action` | boolean | `true` | Mark questions and to-dos. |
| `digest_summary` | boolean | `true` | Summarise each digest, citing its mail. |
| `like_this` | boolean | `true` | Digest mail like this. |
| `thread_summary` | boolean | `true` | Summarise thread. |
| `query_suggestion` | boolean | `true` | Suggested queries. |
| `ask_mail` | boolean | `true` | Ask your mail. |
| `catch_up` | boolean | `true` | Catch me up. |
| `commands_from_words` | boolean | `true` | Command from a sentence. |
| `accounts` | table | `none` | Per-address, off only. |
| `today_why` | boolean | `true` | Say why a row waits. |
| `today_order` | boolean | `false` | Order Needs you. |
| `orders` | boolean | `false` | Read orders' arrival. |
| `reply_suggestion` | boolean | `true` | Suggest a reply. |
| `rewrite` | boolean | `true` | Rewrite a draft. |
| `short_replies` | boolean | `true` | Short answers. |
| `semantic_search` | boolean | `false` | Also find mail by meaning. Off deletes the embeddings. |
| `image_description` | boolean | `true` | Describe image attachments. |
| `vision` | boolean | `false` | The model takes images. |
| `attachment_summary` | boolean | `true` | Summarise an attachment with page references. |
| `embedding_model` | string | `none` | The runtime's embedding model. |
| `text_recognition` | boolean | `false` | Read the words in images and scanned PDFs, for search. |
| `rules_from_words` | boolean | `true` | Filter rules from a sentence. |
| `event_from_prose` | boolean | `true` | Event from prose. |
| `contact_from_signature` | boolean | `true` | Contact from a signature. |
| `transcription` | boolean | `false` | Hear voice messages and audio attachments, for search. |
| `filing` | boolean | `false` | File new mail no rule decides; unsure mail stays put. |
| `follow_ups` | boolean | `false` | Bring back a sent question nobody answered. |
| `scam_warnings` | boolean | `false` | Warn when a stranger asks for a password or payment. |
| `gist` | boolean | `false` | A one-line gist under a long message's subject. |
| `compose_subject` | boolean | `true` | Suggest subjects. |
| `compose_checks` | boolean | `true` | Flag missing attachments, unanswered questions. |

**Absent means off.** Without this section nothing connects to a model: the built-in detector marks questions and to-dos. It uses the model you run, through the OpenAI-compatible `/chat/completions`, or with `system` Apple Intelligence in the Mac app.

## `[focus.vault]`

| Key | Type | Default | Description |
|---|---|---|---|
| `path` | string | `none (required)` | The Obsidian vault's folder, written from `/` or `~/`. |
| `tasks_note` | string | `"Tasks.md"` | Where a task goes when no project is chosen, inside the vault. |
| `projects` | string | `unset` | A folder of project notes, relative to the vault and inside it, besides the notes whose frontmatter says `type: project`. |

Where messages become tasks or notes. A task is one Obsidian Tasks line whose link opens the message in Focus, as `postio://message/<id>`. A vault that is not a folder here, or a note named outside it, is reported.

## `[signatures]`

| Key | Type | Default | Description |
|---|---|---|---|
| `gnupg_keyring` | bool | `false` | Check signatures with your GnuPG keyring's public keys, read-only. Postio never runs `gpg`. |

## `[keys]`

A command's keys, replacing its default; `[]` is none. The
[keyboard reference](keybindings.md) lists every id and default.

```toml
[keys]
archive = ["w"]
prev_message = ["k", "p"]
command_palette = ["mod+p"]
```

`mod` is the primary accelerator -- Control on Linux, Command on macOS --
so one file means the same thing on both. Write `ctrl` when you mean the
Control key specifically; it stays literal everywhere.

## `[accounts.<id>]`

One table per account, keyed by a short id you choose. Servers,
security and the login name -- never a password, which lives in the
OS keyring and never touches this file.

```toml
[accounts.personal]
email = "ada@example.com"
display_name = "Personal"
default = true

[accounts.personal.imap]
host = "imap.example.com"
port = 993
security = "implicit-tls"

[accounts.personal.smtp]
host = "smtp.example.com"
port = 465
security = "implicit-tls"
```

## `[saved_searches.<id>]`

A named, pinned search -- one table per saved search, keyed the same
way accounts are.

```toml
[saved_searches.atlas-budget]
query = "atlas budget from:ada@example.com after:90d"
name = "Atlas budget from Ada"
pinned = true   # listed among saved searches; the first four take ⌥1-⌥4
order = 4       # where it sits among the pinned ones
notify = true   # a quiet badge with the matches new since you last looked
```

`notify` is off unless said: the badge is a count on the saved search in
the search dropdown, never a banner or a notification. A date that keeps
rolling is written relative (`after:90d`, the last 90 days) and one that
stays put as a day (`after:2026-07-01`); both are the one query language.

## `[mcp.accounts."<address>"]`

What an AI agent may read through `postio-mcp`, Postio's MCP server
([agents and MCP](mcp.md)). **Nothing is shared until a table here
names an account**, keyed by its address, and the folders in it.

```toml
[mcp.accounts."ada@example.com"]
mailboxes = ["INBOX", "Receipts"]   # folder paths; "*" shares every folder
```

An account without a table, or whose table names no folder, is
invisible to every tool, including the one that lists accounts. The
server reads this section again on every call, so removing a line
takes effect on the agent's next call.

`actions` lets the agent organize the shared mail as well as read it:
any of `"archive"`, `"move"`, `"label"` and `"folders"`. Without
it, the agent can read and write drafts, and nothing more. Moves and
new folders stay among shared folders, away from the Trash and Junk.

```toml
[mcp.accounts."ada@example.com"]
mailboxes = ["*"]
actions = ["archive", "move", "label", "folders"]
```

## `[mailboxes]`

Maps a role Postio already knows (`archive`, `sent`, `trash`, ...) to
the exact folder path your server uses for it, when autodetection
guesses wrong. Keyed by role, valued by path -- the way `[keys]` is
keyed by the thing you mean and valued by its spelling.

```toml
[mailboxes]
archive = "Archive/2024"
```

**This table applies to every account.** That is the right default for
the ordinary installation, which has one account, and the wrong one the
moment two accounts disagree about where their sent mail lives -- a fix
for iCloud that breaks Gmail on the same machine. So it is the
*default*, not the answer: **each account can map a role itself, in
Settings -> Accounts, and its own choice wins** (ADR 0035).

The full precedence, per account and per role:

1. the account's own map, chosen in Settings -> Accounts
2. this `[mailboxes]` table
3. the server's `SPECIAL-USE` attribute
4. a guess from the folder's name

Two consequences worth knowing:

- **A choice made in settings takes effect on the next sync pass**,
because discovery reads the store's map every time. Editing this file
needs a restart, because the file is read once at startup.
- **A mapping that names a folder the account no longer has is shown as
dangling in Settings -> Accounts** rather than silently ignored. A
role quietly falling back to a guess is how mail ends up filed
somewhere the user did not choose and cannot see they did not
choose.

Nothing here moves mail. Re-pointing a role changes which folder wears
the label from that moment on; the messages already in the old folder
stay where they are.

**Every account ends up with a folder for all six roles.** When one
resolves to nothing after all four tiers, Postio creates it on the
server -- once, never for the Inbox, and named after the role. A
server that refuses is not asked again: the role is shown as unmapped
in Settings -> Accounts with the server's own words beside it, which
is usually a permission and usually something you can fix.
