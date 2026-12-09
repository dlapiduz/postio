use std::fmt::Write as _;
use std::path::PathBuf;

use postio_config::Config;

fn document_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/config.md")
        .canonicalize()
        .unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/config.md"))
}

struct Entry {
    path: &'static str,
    kind: &'static str,
    default: &'static str,
    description: &'static str,
}

const ENTRIES: &[Entry] = &[
    Entry {
        path: "ui.density",
        kind: "string",
        default: "\"airy\"",
        description: "Message-list row height: `airy`, `comfortable` or `compact`.",
    },
    Entry {
        path: "ui.theme",
        kind: "string",
        default: "\"system\"",
        description: "Light/dark preference: `system` (follows the desktop), `light` or `dark`.",
    },
    Entry {
        path: "ui.show_hover_actions",
        kind: "boolean",
        default: "true",
        description: "Show per-row actions when the pointer rests over a row.",
    },
    Entry {
        path: "ui.sender_avatars",
        kind: "boolean",
        default: "true",
        description: "Show each row's sender-initials chip.",
    },
    Entry {
        path: "reader.zoom",
        kind: "integer",
        default: "100",
        description: "Message size in percent, from 50 to 300; another value loads as the nearest step.",
    },
    Entry {
        path: "sync.check_for_mail",
        kind: "string",
        default: "\"idle\"",
        description: "How Postio learns of new mail: `idle` (push on INBOX), `poll` (every \
                       `poll_interval_secs`) or `manual`.",
    },
    Entry {
        path: "sync.poll_interval_secs",
        kind: "integer",
        default: "300",
        description: "Polling interval for folders without `IDLE`, in seconds.",
    },
    Entry {
        path: "sync.max_connections",
        kind: "integer",
        default: "5",
        description: "Maximum simultaneous IMAP connections per account.",
    },
    Entry {
        path: "sync.sync_on_startup",
        kind: "boolean",
        default: "true",
        description: "Start a sync as soon as the app opens.",
    },
    Entry {
        path: "sync.body_fetch",
        kind: "string",
        default: "\"lazy\"",
        description: "When message bodies are downloaded: `lazy` (headers first, bodies backfilled) or `eager`.",
    },
    Entry {
        path: "sync.attachment_fetch",
        kind: "string",
        default: "\"on_open\"",
        description: "When an attachment's bytes are downloaded: `on_open`, `eager`, or `never`.",
    },
    Entry {
        path: "sync.max_inline_bytes",
        kind: "integer",
        default: "262144",
        description: "The largest inline part fetched with the text, so `cid:` images read offline; `0` turns this off.",
    },
    Entry {
        path: "sync.initial_sync_messages",
        kind: "integer or string",
        default: "5000",
        description: "How many messages the first sync reaches back for, newest first, or `\"all\"` for everything the server has.",
    },
    Entry {
        path: "sync.notify",
        kind: "boolean",
        default: "true",
        description: "Master switch for desktop notifications on new mail.",
    },
    Entry {
        path: "sync.notify_roles",
        kind: "array of strings",
        default: "[\"inbox\"]",
        description: "Which mailbox roles produce a notification when mail arrives in them.",
    },
    Entry {
        path: "sync.badge",
        kind: "boolean",
        default: "true",
        description: "Show the unread inbox thread count on the app's icon (the Dock, on \
                       the Mac); nothing at zero.",
    },
    Entry {
        path: "sync.empty_junk_after_days",
        kind: "integer",
        default: "0 (never)",
        description: "Delete Junk older than this many days, here and on the server. Flagged mail stays. 0 keeps all.",
    },
    Entry {
        path: "sync.empty_trash_after_days",
        kind: "integer",
        default: "0 (never)",
        description: "Delete Trash older than this many days, here and on the server. Flagged mail stays. 0 keeps all.",
    },
    Entry {
        path: "storage.max_bytes",
        kind: "integer",
        default: "unset (no limit)",
        description: "Ceiling on the local blob store, in bytes; omit for no limit. The store \
                       is a cache: it evicts only what is refetchable.",
    },
    Entry {
        path: "compose.signature_on_reply",
        kind: "string",
        default: "\"above_quote\"",
        description: "Where the signature goes on a reply: `above_quote` or `below_quote`.",
    },
    Entry {
        path: "compose.signature_on_forward",
        kind: "string",
        default: "\"above_quote\"",
        description: "Where the signature goes on a forward.",
    },
    Entry {
        path: "compose.editor",
        kind: "string",
        default: "\"\"",
        description: "The editor a draft is handed to: an application name (`\"BBEdit\"`), \
                      a bundle identifier (`\"com.apple.TextEdit\"`) or a path. Empty means \
                      the desktop's text editor. A terminal program (`vim`) cannot be opened.",
    },
    Entry {
        path: "tui.preview",
        kind: "string",
        default: "\"toggle\"",
        description: "How the terminal composer previews the message: `toggle` (one key \
                       swaps) or `split`.",
    },
    Entry {
        path: "tui.mouse",
        kind: "boolean",
        default: "true",
        description: "Whether the terminal frontend takes the mouse. `false` leaves the \
                       terminal's own text selection; every key still works.",
    },
    Entry {
        path: "tui.colors",
        kind: "table",
        default: "{}",
        description: "Terminal colours by role: `text`, `dim`, \
                       `accent`, `selection`, `focus`, `unread`, `flagged`, `link`, `quote`, \
                       `code`, `error`, `warning`, `success`. A value is a colour name, a \
                       palette number or `#rrggbb`. `NO_COLOR` overrides every one.",
    },
    Entry {
        path: "logging.level",
        kind: "string",
        default: "\"info\"",
        description: "How much to say, when `filter` does not say something more specific: \
                       `off`, `error`, `warn`, `info`, `debug` or `trace`.",
    },
    Entry {
        path: "logging.filter",
        kind: "string",
        default: "\"\"",
        description: "A per-target override in `EnvFilter` syntax, e.g. \
                       `\"postio_sync=debug,io_imap=trace\"`. Empty means \"just use `level`\".",
    },
    Entry {
        path: "logging.timestamps",
        kind: "boolean",
        default: "true",
        description: "Prefix each log line with the time it was emitted.",
    },
    Entry {
        path: "focus.filtering",
        kind: "boolean",
        default: "true",
        description: "Focus files spam and automated updates away as they arrive. `false` \
                       stops filing new mail; what is filtered stays.",
    },
    Entry {
        path: "focus.reading",
        kind: "string",
        default: "\"dialog\"",
        description: "Where Enter opens a message in Focus: `dialog`, over the list, or \
                       `pane`, beside it. A window under 980 px uses the dialog. F8 \
                       switches it.",
    },
    Entry {
        path: "focus.after_unsubscribe",
        kind: "string",
        default: "\"archive\"",
        description: "What the notice after you unsubscribe (M) offers for the list's mail: \
                       `archive` or `delete`.",
    },
    Entry {
        path: "focus.filter.never",
        kind: "array of strings",
        default: "[]",
        description: "Senders never filed away. \
                       An entry is an address (`ada@example.com`) or a whole domain \
                       (`@example.com`).",
    },
    Entry {
        path: "focus.filter.stop_markers",
        kind: "array of tables",
        default: "[]",
        description: "Marker kinds stopped per sender, each `{ sender, kind }` with `kind` \
                       `question` or `todo`. Written after three dismissals; undo removes it.",
    },
    Entry {
        path: "focus.digests.name",
        kind: "string",
        default: "none (required)",
        description: "What the digest row and the rules list call it. Unique among the rules.",
    },
    Entry {
        path: "focus.digests.match",
        kind: "array of strings",
        default: "none (required)",
        description: "Queries in the one search language; any match holds the message.",
    },
    Entry {
        path: "focus.digests.cadence",
        kind: "string",
        default: "none (required)",
        description: "`daily`, `weekly` or `monthly`.",
    },
    Entry {
        path: "focus.digests.day",
        kind: "string or integer",
        default: "unset",
        description: "A weekday for a weekly rule, 1 to 28 for a monthly one, absent for a \
                       daily one.",
    },
    Entry {
        path: "focus.digests.at",
        kind: "string",
        default: "none (required)",
        description: "The local time it comes due, as `HH:MM`.",
    },
    Entry {
        path: "focus.model.endpoint",
        kind: "string",
        default: "none (required)",
        description: "Where the model runs, on this computer: `http://127.0.0.1:<port>/v1` \
                       (or `[::1]`, `localhost`), `unix:<socket path>` or `system`. Anything \
                       else is refused.",
    },
    Entry {
        path: "focus.model.model",
        kind: "string",
        default: "none (required)",
        description: "The model's name, as the runtime serves it; none for `system`.",
    },
    Entry {
        path: "focus.model.needs_action",
        kind: "boolean",
        default: "true",
        description: "Mark questions and to-dos.",
    },
    Entry {
        path: "focus.model.digest_summary",
        kind: "boolean",
        default: "true",
        description: "Summarise each digest, citing its mail.",
    },
    Entry {
        path: "focus.model.like_this",
        kind: "boolean",
        default: "true",
        description: "Digest mail like this.",
    },
    Entry {
        path: "focus.model.thread_summary",
        kind: "boolean",
        default: "true",
        description: "Summarise thread.",
    },
    Entry {
        path: "focus.model.query_suggestion",
        kind: "boolean",
        default: "true",
        description: "Suggested queries.",
    },
    Entry {
        path: "focus.model.ask_mail",
        kind: "boolean",
        default: "true",
        description: "Ask your mail.",
    },
    Entry {
        path: "focus.model.catch_up",
        kind: "boolean",
        default: "true",
        description: "Catch me up.",
    },
    Entry {
        path: "focus.model.commands_from_words",
        kind: "boolean",
        default: "true",
        description: "Command from a sentence.",
    },
    Entry {
        path: "focus.model.accounts",
        kind: "table",
        default: "none",
        description: "Per-address, off only.",
    },
    Entry {
        path: "focus.model.today_why",
        kind: "boolean",
        default: "true",
        description: "Say why a row waits.",
    },
    Entry {
        path: "focus.model.today_order",
        kind: "boolean",
        default: "false",
        description: "Order Needs you.",
    },
    Entry {
        path: "focus.model.orders",
        kind: "boolean",
        default: "false",
        description: "Read orders' arrival.",
    },
    Entry {
        path: "focus.model.reply_suggestion",
        kind: "boolean",
        default: "true",
        description: "Suggest a reply.",
    },
    Entry {
        path: "focus.model.rewrite",
        kind: "boolean",
        default: "true",
        description: "Rewrite a draft.",
    },
    Entry {
        path: "focus.model.short_replies",
        kind: "boolean",
        default: "true",
        description: "Short answers.",
    },
    Entry {
        path: "focus.model.semantic_search",
        kind: "boolean",
        default: "false",
        description: "Also find mail by meaning. Off deletes the embeddings.",
    },
    Entry {
        path: "focus.model.image_description",
        kind: "boolean",
        default: "true",
        description: "Describe image attachments.",
    },
    Entry {
        path: "focus.model.vision",
        kind: "boolean",
        default: "false",
        description: "The model takes images.",
    },
    Entry {
        path: "focus.model.attachment_summary",
        kind: "boolean",
        default: "true",
        description: "Summarise an attachment with page references.",
    },
    Entry {
        path: "focus.model.embedding_model",
        kind: "string",
        default: "none",
        description: "The runtime's embedding model.",
    },
    Entry {
        path: "focus.model.text_recognition",
        kind: "boolean",
        default: "false",
        description: "Read the words in images and scanned PDFs, for search.",
    },
    Entry {
        path: "focus.model.rules_from_words",
        kind: "boolean",
        default: "true",
        description: "Filter rules from a sentence.",
    },
    Entry {
        path: "focus.model.event_from_prose",
        kind: "boolean",
        default: "true",
        description: "Event from prose.",
    },
    Entry {
        path: "focus.model.contact_from_signature",
        kind: "boolean",
        default: "true",
        description: "Contact from a signature.",
    },
    Entry {
        path: "focus.model.transcription",
        kind: "boolean",
        default: "false",
        description: "Hear voice messages and audio attachments, for search.",
    },
    Entry {
        path: "focus.model.filing",
        kind: "boolean",
        default: "false",
        description: "File new mail no rule decides; unsure mail stays put.",
    },
    Entry {
        path: "focus.model.follow_ups",
        kind: "boolean",
        default: "false",
        description: "Bring back a sent question nobody answered.",
    },
    Entry {
        path: "focus.model.scam_warnings",
        kind: "boolean",
        default: "false",
        description: "Warn when a stranger asks for a password or payment.",
    },
    Entry {
        path: "focus.model.gist",
        kind: "boolean",
        default: "false",
        description: "A one-line gist under a long message's subject.",
    },
    Entry {
        path: "focus.model.compose_subject",
        kind: "boolean",
        default: "true",
        description: "Suggest subjects.",
    },
    Entry {
        path: "focus.model.compose_checks",
        kind: "boolean",
        default: "true",
        description: "Flag missing attachments, unanswered questions.",
    },
    Entry {
        path: "focus.vault.path",
        kind: "string",
        default: "none (required)",
        description: "The Obsidian vault's folder, written from `/` or `~/`.",
    },
    Entry {
        path: "focus.vault.tasks_note",
        kind: "string",
        default: "\"Tasks.md\"",
        description: "Where a task goes when no project is chosen, inside the vault.",
    },
    Entry {
        path: "focus.vault.projects",
        kind: "string",
        default: "unset",
        description: "A folder of project notes, relative to the vault and inside it, besides \
                       the notes whose frontmatter says `type: project`.",
    },
    Entry {
        path: "signatures.gnupg_keyring",
        kind: "bool",
        default: "false",
        description: "Check signatures with your GnuPG keyring's public keys, read-only. \
                       Postio never runs `gpg`.",
    },
];

struct Nested {
    path: &'static str,
    array: bool,
}

const NESTED: &[Nested] = &[
    Nested {
        path: "focus.filter",
        array: false,
    },
    Nested {
        path: "focus.digests",
        array: true,
    },
    Nested {
        path: "focus.model",
        array: false,
    },
    Nested {
        path: "focus.vault",
        array: false,
    },
];

const FOCUS_EXAMPLE: &str = "\
[focus]
filtering = true
reading = \"dialog\"

[focus.filter]
never = [\"ada@example.com\", \"@example.org\"]
stop_markers = [{ sender = \"grace@example.net\", kind = \"question\" }]

[[focus.digests]]
name = \"Newsletters\"
match = [\"from:news@example.org\", \"from:digest@example.net\"]
cadence = \"weekly\"
day = \"saturday\"
at = \"09:00\"

[focus.model]
endpoint = \"http://127.0.0.1:11434/v1\"
model = \"a-small-model\"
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
path = \"~/Notes\"
tasks_note = \"Tasks.md\"
projects = \"Projects\"
";

const PROSE: &[(&str, &str)] = &[
    (
        "ui",
        "The macOS app's appearance. The desktop app and the terminal read none \
         of these: they follow the system's light and dark, and draw rows at \
         fixed heights.\n",
    ),
    (
        "focus",
        "Focus's settings: what it files away, what it holds into digests, \
         and the model and vault it may use. The desktop app and the terminal \
         read them; the macOS app reads none. The contract they are built to \
         is \
         [`specs/007-postio-focus/contracts/config.md`](../specs/007-postio-focus/contracts/config.md).\n\
         \n\
         Focus writes to this file itself, as the settings window does, and \
         keeps what it does not own as written. A running app picks up a change \
         as it would an edit in `$EDITOR`.\n\
         \n\
         Every table below, filled in:\n\
         \n\
         ```toml\n",
    ),
    (
        "focus.filter",
        "Validation reports an entry that is not an address or a whole domain, \
         or a stopped marker with no sender or an unknown kind. It names the \
         entry by position, never content, and ignores it.\n",
    ),
    (
        "focus.digests",
        "One table per rule, matched in file order; the first match holds \
         the message. Mail \
         with an invitation, a question or a to-do in it is never held, and \
         neither is a thread you have written in.\n\
         \n\
         **When a rule comes due.** The next delivery is the first time the \
         cadence, day and `at` name after the previous delivery, or after the \
         rule was made, in the local time zone. Days are calendar \
         days, so a weekly digest keeps its time across clock changes. A \
         skipped time is pushed forward by the gap; a repeated one comes due \
         once. Monthly days stop at 28, so every month has one. A delivery \
         due while Focus was closed is made once when it opens; one with \
         nothing held is not made.\n\
         \n\
         A rule that does not validate is not applied; the others still are. \
         Validation reports a missing or repeated name, a missing, empty or \
         unreadable query, an unknown cadence, a day that does not fit it, and \
         a bad time.\n",
    ),
    (
        "focus.model",
        "**Absent means off.** Without this section nothing connects to a \
         model: the built-in detector marks questions and to-dos. It uses the model you \
         run, through the OpenAI-compatible `/chat/completions`, or with \
         `system` Apple Intelligence in the Mac app.\n",
    ),
    (
        "focus.vault",
        "Where messages become tasks or notes. A task is one \
         Obsidian Tasks line whose link opens the message in Focus, as \
         `postio://message/<id>`. A vault that is not a folder here, or a \
         note named outside it, is reported.\n",
    ),
];

/// `storage.max_bytes` is `None` by default and absent from the TOML; give it a value so its path
/// exists to compare against.
fn reference_config() -> Config {
    let mut config = Config::default();
    config.storage.max_bytes = Some(0);
    config.focus = Config::from_toml_str(FOCUS_EXAMPLE)
        .expect("the `[focus]` example parses")
        .focus;
    config
}

fn schema_paths() -> Vec<String> {
    let text = toml::to_string(&reference_config()).expect("Config always serialises");
    let value: toml::Value = toml::from_str(&text).expect("what was just serialised, parses");
    let toml::Value::Table(sections) = value else {
        panic!("a config document is always a table at the top level");
    };
    let mut paths = Vec::new();
    for (section, contents) in sections {
        if let toml::Value::Table(fields) = contents {
            collect(&section, &fields, &mut paths);
        }
    }
    paths.sort();
    paths.dedup();
    paths
}

fn collect(prefix: &str, fields: &toml::Table, paths: &mut Vec<String>) {
    for (key, value) in fields {
        let path = format!("{prefix}.{key}");
        let nested = NESTED.iter().any(|nested| nested.path == path);
        match value {
            toml::Value::Table(inner) if nested => collect(&path, inner, paths),
            toml::Value::Array(entries) if nested => {
                for entry in entries {
                    if let toml::Value::Table(inner) = entry {
                        collect(&path, inner, paths);
                    }
                }
            }
            _ => paths.push(path),
        }
    }
}

fn heading(section: &str) -> String {
    if NESTED
        .iter()
        .any(|nested| nested.path == section && nested.array)
    {
        format!("[[{section}]]")
    } else {
        format!("[{section}]")
    }
}

fn prose(section: &str, out: &mut String) {
    let Some((_, text)) = PROSE.iter().find(|(name, _)| *name == section) else {
        return;
    };
    out.push('\n');
    out.push_str(text);
    if section == "focus" {
        out.push_str(FOCUS_EXAMPLE);
        out.push_str("```\n");
    }
}

fn render() -> String {
    let mut out = String::new();
    out.push_str(
        "# Configuration reference\n\
         \n\
         <!-- Generated from `postio-config`'s schema by\n\
         `crates/postio-config/tests/config_suite/config_doc.rs`. Do not edit by hand:\n\
         change the schema and run `POSTIO_UPDATE_DOCS=1 cargo test -p postio-config`. -->\n\
         \n\
         `~/.config/postio/config.toml` is the settings -- there is no separate\n\
         store. A missing or empty file is not an error: every key below has a\n\
         working default, and Postio writes a starter file on first run so\n\
         there is something to find and edit rather than a blank buffer. The\n\
         file is watched and re-parsed live; a key this build does not\n\
         recognise survives a round trip untouched, in case a newer Postio\n\
         wrote it.\n\
         \n",
    );

    let mut section = "";
    for entry in ENTRIES {
        let (this_section, key) = entry.path.rsplit_once('.').expect("path has a section");
        if this_section != section {
            if !section.is_empty() {
                prose(section, &mut out);
                out.push('\n');
            }
            section = this_section;
            let _ = writeln!(out, "## `{}`\n", heading(section));
            let _ = writeln!(out, "| Key | Type | Default | Description |");
            let _ = writeln!(out, "|---|---|---|---|");
        }
        let _ = writeln!(
            out,
            "| `{key}` | {} | `{}` | {} |",
            entry.kind, entry.default, entry.description
        );
    }
    prose(section, &mut out);
    out.push('\n');

    out.push_str(
        "## `[keys]`\n\
         \n\
         A command's keys, replacing its default; `[]` is none. The\n\
         [keyboard reference](keybindings.md) lists every id and default.\n\
         \n\
         ```toml\n\
         [keys]\n\
         archive = [\"w\"]\n\
         prev_message = [\"k\", \"p\"]\n\
         command_palette = [\"mod+p\"]\n\
         ```\n\
         \n\
         `mod` is the primary accelerator -- Control on Linux, Command on macOS --\n\
         so one file means the same thing on both. Write `ctrl` when you mean the\n\
         Control key specifically; it stays literal everywhere.\n\
         \n\
         ## `[accounts.<id>]`\n\
         \n\
         One table per account, keyed by a short id you choose. Servers,\n\
         security and the login name -- never a password, which lives in the\n\
         OS keyring and never touches this file.\n\
         \n\
         ```toml\n\
         [accounts.personal]\n\
         email = \"ada@example.com\"\n\
         display_name = \"Personal\"\n\
         default = true\n\
         \n\
         [accounts.personal.imap]\n\
         host = \"imap.example.com\"\n\
         port = 993\n\
         security = \"implicit-tls\"\n\
         \n\
         [accounts.personal.smtp]\n\
         host = \"smtp.example.com\"\n\
         port = 465\n\
         security = \"implicit-tls\"\n\
         ```\n\
         \n\
         ## `[saved_searches.<id>]`\n\
         \n\
         A named, pinned search -- one table per saved search, keyed the same\n\
         way accounts are.\n\
         \n\
         ```toml\n\
         [saved_searches.atlas-budget]\n\
         query = \"atlas budget from:ada@example.com after:90d\"\n\
         name = \"Atlas budget from Ada\"\n\
         pinned = true   # listed among saved searches; the first four take ⌥1-⌥4\n\
         order = 4       # where it sits among the pinned ones\n\
         notify = true   # a quiet badge with the matches new since you last looked\n\
         ```\n\
         \n\
         `notify` is off unless said: the badge is a count on the saved search in\n\
         the search dropdown, never a banner or a notification. A date that keeps\n\
         rolling is written relative (`after:90d`, the last 90 days) and one that\n\
         stays put as a day (`after:2026-07-01`); both are the one query language.\n\
         \n\
         ## `[mcp.accounts.\"<address>\"]`\n\
         \n\
         What an AI agent may read through `postio-mcp`, Postio's MCP server\n\
         ([agents and MCP](mcp.md)). **Nothing is shared until a table here\n\
         names an account**, keyed by its address, and the folders in it.\n\
         \n\
         ```toml\n\
         [mcp.accounts.\"ada@example.com\"]\n\
         mailboxes = [\"INBOX\", \"Receipts\"]   # folder paths; \"*\" shares every folder\n\
         ```\n\
         \n\
         An account without a table, or whose table names no folder, is\n\
         invisible to every tool, including the one that lists accounts. The\n\
         server reads this section again on every call, so removing a line\n\
         takes effect on the agent's next call.\n\
         \n\
         `actions` lets the agent organize the shared mail as well as read it:\n\
         any of `\"archive\"`, `\"move\"`, `\"label\"` and `\"folders\"`. Without\n\
         it, the agent can read and write drafts, and nothing more. Moves and\n\
         new folders stay among shared folders, away from the Trash and Junk.\n\
         \n\
         ```toml\n\
         [mcp.accounts.\"ada@example.com\"]\n\
         mailboxes = [\"*\"]\n\
         actions = [\"archive\", \"move\", \"label\", \"folders\"]\n\
         ```\n\
         \n\
         ## `[mailboxes]`\n\
         \n\
         Maps a role Postio already knows (`archive`, `sent`, `trash`, ...) to\n\
         the exact folder path your server uses for it, when autodetection\n\
         guesses wrong. Keyed by role, valued by path -- the way `[keys]` is\n\
         keyed by the thing you mean and valued by its spelling.\n\
         \n\
         ```toml\n\
         [mailboxes]\n\
         archive = \"Archive/2024\"\n\
         ```\n\
         \n\
         **This table applies to every account.** That is the right default for\n\
         the ordinary installation, which has one account, and the wrong one the\n\
         moment two accounts disagree about where their sent mail lives -- a fix\n\
         for iCloud that breaks Gmail on the same machine. So it is the\n\
         *default*, not the answer: **each account can map a role itself, in\n\
         Settings -> Accounts, and its own choice wins** (ADR 0035).\n\
         \n\
         The full precedence, per account and per role:\n\
         \n\
         1. the account's own map, chosen in Settings -> Accounts\n\
         2. this `[mailboxes]` table\n\
         3. the server's `SPECIAL-USE` attribute\n\
         4. a guess from the folder's name\n\
         \n\
         Two consequences worth knowing:\n\
         \n\
         - **A choice made in settings takes effect on the next sync pass**,\n\
           because discovery reads the store's map every time. Editing this file\n\
           needs a restart, because the file is read once at startup.\n\
         - **A mapping that names a folder the account no longer has is shown as\n\
           dangling in Settings -> Accounts** rather than silently ignored. A\n\
           role quietly falling back to a guess is how mail ends up filed\n\
           somewhere the user did not choose and cannot see they did not\n\
           choose.\n\
         \n\
         Nothing here moves mail. Re-pointing a role changes which folder wears\n\
         the label from that moment on; the messages already in the old folder\n\
         stay where they are.\n\
         \n\
         **Every account ends up with a folder for all six roles.** When one\n\
         resolves to nothing after all four tiers, Postio creates it on the\n\
         server -- once, never for the Inbox, and named after the role. A\n\
         server that refuses is not asked again: the role is shown as unmapped\n\
         in Settings -> Accounts with the server's own words beside it, which\n\
         is usually a permission and usually something you can fix.\n",
    );

    out
}

#[test]
fn the_config_reference_matches_the_schema() {
    let path = document_path();
    let rendered = render();

    if std::env::var_os("POSTIO_UPDATE_DOCS").is_some() {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create docs/");
        }
        std::fs::write(&path, &rendered).expect("write the config reference");
        return;
    }

    let on_disk = std::fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "{}: {error}\nrun `POSTIO_UPDATE_DOCS=1 cargo test -p postio-config` to generate it",
            path.display()
        )
    });

    assert_eq!(
        on_disk, rendered,
        "docs/config.md is out of date with config_doc.rs's own table; \
         run `POSTIO_UPDATE_DOCS=1 cargo test -p postio-config`"
    );
}

#[test]
fn every_documented_path_is_a_real_key_and_every_real_key_is_documented() {
    let documented: Vec<String> = ENTRIES.iter().map(|entry| entry.path.to_owned()).collect();
    let mut documented_sorted = documented.clone();
    documented_sorted.sort();

    let real = schema_paths();

    for path in &real {
        assert!(
            documented.contains(path),
            "`{path}` is a real config key with no row in config_doc.rs's ENTRIES table"
        );
    }
    for path in &documented {
        assert!(
            real.contains(path),
            "config_doc.rs documents `{path}`, which does not exist in the schema -- \
             a stale row, or a typo"
        );
    }
    assert_eq!(
        documented_sorted, real,
        "ENTRIES and the schema name the same keys, but not exactly this multiset -- \
         check for a duplicated row"
    );
}
