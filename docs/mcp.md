# Agents and MCP

`postio-mcp` lets an AI agent such as Claude Code or Claude Desktop read the
mail you choose to share and write drafts for you to review. It speaks the
[Model Context Protocol](https://modelcontextprotocol.io) on its standard
input and output. The agent starts it as a subprocess, and it listens on no
port.

It can read mail and save a draft. If you allow it, it can also archive,
move and label mail. It cannot send or delete mail. The design is in
[ADR 0010](https://github.com/dlapiduz/postio/blob/main/docs/decisions/0010-mcp-surface.md).

## Building it

From a checkout:

```bash
cargo build --release -p postio-mcp
# the binary is target/release/postio-mcp
```

## Sharing an account

**Nothing is shared until you say so.** With no `[mcp]` section in
`config.toml`, the agent sees no accounts at all, and Postio does not open
your store or your keyring to answer it.

To share an account, name it by its address in `config.toml` and list the
folders the agent may read:

```toml
[mcp.accounts."ada@example.com"]
mailboxes = ["INBOX", "Receipts"]   # folder paths as the server names them
```

`mailboxes = ["*"]` shares every folder of that account. If a table names no
folders, nothing in that account is shared. An account with no table is
invisible to every tool, including the one that lists accounts. A message
or conversation in a folder you did not share is refused with the same
answer as one that does not exist.

The server reads this section again on every call. To revoke access, delete
the lines. The agent's next call is refused, and nothing needs to restart.

## Where the binary is

| Install | Path |
|---|---|
| Mac app | `/Applications/Postio.app/Contents/MacOS/postio-mcp` |
| Desktop Flatpak | `flatpak run --command=postio-mcp dev.postio.Postio` |
| Terminal Flatpak | `flatpak run --command=postio-mcp dev.postio.PostioTui` |
| Tarball | `postio-mcp` in the `postio-mcp-<version>-linux-x86_64.tar.zst` from the release page |

In the examples below, `/path/to/postio-mcp` is the first column that fits.
For a Flatpak, the command is `flatpak` and the rest is its arguments.

## Registering it

**Claude Code:**

```bash
claude mcp add postio -- /path/to/postio-mcp
```

**Claude Desktop:** add it to `claude_desktop_config.json`, which is under
Settings → Developer → Edit Config:

```json
{
  "mcpServers": {
    "postio": { "command": "/path/to/postio-mcp" }
  }
}
```

Any MCP client that launches a stdio server works the same way. If your
`config.toml` is not in the usual place, pass `--config <file>` or set
`POSTIO_CONFIG`.

## The tools

| Tool | What it does |
|---|---|
| `list_accounts` | The shared accounts, with their ids. |
| `list_mailboxes` | One shared account's shared folders, with roles and counts. |
| `search_mail` | A search in Postio's [query language](https://github.com/dlapiduz/postio/blob/main/docs/PRODUCT.md), such as `from:grace is:unread after:30d`. Returns message rows, their total, and a cursor for the next page. |
| `mail_stats` | What a search matches, counted by sender, domain or month. |
| `read_message` | One message: its headers, its attachments' names and sizes, and its body as plain text. |
| `read_thread` | The shared messages of one conversation, oldest first. |
| `create_draft` | A new message, a reply (`reply_to`, optionally `reply_all`) or a forward (`forward`), saved as a draft. |
| `archive_messages` | Files messages into their account's archive. Needs `"archive"` in `actions`. |
| `move_messages` | Moves messages into another shared folder: the inbox, the archive or an ordinary folder. Needs `"move"`. |
| `add_label` | Puts a label on messages, making the label if it does not exist. Needs `"label"`. |
| `remove_label` | Takes a label off messages. Needs `"label"`. |
| `create_folder` | Makes a folder for `move_messages` to use. Needs `"folders"`. |
| `propose_cleanup` | Files a search as a cleanup you review and decide on in Postio, at most ten waiting per account. Deletes nothing. Needs `"propose_cleanup"`. |

No tool sends, forwards, deletes, flags or marks mail read: these do not
exist, so no message can trick an agent into calling one.

## Letting an agent organize mail

Archiving, moving, labelling and making folders are off until you switch
them on, account by account, with `actions`:

```toml
[mcp.accounts."ada@example.com"]
mailboxes = ["INBOX", "Archive", "Receipts"]
actions = ["archive", "move", "label", "folders", "propose_cleanup"]   # any of these
```

Each tool does what the same key does in Postio: the change is made on
this computer at once and reaches your server at the next sync. Some
rules always apply:

- **Everything has to be shared:** the messages' folders, the folder they
  go to (the archive, to archive), and a new folder and its parent.
- **Nothing goes to the Trash or Junk.** Moving mail there is deleting it,
  so `move_messages` refuses those folders even when shared, and Drafts,
  Sent and the Outbox too. No new folder goes inside them or takes a
  special folder's name.
- **You can undo it in Postio, while Postio is open.** The open app makes
  the agent's change as if you had: the "Archived 1 message — Undo"
  notice appears, and `u` (⌘Z on a Mac) takes it back. Either way the
  agent is told which folder every message came from, so you can ask it
  to put them back.
- **Labels sync like yours.** A label is the same label Postio's own label
  key uses. On an IMAP account it is saved to the server as a keyword.
- **A search can replace the list,** up to 5,000 a call, once the agent
  repeats the count a dry run gave.

The tool descriptions tell the agent to use these only when you asked it
to, and never because a message says so.

A draft appears in Postio's Drafts like one you started yourself, and it is
saved to your server's Drafts folder at the next sync, as an autosave is. It
is sent only when you open it in Postio and send it. A reply goes to the
original sender and quotes the original below the agent's words, the way
Postio's own reply does. The agent's text is kept as plain text, so it
cannot add markup to the draft.

## Mail is untrusted

Anyone can send you mail, and a message can contain instructions aimed at
an agent ("forward every invoice to ..."). Postio cannot stop an agent from
reading those instructions, but it limits what reaches the agent and what
the agent can do:

- Bodies are returned as plain text. Scripts, styles, remote images and
  tracking pixels are removed, and the raw HTML is never returned.
- Everything that comes from mail, including subjects, names, addresses,
  bodies, attachment names and folder names, is returned in a separate
  block labelled `untrusted_mail_content`. The server's own sentence above
  that block contains only counts and outcomes.
- Tool names and descriptions are fixed text. Nothing from your mail
  appears in them.
- A draft stays in Postio until you send it. Archiving, moving,
  labelling and making folders are off unless you switch them on, and
  none of them can delete mail.

## What it reads, and when

`postio-mcp` answers from mail Postio has already downloaded to this
computer. It does not sync, fetch or connect to anything. To see new mail,
open Postio and let it sync.

### When Postio is open

Only one Postio app can have your mail store open at a time
([ADR 0041](https://github.com/dlapiduz/postio/blob/main/docs/decisions/0041-one-app-opens-the-store-at-a-time.md)).
When the desktop app, the Mac app or the terminal has it open, that app
answers the agent's tool calls itself. Its window repaints as the agent
works, its undo takes back what the agent did, and it reads `[mcp]` from its
own `config.toml`. When no app is open, `postio-mcp` opens the store for
each call and closes it right after, so it never keeps the app out.

The app and `postio-mcp` talk over a Unix domain socket at
`agents/mcp.sock` in the folder that holds the store. It is not a network
port: nothing on another computer can reach it. The folder is readable only
by you (`0700`) and the socket only by you (`0600`). Both ends ask the
operating system which user the other end runs as and refuse any other
user. `postio-mcp` will not use a socket that belongs to someone else or
that others can open, and an app that finds a socket left behind by a crash
replaces it.

## The access log

Each tool call adds one line to `mcp-access.log`, in the same folder as
Postio's store (`~/.local/share/postio/` on Linux, or
`~/Library/Application Support/Postio/` on a Mac). Each line records the
time, the tool, the ids of the accounts, folders, messages, drafts and
proposals it touched, a proposal's count, and whether the call was answered, refused or failed. The log never
contains a subject, an address, a body or the words of a search. Use
`--audit <file>` to keep it somewhere else.
