# Postio

[![CI](https://github.com/dlapiduz/postio/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/dlapiduz/postio/actions/workflows/ci.yml)
[![Nightly](https://github.com/dlapiduz/postio/actions/workflows/nightly.yml/badge.svg)](https://github.com/dlapiduz/postio/actions/workflows/nightly.yml)
[![Latest release](https://github.com/dlapiduz/postio/actions/workflows/release.yml/badge.svg)](https://github.com/dlapiduz/postio/releases)

<!-- Only GitHub's own badges: a shields.io or Codecov image would tell a
     third party the address of everyone who reads this page, which is the
     thing this README is promising Postio never does (#101, ADR 0011 §5). -->

**A local-first, keyboard-first email client for people who have too much
email.** Read less. Find anything. Act faster.

![The inbox: one dense list, an invitation, questions and to-dos called out
on their rows with the sentence that raised them, a digest, and three rows
selected over the bulk bar](site/assets/img/focus-inbox.png)

Postio keeps a complete, encrypted copy of your mail on your own machine,
with a full-text index built beside it. Opening the app, searching, and
moving around never wait on the network. Every action — archive, flag, move,
delete, snooze, undo — lands on that local copy instantly and reaches the
server in the background. On Linux it is one native GTK4/libadwaita app and a
terminal app with the same design; on macOS it is a native SwiftUI/AppKit
one — **frontends over one Rust engine**, not a toolkit ported. It works
fully offline after its first sync, and never sends anything you did not ask
it to.

**Postio 0.5.0 is an alpha.** It is more complete than the number suggests,
but it is early software: expect rough edges, read the
[status](#whats-in-05-and-what-is-not) section before switching, and keep
your current client around until you trust it.

- **Home page and tour:** <https://dlapiduz.github.io/postio/>
- **User guide:** <https://dlapiduz.github.io/postio/docs/> — installing,
  every key, `config.toml`, how sync works, privacy, FAQ
- **Releases:** <https://github.com/dlapiduz/postio/releases>

## Why Postio

- **One dense inbox, as it arrived.** The desktop app shows one list of mail,
  newest first: sender, subject and first line, verbatim. A message opens
  over the list and `Esc` puts you back on the same row, or, if you prefer,
  it opens beside the list (`F8`). There is no folder sidebar; `g o` and the
  command bar go everywhere else.
- **It does four things to mail, and only those.** It calls out real
  actions — an invitation, a direct question, a to-do — on the row, quoting
  the sentence verbatim. It holds some mail back into digests on a cadence
  you choose. It files spam and automated updates into Filtered, each with
  its reason and one key from restored. And it captures mail into an
  Obsidian vault as a task or a note.
- **It is instant.** The inbox, a thread, a search result: all of it is read
  from the local store, never fetched live. Startup, navigation and search
  are held to real budgets and the *cause* of each budget is counted in the
  test suite, not just timed on one machine.
- **Search is how you move.** One query language works everywhere it
  appears: typed into the command bar, saved as a pinned search, or written
  into `config.toml`. `from:ada has:attach after:2026-01-01` is a
  query you can type, and results appear as you type it.
- **Every action has a key, and it is Gmail's.** `j`/`k` move, `e`
  archives, `r` replies, `#` deletes, `z` (or `Ctrl+Z`) undoes, `/` searches,
  `Ctrl+K` runs any command by name, `?` shows the key map. Every app has
  the same keys, and every binding is rebindable. The mouse works too and is never required.
- **All your accounts, one inbox.** Several IMAP, Gmail or JMAP accounts,
  each synced by its own engine, grouped into one unified inbox at read
  time. Sign in with a password, an app-specific password, or OAuth 2 through
  your browser.
- **Private by design.** Remote images and tracking pixels stay blocked
  until you allow them per sender. Read receipts are never automatic.
  Unsubscribe links fire only when you click them. No telemetry, no crash
  reporting, no update ping. The reader runs no script that arrived in a
  message.
- **Encrypted at rest.** The local store is encrypted and the key lives in
  your OS keyring, so a stray backup or a stolen disk holds ciphertext.
  Credentials go in the keyring too, never in a config file or a log.
- **Built for triage.** Select a run of messages and the bulk bar acts on all
  of them. Snooze, schedule a send, fold quoted text, walk a thread with
  `]`/`[`, archive a whole thread with `A`.

## Install

Postio runs on Linux under Wayland (GTK 4.20 and libadwaita 1.7 or newer;
the maintainer's machine is Fedora 44), and on macOS 14 or newer on Apple
silicon. The Linux build has the three ways in below; the macOS build is
[further down](#macos), and from 0.5.0 it is a download too.

### 1. The Flatpak bundle

Every tagged release publishes prebuilt `.flatpak` bundles on the
[Releases page](https://github.com/dlapiduz/postio/releases): the desktop
app, and the terminal app on its own. Releases are marked pre-release while
Postio is an alpha, so they are not under "Latest"; the links below name the
version.

```bash
curl -LO https://github.com/dlapiduz/postio/releases/download/v0.5.0/postio-0.5.0-linux-x86_64.flatpak
flatpak install --user ./postio-0.5.0-linux-x86_64.flatpak
flatpak run dev.postio.Postio
```

Postio then appears in your app grid like anything else. The bundle names
Flathub as its runtime source, so `flatpak` offers to add Flathub and fetch
the GNOME 51 runtime if you do not have them yet. A later release installs
over this one the same way, and `flatpak uninstall --user dev.postio.Postio`
removes it (your mail stays in `~/.var/app/dev.postio.Postio` until you
delete it).

The terminal app is its own bundle, over the freedesktop runtime:

```bash
curl -LO https://github.com/dlapiduz/postio/releases/download/v0.5.0/postio-tui-0.5.0-linux-x86_64.flatpak
flatpak install --user ./postio-tui-0.5.0-linux-x86_64.flatpak
flatpak run dev.postio.PostioTui
```

A mail client holds your credentials and your mail, so it is worth checking
that a download was built by this project's release workflow from the
tagged commit, and has not changed since. Every release carries a
`SHA256SUMS` file, and every download its own signed build-provenance
attestation and software bill of materials:

```bash
curl -LO https://github.com/dlapiduz/postio/releases/download/v0.5.0/SHA256SUMS
sha256sum --check --ignore-missing SHA256SUMS
gh attestation verify postio-0.5.0-linux-x86_64.flatpak --repo dlapiduz/postio
```

Postio is not on Flathub yet; when it is, this section collapses to one
`flatpak install` line.

### 2. From source

System dependencies on Fedora:

```bash
sudo dnf install gtk4-devel libadwaita-devel \
                 libsecret-devel glib2-devel pkgconf-pkg-config
```

On Ubuntu 26.04 or newer (earlier releases ship a GTK older than Postio's
floor):

```bash
sudo apt install build-essential pkg-config libgtk-4-dev libadwaita-1-dev \
                 libsecret-1-dev \
                 libglib2.0-dev libpango1.0-dev
```

Rust is pinned by [`rust-toolchain.toml`](rust-toolchain.toml); with
[rustup](https://rustup.rs) installed, the right compiler arrives on the
first `cargo` command. Then:

```bash
git clone https://github.com/dlapiduz/postio.git
cd postio
scripts/install-local.sh               # builds --release, installs to ~/.local
scripts/install-local.sh --uninstall   # removes exactly what it installed
```

That puts `postio` on your `$PATH` and Postio in your app grid with its
icon. The script checks the build dependencies first and names every missing
one at once. Prefer to build the Flatpak yourself? The manifest and the
one-time SDK setup are in [`flatpak/README.md`](flatpak/README.md).

### 3. Just try it

```bash
cargo run -p postio-gtk
```

builds and runs Postio from the checkout without installing anything.
`cargo run -p postio-tui` does the same for Postio in a terminal, on the
same mail as the desktop app, one of them open at a time; see
[Postio in a terminal](docs/book/src/terminal.md).

### macOS

![Postio on the Mac: the same inbox, as a native SwiftUI/AppKit window,
with an invitation, questions and to-dos on their rows](site/assets/img/focus-macos.png)

A native SwiftUI/AppKit application over the same engine, through a UniFFI
boundary ([ADR 0019](docs/decisions/0019-macos-frontend.md)), on `main`
since [#1306](https://github.com/dlapiduz/postio/pull/1306). CI builds the
crates under it on both platforms, and builds the Swift package and runs its
tests on a Mac. Thirteen of the
fifteen workspace crates already built and tested on macOS before any porting
began, which is what made this cheap: the two frontends share the store, the
protocols, the search index, the keymap and every presentation decision that
has no toolkit in it.

Every release from 0.5.0 publishes the Mac app as
`postio-X.Y.Z-macos-arm64.zip` on the
[Releases page](https://github.com/dlapiduz/postio/releases), for Apple
silicon Macs on macOS 14 or newer:

```bash
curl -LO https://github.com/dlapiduz/postio/releases/download/v0.5.0/postio-0.5.0-macos-arm64.zip
ditto -x -k postio-0.5.0-macos-arm64.zip /Applications
open /Applications/Postio.app
```

The app is ad-hoc signed, not signed with an Apple Developer ID or
notarized. Fetched with `curl` as above it opens straight away. Downloaded
with a browser, macOS quarantines it and the first open says it cannot check
it for malicious software: choose **Done**, then open **System Settings →
Privacy & Security**, find "Postio.app was blocked", and choose **Open
Anyway** (on macOS 14, right-click the app and choose **Open** instead).
macOS remembers the choice. Postio keeps passwords and its store key in the
login Keychain and asks once for each; **Always Allow** keeps it from asking
again. To upgrade, quit Postio and unzip the next release over it.

The same checks work on the zip:

```bash
shasum -a 256 --check --ignore-missing SHA256SUMS
gh attestation verify postio-0.5.0-macos-arm64.zip --repo dlapiduz/postio
```

For a local build, install Xcode (Swift 6) and the pinned Rust toolchain.
From your worktree, run one of these commands.

```bash
scripts/macos-dev.sh             # test and bundle, leaving the running app alone
scripts/macos-dev.sh --accounts  # also switch to Postio Local with your real mail
```

The second command quits Postio normally after the checks pass. It leaves
`/Applications/Postio.app` in place. Quit Postio Local and reopen the installed
app to switch back. Both apps share your accounts and data. Use this only on
a checkout you trust. See [the Mac guide](macos/CLAUDE.md) for signing and test coverage.

To build and bundle separately, run these steps.

```bash
scripts/macos-build.sh      # cargo, the bindings, then swift build
scripts/macos-bundle.sh     # assemble Postio.app
open macos/build/Postio.app
```

`scripts/macos-test.sh` runs the Swift tests with the library linked.
`macos/CLAUDE.md` has the two build loops and the Keychain behaviour of an
ad-hoc-signed build, which asks again after every rebuild.

**What works:** a first-run wizard that looks an address's servers up and
signs in before it saves anything, the three-pane shell, the message list over
the paged store,
the reading pane with its remote-image blocking and per-sender allow list,
conversations as one document in one web view with the rail beside them
(ADR 0032, as GTK draws them),
search with its query language and the chips that teach it
— its hit count, refine chips, sort and scope rail included —
the command palette, the cheat sheet, the menu bar built from the command
registry, keyboard commands in both layers, compose with rich text,
attachments and pictures in the body, scheduled send, notifications, a
settings window with every pane, the message-parts panel — so an
attachment can be saved, saved
alongside its siblings, previewed in place or handed to another
application — saved searches, the account verbs, one-click unsubscribe
with its activation log in Privacy settings, and repairing an account
whose credential has expired, by password or by browser, whichever it
broke by.

**Deliberately not on the Mac:** two commands its design has no place
for — `next_scope` (the sidebar lists every account at once, so there is no
account strip to cycle) and `darken_message` (a newsletter is drawn on its own light
paper inside the dark window instead, as canvas 20 draws it). They are absent
from its menus, palette and cheat sheet rather than drawn and dead.

`crates/postio-ffi/tests/ffi_suite/command_coverage.rs` is what keeps that
list honest: it sweeps every command in the registry and fails if one
reaches nothing, is not listed as debt, and is not scoped away from the Mac. The list has gone from
forty-nine to none, and it may only shrink — a command that gains a handler
and stays listed fails the sweep just as one that loses a handler does.

## First run

Postio opens on a one-screen setup. Type your email address and the
autoconfig probe fills in the server settings: a built-in provider table
first, then Thunderbird's autoconfig service, then DNS SRV records, or you
can enter everything by hand. Providers that require OAuth 2 (Gmail,
Microsoft 365) open your browser to sign in; everything else takes a
password or an app-specific password. The credential goes straight into
your desktop keyring and is never written to a file.

The first sync brings the newest mail in first and then backfills every
folder to completion in the background, so search and offline reading
eventually cover your whole mailbox. Attachments download when you open
them, not proactively; `config.toml` can change both behaviours.

Add a second account any time with `Ctrl+Shift+N`.

Postio registers itself for `mailto:` links, so a link clicked in a browser
or a "share by email" from another application opens the composer with the
address, subject and body filled in. To make it the default mail client:

```bash
xdg-mime default dev.postio.Postio.desktop x-scheme-handler/mailto
```

## Everyday use

| Keys | Does |
|---|---|
| `j` / `k` | Next / previous message |
| `Enter` / `Esc` | Open the message / close it, back on the same row |
| `]` / `[` | Next / previous message in its thread |
| `e` / `E` / `f` | Reply / reply all / forward |
| `a` / `A` | Archive the message / the whole thread |
| `Delete`, `m`, `*`, `l` | Delete, move to…, flag, add a label |
| `s` / `B` | Snooze / unsnooze |
| `y` / `Y` | Accept / decline an invitation |
| `x`, `J` / `K` | Select this row, extend the selection down / up |
| `Ctrl+Z` | Undo the last action, however many rows it touched |
| `/` | Search all mail (`>` runs a command, `#` jumps to a folder, `@` finds a person, `+` adds a label) |
| `Ctrl+S` in a search | Save the search; `Alt+1`…`Alt+4` run the pinned ones |
| `c` | Compose (`Ctrl+Enter` sends, `Ctrl+Shift+Enter` schedules) |
| `g o` | Every mailbox, folder and label |
| `g i`, `g t`, `g s`, `g *` | Go to inbox, drafts, sent, flagged |
| `!` | Show only the mail that needs something from you |
| `g f`, `g d` | Filtered mail, digest rules |
| `F8` | Read beside the list instead of over it |
| `Ctrl+K` | Run any command by name |
| `?` | The key map |

Search operators compose, and a leading `-` negates:

```
from:ada after:2026-01-01 has:attach
subject:invoice -in:archive is:unread
```

`from:` `to:` `subject:` `in:` `list:` `filename:` `has:attach` `is:unread`
`is:read` `is:flagged` `is:replied` `before:` `after:` `larger:` `smaller:`
`account:` `group:` `header:` `body:`

A search covers every folder except drafts, junk and trash; `in:trash` (or
`in:junk`, `in:drafts`) reaches those when you mean them.

The complete, generated keyboard reference is
[`docs/keybindings.md`](docs/keybindings.md); every binding can be changed
in `config.toml`.

## Configuration

Postio reads `config.toml` from `$POSTIO_CONFIG`, or
`$XDG_CONFIG_HOME/postio/config.toml`, or `~/.config/postio/config.toml`. A
missing file is fine — first run needs nothing on disk — and the file is
live-reloaded on save. The settings window edits the same file.

```toml
[ui]
density = "airy"          # airy | comfortable | compact
theme = "system"          # system | light | dark

[sync]
check_for_mail = "idle"   # idle (push) | poll
attachment_fetch = "on_open"

[keys]
archive = ["w"]           # replaces the default key for `archive`

[saved_searches.needs-reply]
query  = "is:unread from:team"
pinned = true             # a pinned search, one key away in the command bar
```

Every key, type and default is in [`docs/config.md`](docs/config.md).
**No credential ever lives in `config.toml`**: an account in the file only
references a keyring entry.

## What's in 0.5 and what is not

**In:** several accounts with a unified inbox; IMAP + SMTP, Gmail and JMAP
backends; password, app-specific password and OAuth 2 sign-in; folders,
threads and labels; read, archive, delete, flag, move, snooze; HTML and
plain-text reading with attachments and quoted-text folding; rich-text
compose, reply, reply-all, forward, drafts, scheduled send and an outbox
that never sends twice; local full-text search with operators, saved
searches and virtual folders; contacts and contact groups grown from your
mail; notifications; vim-style keys, a command palette, every binding
rebindable; background sync with IDLE, full offline use, and undo. New in
0.5: Postio Focus on both platforms — the one dense inbox with invitations,
questions and to-dos called out on their rows, digests, and Filtered; the
native macOS app, released; search with a dropdown, facets and a results
view with Files and People tabs; Contacts on both platforms; and an MCP
server that lets an agent you connect read and act on mail you share with it.

**Not yet:** general filters and rules beyond digests and Filtered; AI
inside Postio itself (a local model you connect over MCP is the way in, and
it is optional); Microsoft Graph; PGP/S-MIME; phishing and link warnings. The
macOS app is unsigned by a Developer ID and not notarized — see
[macOS](#macos). Windows is unscheduled.

Postio is alpha software. Its test suite is large and its invariants are
machine-checked, and you should still treat it as early: it has met few
mailboxes so far, and the issue tracker is where the rough edges get filed.

## Documentation

| For | Read |
|---|---|
| Installing and using Postio | the [user guide](https://dlapiduz.github.io/postio/docs/) (source in [`docs/book/`](docs/book)) |
| Every key | [`docs/keybindings.md`](docs/keybindings.md) |
| Every config key | [`docs/config.md`](docs/config.md) |
| What Postio must do, and must not | [`docs/PRODUCT.md`](docs/PRODUCT.md) |
| How it is put together, and why | [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) and the ADRs in [`docs/decisions/`](docs/decisions) |
| The performance budgets and what was measured | [`docs/PERFORMANCE.md`](docs/PERFORMANCE.md) |
| Hard-won lessons | [`docs/archive/engineering-notes.md`](docs/archive/engineering-notes.md) |
| Contributing, and the developer setup | [`CONTRIBUTING.md`](CONTRIBUTING.md) |
| The agent workflow and the gates | [`CLAUDE.md`](CLAUDE.md) |

## How Postio is built

Crates in strict layers: a GTK app whose own code speaks no SQL and no
protocol, an engine that owns the local store and the network, and a
UI-agnostic contract between them — commands down, events up, and the UI
never awaits the network. The boundaries are checked against cargo's
resolved dependency graph on every pull request, not left to convention.
The store is [Turso](https://github.com/tursodatabase/turso) with its
full-text index, encrypted page by page; raw messages and attachments live in
a content-addressed blob store beside it.

**This codebase is almost entirely AI-generated.** Postio is written by AI
coding agents — Claude, in parallel sessions — under a human maintainer who
sets scope, reviews the results and makes the product decisions. That is the
experiment, not a disclaimer: not whether an agent can emit code, but whether
a *process* can make agent-written software trustworthy. Every piece of work
is an issue worked on its own branch and landed as a pull request;
test-driven development is mandatory; the invariants — no GTK in the engine,
no SQL in the view layer, no message content in a log, a destructive command
must be undoable — are scripts that run on every landing, because a rule an
agent has to remember is a rule that drifts. Decisions are written down as
[ADRs](docs/decisions), in public.

Read the code with the same scepticism you would give any codebase, and if
you find something wrong, the [issue
tracker](https://github.com/dlapiduz/postio/issues) is where this project
thinks. [`CONTRIBUTING.md`](CONTRIBUTING.md) says how to file an issue an
agent can act on, and how to set up a machine to build and test.

## License

MIT — see [`LICENSE`](LICENSE).
