#!/usr/bin/env python3
"""Enforce Postio's architectural crate boundaries.

The invariants (see docs/ARCHITECTURE.md; CLAUDE.md, "What the code must do"):

  * ``postio-core`` must not depend on ``gtk4``/``libadwaita``. It is the
    UI-agnostic runtime -- commands in, events out -- which is what makes a
    non-GTK frontend possible later.
  * ``postio-gtk``, the desktop app, must not depend directly on
    ``rusqlite``/``turso``/``io-imap``: its own code does no SQL and speaks no
    protocol. It opens the store in its own process through ``postio-host``
    (ADR 0041), so the engine is in its graph -- transitively, and only
    there.
  * ``postio-session`` must not depend on ``gtk4``/``libadwaita``. It is the
    composition root without a toolkit -- the store, the runtime, the engines
    and the whole verb vocabulary -- which is what makes a headless frontend
    (an MCP server; see ADR 0010) possible without giving the database a
    second writer that plays by different rules.
  * ``postio-search`` must not depend on ``rusqlite``/``turso``/``gtk4``. It is the query
    *language* -- parser, highlighter, facets -- and stays pure so the same
    query string means the same thing in the search bar, the sidebar and
    ``[saved_searches]``; ``postio-index`` is the FTS5 executor that runs it.
  * ``postio-body`` must not depend on ``rusqlite``/``turso``/``gtk4``. It is the other
    pure leaf: the composer's document, the HTML subset, quoting and
    sanitising, kept out of ``postio-model`` only because ``ammonia`` pulls an
    HTML parser (ADR 0004) -- not because it needed a toolkit or a database.
  * ``postio-extract`` must not depend on a store engine, ``tokio``, a network
    client, a toolkit or an inference engine. It reads the text inside an
    attachment already on this machine -- bytes in, located units out -- and
    the indexer in ``postio-session`` does the rest (spec 010 FR-052).
  * ``postio-model`` must not depend on ``ammonia``/``html5ever``,
    ``rusqlite``/``turso``/``gtk4``, ``tokio``, a protocol crate, or a
    workspace crate that stores or speaks a protocol. ADR 0004 Q1 rejected putting the
    composer's document here for exactly this reason -- dependency weight on
    the crate the whole workspace waits on -- and the vCard parser went to a
    crate of its own for the same one (specs/005-contacts R9).
  * ``postio-vcard`` must not depend on ``rusqlite``/``turso``/``gtk4`` or
    ``tokio``. It translates vCard files to contacts and back over a parser
    of untrusted input; the app does the reading and the storing.
  * ``postio-config`` must not depend on ``rusqlite``/``turso``/``gtk4``. It parses and
    validates TOML and watches the file for changes; it does no SQL and links
    no toolkit.
  * ``postio-ui`` must not depend on ``gtk4``/``libadwaita``/``webkit6`` or the
    engine. It is the toolkit-free presentation logic every frontend shares
    (ADR 0019), and its own ``lib.rs`` says this check holds it to that.
  * ``postio-client`` must not depend on a toolkit, the engine, or
    ``io-imap``: it is the vocabulary between a frontend and the store's host
    (ADR 0041), and every frontend links it.
  * ``postio-tui`` must not depend on a toolkit or WebKit. It opens the store
    itself -- one app at a time has it, the terminal or the desktop app (ADR
    0041) -- so the engine and the protocol are in its graph by design; a
    toolkit is how it would stop being small (``docs/archive/specs/005-tui-frontend``
    FR-051).
  * ``postio-mcp``, Postio over MCP, must not depend directly on the store
    engine or the protocol, nor on a toolkit, WebKit, an HTTP or WebSocket
    server, or an inference engine. It is a frontend over ``postio-client``
    (ADR 0010 Q2) and listens on no network: stdio, and the app's private Unix
    socket (ADR 0010 Q6, ADR 0041's 2026-10-14 amendment).
  * ``postio-widgets`` must not depend on the store engine, the protocol, the
    host or the desktop app. It is the GTK the desktop app draws with (ADR
    0043), and it reaches mail only through ``postio-client``.
  * ``postio-classify`` must not link anything that sends mail or reaches the
    network (``specs/007-postio-focus`` FR-132, ADR 0009), and
    ``postio-calendar`` and ``postio-signature`` must stay pure leaves.
  * ``postio-ai``, the client for the person's own model, must not link a
    send path, another HTTP client, the store engine, a toolkit, or an
    inference engine: it frames HTTP to this computer with ``io-http`` and
    nothing else (``specs/007-postio-focus`` FR-165, FR-168, ADR 0009 Q1).
  * ``postio-vault``, Obsidian capture, must not link a network crate, a
    toolkit or the store engine: it appends markdown to a folder on this
    computer (``specs/007-postio-focus`` FR-180).
  * No app binary (``postio-gtk``, ``postio-tui``, ``postio-ffi``) may link
    an inference engine. The local model is the
    user's own and optional (``specs/007-postio-focus`` FR-165).

Not enforced here: ADR 0001's rule that ``postio-sync`` never reaches
``io-imap``/``io-sasl``. Cargo unifies features workspace-wide, so
``postio-account``'s default ``imap`` feature is active in the resolved graph
regardless of what ``postio-sync`` asks for -- a graph-based rule here would
fail on a manifest that is entirely correct. `crates/postio-sync/tests/boundary.rs`
holds that line instead, by reading the manifest text directly; see its own
doc comment for the full reasoning.

The check inspects ``cargo metadata``'s resolved dependency graph rather than
grepping source, so it catches a violation that arrives *transitively* through
some innocent-looking intermediate crate, and it cannot be fooled by a string in
a comment.

Kinds considered:

  * normal and build dependencies, transitively, from the guarded crate;
  * dev-dependencies of the guarded crate itself (a test that pulls rusqlite
    into postio-search violates the invariant just as much as the library
    would), but not dev-dependencies of its dependencies, which are never
    built -- unless the rule says ``"edges": "product"``, as
    ``postio-render``'s does: its invariant is about what ships, and its
    tests need a socket;
  * never edges into ``postio-workspace-hack``, which every member depends
    on for its features alone (ADR 0047): a rule is about what a crate's
    code can call, and that crate gives it nothing to call;
  * a rule's ``"direct"`` list, by contrast, is checked against the guarded
    crate's own dependencies only, dev-dependencies included: what its own
    code may reach for, when the crate stands on something that is allowed
    the banned crate (the desktop app on the host, which opens the store).

Exit status: 0 clean, 1 violation found, 2 the check itself could not run.
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
from collections import deque
from pathlib import Path

# The workspace-hack (ADR 0047) has no code and re-exports nothing, so the walk does not enter it; a
# banned crate it names is found when a real dependency reaches it.
WORKSPACE_HACK = "postio-workspace-hack"

# `banned` lists crate names that must not appear in the guarded crate's dependency closure, with
# the `-sys` companions so the lower layer cannot be depended on directly.

# Inference engines: the user's model runs beside Postio and is optional (FR-165), so no app binary
# may link one.
INFERENCE_ENGINES = [
    "candle-core",
    "candle-nn",
    "candle-transformers",
    "ort",
    "ort-sys",
    "tch",
    "torch-sys",
    "tract-core",
    "tract-onnx",
    "burn",
    "burn-core",
    "llama-cpp-2",
    "llama-cpp-sys-2",
    "llama_cpp",
    "llama_cpp_sys",
    "mistralrs",
    "mistralrs-core",
]

NETWORK_CRATES = [
    "reqwest",
    "hyper",
    "h2",
    "ureq",
    "curl",
    "curl-sys",
    "isahc",
    "surf",
    "rustls",
    "tokio-rustls",
    "native-tls",
    "openssl",
    "openssl-sys",
    "socket2",
    "mio",
    "io-http",
    "pimalaya-stream",
]

# What no interface may depend on directly: the store engine and the mail protocol (constitution
# VII, ADR 0041). The engine is in each interface's graph through the engine crates; this list is
# checked against the interface's own manifest only. `rusqlite` and `libsqlite3-sys` stay listed: a
# rule keyed on a name stops holding when the name changes (docs/archive/specs/004-turso-store
# T002).
INTERFACE_DIRECT = [
    "rusqlite",
    "libsqlite3-sys",
    "turso",
    "turso_core",
    "io-imap",
]

# Crates only their owner may bring in: every other member must not reach them except through it.
# rsa and crypto-bigint 0.5 carry timing advisories that leak secret keys (RUSTSEC-2023-0071,
# RUSTSEC-2026-0387); deny.toml ignores them because postio-signature only verifies.
CONFINED: dict[str, dict[str, object]] = {
    "postio-signature": {
        "crates": ["rsa", "crypto-bigint"],
        "why": (
            "rsa and crypto-bigint 0.5 can leak a secret key through timing, and "
            "deny.toml ignores their advisories only because postio-signature "
            "verifies with public keys and holds no secret. Code that decrypts or "
            "signs must not pick them up silently; revisit the ignores first."
        ),
    },
}

RULES: dict[str, dict[str, object]] = {
    "postio-widgets": {
        "banned": [
            "rusqlite",
            "libsqlite3-sys",
            "turso",
            "turso_core",
            "io-imap",
            "postio-host",
            "postio-session",
            "postio-runtime",
            "postio-storage",
            "postio-sync",
            "postio-gtk",
        ],
        "why": (
            "postio-widgets is the GTK the desktop app draws with (ADR 0043): "
            "the message view, the composer, the small widgets and their "
            "presenters. It reaches mail only through postio-client, so it "
            "opens no store and speaks no protocol, and it does not depend on "
            "the app."
        ),
    },
    "postio-gtk": {
        "banned": [*INFERENCE_ENGINES],
        "direct": INTERFACE_DIRECT,
        "why": (
            "postio-gtk is Postio's GTK interface: command down, event up. "
            "Its own code does no SQL and speaks no protocol -- "
            "storage goes through postio-storage and mail through the "
            "MailBackend trait, behind the host it runs in its own process "
            "(ADR 0041), which is why the engine is in its graph and may be "
            "there only through that host. It draws with postio-widgets, and "
            "it links no language model (specs/007-postio-focus FR-165)."
        ),
    },
    "postio-classify": {
        "banned": [
            "postio-smtp",
            "io-smtp",
            "postio-account",
            "postio-sync",
            "postio-runtime",
            "postio-transport",
            "io-imap",
            "gtk4",
            "gtk4-sys",
            "libadwaita",
            "libadwaita-sys",
            "webkit6",
            "webkit6-sys",
            *NETWORK_CRATES,
            *INFERENCE_ENGINES,
        ],
        "edges": "product",
        "why": (
            "specs/007-postio-focus FR-132 / ADR 0009: the classifier cannot "
            "send mail, by construction. Nothing that sends, and nothing that "
            "reaches the network, is in what it links, and its answer is a "
            "fixed schema with no text of its own"
        ),
    },
    "postio-calendar": {
        "banned": [
            "turso",
            "turso_core",
            "rusqlite",
            "libsqlite3-sys",
            "gtk4",
            "gtk4-sys",
            "libadwaita",
            "libadwaita-sys",
            "tokio",
            "async-std",
            *NETWORK_CRATES,
        ],
        "edges": "product",
        "why": (
            "postio-calendar is a pure leaf (specs/007-postio-focus research "
            "R9): it parses an invitation and writes a reply, and needs no "
            "store, no toolkit, no runtime and no network to do either"
        ),
    },
    "postio-signature": {
        "banned": [
            "turso",
            "turso_core",
            "rusqlite",
            "libsqlite3-sys",
            "gtk4",
            "gtk4-sys",
            "libadwaita",
            "libadwaita-sys",
            "tokio",
            "async-std",
            *NETWORK_CRATES,
        ],
        "edges": "product",
        "why": (
            "postio-signature is a pure leaf (specs/016-message-authenticity "
            "plan, crate placement): it parses OpenPGP packets and MIME a "
            "sender chose, and needs no store, toolkit, runtime or network"
        ),
    },
    "postio-dav": {
        "banned": [
            "turso",
            "turso_core",
            "rusqlite",
            "libsqlite3-sys",
            "gtk4",
            "gtk4-sys",
            "libadwaita",
            "libadwaita-sys",
            "postio-storage",
            "postio-session",
            "postio-sync",
        ],
        "why": (
            "postio-dav speaks CalDAV and nothing else (specs/017-calendar "
            "plan R3): sync calls its trait and writes the store itself, so a "
            "database engine, the store or a toolkit arriving here would mean "
            "a network adapter has grown reach into what it reports to"
        ),
    },
    "postio-sync": {
        "banned": [],
        "direct": ["io-webdav", "io-http"],
        "why": (
            "postio-sync drives calendars through postio-dav's trait and its "
            "own types (specs/017-calendar plan R3); naming the WebDAV library "
            "here would let its types into sync and tie sync to one client"
        ),
    },
    "postio-ai": {
        "banned": [
            "postio-smtp",
            "io-smtp",
            "postio-account",
            "postio-sync",
            "postio-runtime",
            "postio-transport",
            "io-imap",
            "postio-storage",
            "turso",
            "turso_core",
            "rusqlite",
            "libsqlite3-sys",
            "gtk4",
            "gtk4-sys",
            "libadwaita",
            "libadwaita-sys",
            "webkit6",
            "webkit6-sys",
            # Every other HTTP client. io-http's TLS is in the resolved graph through workspace-wide
            # feature unification; the crate's manifest test holds it to `client`. The connection is
            # std's, to loopback or a local socket.
            *[
                name
                for name in NETWORK_CRATES
                if name
                not in ("io-http", "pimalaya-stream", "rustls", "tokio-rustls", "mio", "socket2")
            ],
            *INFERENCE_ENGINES,
        ],
        "edges": "product",
        "why": (
            "specs/007-postio-focus FR-165, FR-168 / ADR 0009 Q1: postio-ai "
            "asks the person's own model, on this computer, questions in a "
            "fixed schema. It cannot send mail (no send path in its graph), "
            "speaks HTTP only through io-http to an endpoint that can only be "
            "this computer, "
            "opens no store and draws nothing, and carries no model of its own"
        ),
    },
    "postio-vault": {
        "banned": [
            *NETWORK_CRATES,
            "tokio",
            "gtk4",
            "gtk4-sys",
            "libadwaita",
            "libadwaita-sys",
            "webkit6",
            "webkit6-sys",
            "postio-storage",
            "turso",
            "turso_core",
            "rusqlite",
            "libsqlite3-sys",
        ],
        "edges": "product",
        "why": (
            "specs/007-postio-focus FR-180: Obsidian capture writes plain "
            "markdown into a vault on this computer, with no plugin and no "
            "network. It is file access and nothing else: no network crate, "
            "no toolkit, no store engine"
        ),
    },
    "postio-ui": {
        "banned": [
            "gtk4",
            "gtk4-sys",
            "gtk4-macros",
            "libadwaita",
            "libadwaita-sys",
            "gdk4",
            "gdk4-sys",
            "gsk4-sys",
            "webkit6",
            "webkit6-sys",
            "rusqlite",
            "libsqlite3-sys",
            "turso",
            "turso_core",
        ],
        "why": (
            "postio-ui is the presentation logic every frontend shares -- "
            "keymap, list window, selection, palette, reader document "
            "(ADR 0019). A toolkit or the store here would put one frontend's "
            "assumptions, or a second store owner, into all of them."
        ),
    },
    # Focus's controller does no I/O, so it may name no executor: the GTK app drives it from glib's
    # loop and the FFI from tokio (ADR 0045).
    # tokio reaching it through postio-core is fine.
    "postio-focus": {
        "banned": [
            "gtk4",
            "gtk4-sys",
            "gtk4-macros",
            "libadwaita",
            "libadwaita-sys",
            "gdk4",
            "gdk4-sys",
            "gsk4-sys",
            "webkit6",
            "webkit6-sys",
            "rusqlite",
            "libsqlite3-sys",
            "turso",
            "turso_core",
            "io-imap",
            "postio-host",
            "postio-session",
            "postio-storage",
            "postio-runtime",
            "postio-widgets",
            "postio-gtk",
            "uniffi",
            *INFERENCE_ENGINES,
        ],
        "direct": ["tokio", "glib", "async-std"],
        "why": (
            "postio-focus is Focus's behaviour, decided once and drawn by "
            "every frontend (ADR 0045, specs/009-focus-macos). A toolkit, the "
            "store, the host or the FFI here would make it one frontend's "
            "again; an executor named here would tie it to one main loop."
        ),
    },
    # Shared by the GTK app and the Mac's FFI, so a toolkit here would keep one of them from
    # building it.
    "postio-demo": {
        "banned": [
            "gtk4",
            "gtk4-sys",
            "gtk4-macros",
            "libadwaita",
            "libadwaita-sys",
            "gdk4",
            "gdk4-sys",
            "gsk4-sys",
            "webkit6",
            "webkit6-sys",
            "uniffi",
            "reqwest",
            "hyper",
            "ureq",
            "rustls",
            "native-tls",
            "openssl",
            "io-http",
            "io-imap",
        ],
        "why": (
            "postio-demo builds the seeded stores the GTK app and the Mac "
            "both photograph; a toolkit or the network here would keep the "
            "other app from using it, and a demo must never dial out."
        ),
    },
    "postio-storyboard": {
        "banned": [
            "gtk4",
            "gtk4-sys",
            "gtk4-macros",
            "libadwaita",
            "libadwaita-sys",
            "gdk4",
            "gdk4-sys",
            "gsk4-sys",
            "webkit6",
            "webkit6-sys",
            "rusqlite",
            "libsqlite3-sys",
            "turso",
            "turso_core",
            # Not "tokio": the crate reads the command registry in postio-core, which depends on
            # tokio; it never starts or awaits anything.
        ],
        "why": (
            "postio-storyboard is the pure half of storyboards -- format, "
            "checks, comparison, review page -- that every frontend's runner "
            "calls (specs/008-storyboards). A toolkit, a store or a runtime "
            "here would make one runner's assumptions everyone's, and turn "
            "millisecond tests into window launches."
        ),
    },
    "postio-client": {
        "banned": [
            "gtk4",
            "gtk4-sys",
            "gtk4-macros",
            "libadwaita",
            "libadwaita-sys",
            "gdk4",
            "gdk4-sys",
            "gsk4-sys",
            "webkit6",
            "webkit6-sys",
            "rusqlite",
            "libsqlite3-sys",
            "turso",
            "turso_core",
            "io-imap",
        ],
        "why": (
            "postio-client is what a frontend holds: commands down, events "
            "up, reads answered by the store's host (ADR 0041). It is the "
            "vocabulary every frontend links, the macOS one included, so the "
            "engine or a toolkit here would be in all of them; the store is "
            "opened by postio-host, never through this crate."
        ),
    },
    "postio-tui": {
        "banned": [
            "gtk4",
            "gtk4-sys",
            "gtk4-macros",
            "libadwaita",
            "libadwaita-sys",
            "gdk4",
            "gdk4-sys",
            "gsk4-sys",
            "webkit6",
            "webkit6-sys",
            "rusqlite",
            "libsqlite3-sys",
            *INFERENCE_ENGINES,
        ],
        "direct": INTERFACE_DIRECT,
        "why": (
            "postio-tui opens the store itself when no other Postio has it "
            "(ADR 0041), so the engine and the protocol are in its graph on "
            "purpose. It must stay small (docs/archive/specs/005-tui-frontend FR-051): no "
            "toolkit and no WebKit."
        ),
    },
    "postio-mcp": {
        "banned": [
            "gtk4",
            "gtk4-sys",
            "gtk4-macros",
            "libadwaita",
            "libadwaita-sys",
            "gdk4",
            "gdk4-sys",
            "gsk4-sys",
            "webkit6",
            "webkit6-sys",
            "rusqlite",
            "libsqlite3-sys",
            # An HTTP or WebSocket server is a network listener; MCP is stdio and a private Unix
            # socket only (ADR 0010 Q6).
            "axum",
            "actix-web",
            "warp",
            "tiny_http",
            "tokio-tungstenite",
            *INFERENCE_ENGINES,
        ],
        "direct": INTERFACE_DIRECT,
        "why": (
            "postio-mcp is a frontend over postio-client (ADR 0010 Q2): it "
            "opens the store through the host like every app (ADR 0041), so "
            "it names neither the engine nor the protocol itself. It draws "
            "nothing, links no model, and listens on no network: stdio and "
            "the app's private Unix socket only (ADR 0010 Q6, ADR 0041)."
        ),
    },
    "postio-ffi": {
        "banned": [
            "gtk4",
            "gtk4-sys",
            "gtk4-macros",
            "libadwaita",
            "libadwaita-sys",
            "gdk4",
            "gdk4-sys",
            "gsk4-sys",
            "webkit6",
            "webkit6-sys",
            *INFERENCE_ENGINES,
        ],
        # `rusqlite` is not banned: postio-ffi sits above postio-session, with the store on the far
        # side of the composition root.
        "direct": INTERFACE_DIRECT,
        "why": (
            "postio-ffi is the boundary the macOS app talks to (ADR 0019). "
            "It composes postio-session and speaks Command/Event, so it must "
            "never see a toolkit: a GTK type here would mean the seam had "
            "grown a second frontend's assumptions. It carries no "
            "macOS-specific code either, which is what lets `cargo test -p "
            "postio-ffi` run in the Linux gate and stop a Linux session "
            "breaking the macOS seam unnoticed."
        ),
    },
    "postio-gmail": {
        "banned": [
            "gtk4",
            "gtk4-sys",
            "gtk4-macros",
            "libadwaita",
            "libadwaita-sys",
            "rusqlite",
            "libsqlite3-sys",
            # The engine, whatever it is called; `rusqlite` and `libsqlite3-sys` stay listed because
            # a name-keyed rule stops holding on rename.
            "turso",
            "turso_core",
        ],
        # io-imap and io-jmap are also banned, by the crate's own boundary.rs (feature unification).
        "why": (
            "postio-gmail answers the MailBackend seam over the Gmail REST "
            "API (ADR 0018): a protocol leaf. No GTK and no SQL; the other "
            "protocol crates are held out by its own boundary.rs."
        ),
    },
    "postio-jmap": {
        "banned": [
            "gtk4",
            "gtk4-sys",
            "gtk4-macros",
            "libadwaita",
            "libadwaita-sys",
            "rusqlite",
            "libsqlite3-sys",
            # The engine, whatever it is called; `rusqlite` and `libsqlite3-sys` stay listed because
            # a name-keyed rule stops holding on rename.
            "turso",
            "turso_core",
        ],
        # io-imap is banned by `crates/postio-jmap/tests/boundary.rs`: workspace feature unification
        # puts it in the resolved graph.
        "why": (
            "postio-jmap answers the MailBackend seam in RFC 8620/8621 "
            "(ADR 0018): a protocol leaf like the adapter beside it. No GTK "
            "and no SQL; io-imap is kept out by its own boundary.rs, so the "
            "two protocol crates never see each other."
        ),
    },
    "postio-core": {
        "banned": [
            "gtk4",
            "gtk4-sys",
            "gtk4-macros",
            "libadwaita",
            "libadwaita-sys",
            "gdk4",
            "gdk4-sys",
            "gsk4-sys",
        ],
        "why": (
            "postio-core is the UI-agnostic runtime (commands in, events out). "
            "Keeping GTK out of it is what makes a second frontend possible. "
            "Widgets belong in postio-widgets and the desktop app; glib/gio "
            "are fine, gtk4 is not."
        ),
    },
    # Deliberately not shared with postio-core's list: related but different reasons, and one
    # constant would invite loosening one to fix the other.
    "postio-session": {
        "banned": [
            "gtk4",
            "gtk4-sys",
            "gtk4-macros",
            "libadwaita",
            "libadwaita-sys",
            "gdk4",
            "gdk4-sys",
            "gsk4-sys",
        ],
        "why": (
            "postio-session is the composition root without a toolkit: the "
            "store, the runtime, the engines and the verb vocabulary. A "
            "headless frontend links this and not the desktop app; the moment a "
            "verb reaches for a widget, the only remaining way to run mail "
            "commands is through GTK -- and ADR 0010's alternative, a second "
            "binary opening SQLite directly, gives the database two writers "
            "with different rules about ordering, undo and the queue."
        ),
    },
    "postio-search": {
        "banned": [
            "rusqlite",
            "libsqlite3-sys",
            # The engine, whatever it is called; `rusqlite` and `libsqlite3-sys` stay listed because
            # a name-keyed rule stops holding on rename.
            "turso",
            "turso_core",
            "gtk4",
            "gtk4-sys",
            "gtk4-macros",
        ],
        "why": (
            "postio-search is the query language -- parser, highlighter, "
            "facets -- not the index that executes it. postio-index is the "
            "FTS5 executor; the desktop app, postio-runtime and the terminal "
            "all depend on postio-search directly, so the same query string has "
            "to mean the same thing in the search bar, the sidebar and "
            "[saved_searches], which only holds if this crate does no SQL of its own."
        ),
    },
    "postio-extract": {
        "banned": [
            "rusqlite",
            "libsqlite3-sys",
            "turso",
            "turso_core",
            "tokio",
            "async-std",
            *NETWORK_CRATES,
            "gtk4",
            "gtk4-sys",
            "gtk4-macros",
            "libadwaita",
            *INFERENCE_ENGINES,
        ],
        "why": (
            "postio-extract reads the text inside an attachment that is "
            "already on this machine: bytes in, located units out "
            "(specs/010-focus-search D10, FR-052). The indexer in "
            "postio-session reads the blob and writes the rows; a store "
            "engine, a runtime, a network client, a toolkit or an inference "
            "engine here would let a parser of hostile files reach what it "
            "has no business reaching, and would put that weight in every "
            "app that indexes."
        ),
    },
    "postio-extract-helper": {
        "edges": "product",
        "banned": [
            "postio-session",
            "rusqlite",
            "libsqlite3-sys",
            "turso",
            "turso_core",
            "tokio",
            "async-std",
            *NETWORK_CRATES,
            "gtk4",
            "gtk4-sys",
            "gtk4-macros",
            "libadwaita",
            *INFERENCE_ENGINES,
        ],
        "why": (
            "postio-extract-helper is the isolated child binary that parses "
            "hostile attachments (specs/010-focus-search D28). Its product "
            "dependencies must stay a pure leaf over postio-extract so it "
            "links no store, runtime, network client, session or toolkit."
        ),
    },
    "postio-body": {
        "banned": [
            "rusqlite",
            "libsqlite3-sys",
            # The engine, whatever it is called; `rusqlite` and `libsqlite3-sys` stay listed because
            # a name-keyed rule stops holding on rename.
            "turso",
            "turso_core",
            "gtk4",
            "gtk4-sys",
            "gtk4-macros",
        ],
        "why": (
            "postio-body is the composer's document, the HTML subset, "
            "quoting and sanitising -- the other shared leaf, kept out of "
            "postio-model only because ammonia pulls an HTML parser (ADR "
            "0004). It is not a database and not a toolkit, and either one "
            "arriving here would mean a leaf every frontend depends on now "
            "links what only one of them needs."
        ),
    },
    "postio-vcard": {
        "banned": [
            "rusqlite",
            "libsqlite3-sys",
            "turso",
            "turso_core",
            "gtk4",
            "gtk4-sys",
            "gtk4-macros",
            "tokio",
        ],
        "why": (
            "postio-vcard maps vCard files to contacts and back -- a pure "
            "translation over a parser of untrusted input. The app reads the "
            "file and writes the store; this crate does neither, so a database "
            "engine, a toolkit or an async runtime arriving here would mean the "
            "parser of a stranger's file has grown reach it was chosen not to "
            "have (specs/005-contacts research R9)."
        ),
    },
    "postio-contact-sync": {
        "banned": [
            "rusqlite",
            "libsqlite3-sys",
            "turso",
            "turso_core",
            "gtk4",
            "gtk4-sys",
            "gtk4-macros",
            "tokio",
            "postio-storage",
        ],
        "why": (
            "postio-contact-sync decides what a sync would do, over snapshots "
            "it is handed, and holds the gate that keeps writes shut. It has no "
            "store, no toolkit and no runtime: the address book is a trait, "
            "every test uses a fake, and a dependency that could open the real "
            "one, or Postio's own database, arriving here would mean the plan "
            "can reach what it only describes (specs/011-focus-contacts S12)."
        ),
    },
    "postio-model": {
        "banned": [
            "ammonia",
            "html5ever",
            "markup5ever_rcdom",
            "rusqlite",
            "libsqlite3-sys",
            # The engine, whatever it is called; `rusqlite` and `libsqlite3-sys` stay listed because
            # a name-keyed rule stops holding on rename.
            "turso",
            "turso_core",
            "gtk4",
            "gtk4-sys",
            "gtk4-macros",
            "libadwaita",
            "tokio",
            "io-imap",
            "io-smtp",
            "imap",
            "lettre",
            "sqlx",
            "postio-storage",
            "postio-search",
            "postio-account",
            "postio-smtp",
            "postio-sync",
            "postio-core",
            "postio-config",
            "postio-gtk",
        ],
        "why": (
            "postio-model is what the whole workspace waits on to compile, "
            "which is the reason ADR 0004 Q1 rejected putting the composer's "
            "document here -- an HTML parser's dependency weight lands on "
            "every crate in the tree -- and the reason vCard parsing is a "
            "crate of its own, postio-vcard, rather than living here "
            "(specs/005-contacts R9). Each of these is the class of dependency "
            "that argument keeps out; letting any of them back in reopens it "
            "by accident instead of on purpose."
        ),
    },
    "postio-render": {
        "banned": [
            "gtk4",
            "gtk4-sys",
            "glib",
            "gio",
            "webkit6",
            "webkit6-sys",
            "postio-transport",
            "postio-sync",
            "postio-runtime",
            "postio-storage",
            "postio-account",
            "postio-jmap",
            "postio-gmail",
            "postio-smtp",
            "io-http",
            "pimalaya-stream",
            "blitz",
            "blitz-net",
            "reqwest",
            "hyper",
            "h2",
            "ureq",
            "curl",
            "curl-sys",
            "isahc",
            "surf",
            "rustls",
            "tokio-rustls",
            "native-tls",
            "openssl",
            "openssl-sys",
            "socket2",
            "mio",
            "tokio",
            "async-std",
        ],
        # Product graph only: the renderer's tests bind a loopback socket and use
        # postio-test-support (tokio), neither linked into the app.
        "edges": "product",
        "why": (
            "spec 006 FR-001 / ADR 0042: the renderer is incapable of a "
            "network connection by construction; remote bytes enter only "
            "through postio-runtime's RemoteImageFetcher"
        ),
    },
    "postio-config": {
        "banned": [
            "rusqlite",
            "libsqlite3-sys",
            # The engine, whatever it is called; `rusqlite` and `libsqlite3-sys` stay listed because
            # a name-keyed rule stops holding on rename.
            "turso",
            "turso_core",
            "gtk4",
            "gtk4-sys",
            "gtk4-macros",
        ],
        "why": (
            "postio-config parses and validates TOML and watches the file "
            "for live reload. It does no SQL and links no toolkit -- the "
            "schema is read by postio-core, the desktop app and the terminal alike, "
            "and any of them depending on it should not be how SQLite or GTK "
            "quietly reach the other two."
        ),
    },
}


class CheckError(Exception):
    """The check could not be run (as opposed to: the check failed)."""


def load_metadata(manifest_path: str | None, offline: bool) -> dict:
    cached = os.environ.get("POSTIO_CARGO_METADATA")
    cached_root = os.environ.get("POSTIO_CARGO_METADATA_ROOT")
    if (
        manifest_path is None
        and not offline
        and cached
        and Path(cached).is_file()
        and (not cached_root or Path(cached_root).resolve() == Path.cwd().resolve())
    ):
        try:
            return json.loads(Path(cached).read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError) as exc:
            raise CheckError(f"could not parse POSTIO_CARGO_METADATA ({cached}): {exc}") from exc

    cargo = shutil.which("cargo")
    if cargo is None:
        raise CheckError("cargo was not found on PATH")

    cmd = [cargo, "metadata", "--format-version", "1"]
    if manifest_path:
        cmd += ["--manifest-path", manifest_path]
    if offline:
        cmd.append("--offline")

    proc = subprocess.run(cmd, capture_output=True, text=True)
    if proc.returncode != 0:
        raise CheckError(
            "`{}` failed with status {}:\n{}".format(
                " ".join(cmd), proc.returncode, proc.stderr.strip()
            )
        )
    try:
        return json.loads(proc.stdout)
    except json.JSONDecodeError as exc:  # pragma: no cover - cargo bug territory
        raise CheckError(f"could not parse cargo metadata output: {exc}") from exc


def dep_kind_label(kinds: set[str | None]) -> str:
    if None in kinds:
        return "dependency"
    if "build" in kinds:
        return "build-dependency"
    if "dev" in kinds:
        return "dev-dependency"
    return "dependency"


def find_violations(
    meta: dict,
    crate: str,
    banned: set[str],
    own_dev: bool = True,
    direct_only: bool = False,
    through: frozenset[str] = frozenset(),
) -> dict[str, list[tuple[str, str]]]:
    """Breadth-first search of `crate`'s dependency closure.

    ``own_dev`` walks the guarded crate's own dev-dependencies too; a rule
    with ``"edges": "product"`` turns it off, to guard only what ships.
    ``direct_only`` looks at the guarded crate's own dependencies and stops
    there: a rule's ``"direct"`` list. ``through`` names crates the walk does
    not enter, so a banned crate reached only through them is allowed.

    Returns ``{banned_crate_name: shortest_path}`` where a path is a list of
    ``(crate_name, edge_kind)`` pairs starting at the guarded crate itself.
    """
    packages = {pkg["id"]: pkg for pkg in meta["packages"]}
    resolve = meta.get("resolve") or {}
    nodes = {node["id"]: node for node in resolve.get("nodes", [])}

    member_ids = [pid for pid in meta.get("workspace_members", []) if pid in packages]
    roots = [pid for pid in member_ids if packages[pid]["name"] == crate]
    if not roots:
        raise CheckError(
            f"workspace member `{crate}` was not found. The boundary rules name "
            f"crates that must exist; rename the rule in {__file__} if the crate "
            f"was intentionally renamed or removed."
        )

    root = roots[0]
    violations: dict[str, list[tuple[str, str]]] = {}
    seen = {root}
    queue: deque[tuple[str, list[tuple[str, str]]]] = deque(
        [(root, [(crate, "workspace member")])]
    )

    while queue:
        current, path = queue.popleft()
        node = nodes.get(current)
        if node is None:
            continue
        for dep in node.get("deps", []):
            dep_kinds = dep.get("dep_kinds") or [{"kind": None}]
            kinds = {entry.get("kind") for entry in dep_kinds}
            # dev-dependencies only count for the guarded crate itself: a
            # dependency's own dev-dependencies are never built.
            allowed: set[str | None] = {None, "build"}
            if current == root and own_dev:
                allowed.add("dev")
            kinds &= allowed
            if not kinds:
                continue

            pkg_id = dep["pkg"]
            pkg = packages.get(pkg_id)
            if pkg is None:
                continue
            name = pkg["name"]
            if name == WORKSPACE_HACK or name in through:
                continue
            next_path = path + [(name, dep_kind_label(kinds))]

            if name in banned:
                violations.setdefault(name, next_path)
                continue  # no need to walk inside a crate that is already banned
            if pkg_id not in seen and not direct_only:
                seen.add(pkg_id)
                queue.append((pkg_id, next_path))

    return violations


def format_path(path: list[tuple[str, str]]) -> str:
    out = path[0][0]
    for name, kind in path[1:]:
        out += f" --({kind})--> {name}"
    return out


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument(
        "--manifest-path",
        help="path to the workspace Cargo.toml (default: discovered from cwd)",
    )
    parser.add_argument(
        "--offline",
        action="store_true",
        help="pass --offline to cargo metadata (used by the self-test fixtures)",
    )
    args = parser.parse_args(argv)

    try:
        meta = load_metadata(args.manifest_path, args.offline)
    except CheckError as exc:
        print(f"crate-boundary check: {exc}", file=sys.stderr)
        return 2

    failed = False
    for crate, rule in RULES.items():
        banned = set(rule["banned"])  # type: ignore[arg-type]
        direct = set(rule.get("direct", []))  # type: ignore[arg-type]
        try:
            violations = find_violations(
                meta, crate, banned, own_dev=rule.get("edges") != "product"
            )
            violations.update(
                find_violations(meta, crate, direct, direct_only=True) if direct else {}
            )
        except CheckError as exc:
            print(f"crate-boundary check: {exc}", file=sys.stderr)
            return 2

        if not violations:
            said = f"ok: {crate} depends on none of: {', '.join(sorted(banned))}"
            if direct:
                said += f"; and not directly on: {', '.join(sorted(direct))}"
            print(said)
            continue

        failed = True
        for name in sorted(violations):
            path = violations[name]
            direct = len(path) == 2
            print(
                f"\ncrate-boundary violation: `{crate}` must not depend on `{name}`",
                file=sys.stderr,
            )
            print(f"  offending crate:      {crate}", file=sys.stderr)
            print(f"  offending dependency: {name}", file=sys.stderr)
            print(
                "  how:                  {} ({})".format(
                    format_path(path),
                    "direct" if direct else "transitive",
                ),
                file=sys.stderr,
            )
            print(f"  why this matters:     {rule['why']}", file=sys.stderr)

    names = {pkg["id"]: pkg["name"] for pkg in meta["packages"]}
    members = sorted(names[pid] for pid in meta.get("workspace_members", []) if pid in names)
    for owner, rule in CONFINED.items():
        confined = set(rule["crates"])  # type: ignore[arg-type]
        for member in members:
            if member in (owner, WORKSPACE_HACK):
                continue
            violations = find_violations(meta, member, confined, through=frozenset({owner}))
            for name, path in sorted(violations.items()):
                failed = True
                print(
                    f"\ncrate-boundary violation: `{member}` reaches `{name}` other than "
                    f"through `{owner}`",
                    file=sys.stderr,
                )
                print(f"  how:                  {format_path(path)}", file=sys.stderr)
                print(f"  why this matters:     {rule['why']}", file=sys.stderr)
        if not failed:
            print(f"ok: only {owner} brings in {', '.join(sorted(confined))}")

    if failed:
        print(
            "\ncrate-boundary check FAILED. See docs/ARCHITECTURE.md and "
            'CLAUDE.md, "What the code must do".',
            file=sys.stderr,
        )
        return 1

    print("crate-boundary check passed.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
