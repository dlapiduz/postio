#!/usr/bin/env python3
"""Print a short orientation briefing for an issue's area.

Called at the end of `scripts/issue-claim.sh` so a fresh session immediately
sees the matching `docs/gotchas/<area>.md`, crate `CLAUDE.md`, and suite
command without burning turns hunting for them.

Usage:
    scripts/session-briefing.py --title "fix(macos): search focus" --labels macos,bug
"""

from __future__ import annotations

import argparse
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# (regex over title + labels, gotcha path, crate map path, test command)
AREAS: list[tuple[str, str, str, str]] = [
    (
        r"\b(macos|swift|uniffi|ffi|appkit|swiftui)\b",
        "docs/gotchas/macos.md",
        "macos/CLAUDE.md",
        "cargo nextest run -p postio-ffi --test ffi_suite && scripts/macos-test.sh",
    ),
    (
        r"\b(gtk|adw|widget|widgets|css|blitz|reader)\b",
        "docs/gotchas/gtk.md",
        "crates/postio-gtk/CLAUDE.md",
        "cargo nextest run -p postio-gtk --test focus_suite",
    ),
    (
        r"\b(compose|composer|editor|draft|reply|forward)\b",
        "docs/gotchas/composer.md",
        "crates/postio-widgets/CLAUDE.md",
        "cargo nextest run -p postio-widgets --test widgets_suite",
    ),
    (
        r"\b(focus|keyboard|shortcut|keybind|search|command|palette|digest|calendar|contacts)\b",
        "docs/gotchas/gtk.md",
        "crates/postio-focus/CLAUDE.md",
        "cargo nextest run -p postio-focus --test controller_suite",
    ),
    (
        r"\b(store|storage|sql|turso|migration|schema|blob|index|fts)\b",
        "docs/gotchas/store.md",
        "crates/postio-storage/CLAUDE.md",
        "cargo nextest run -p postio-storage --test storage_suite",
    ),
    (
        r"\b(sync|imap|smtp|oauth|jmap|mail|fetch|send|outbox|account)\b",
        "docs/gotchas/sync.md",
        "crates/postio-session/CLAUDE.md",
        "cargo nextest run -p postio-session --test session_suite",
    ),
    (
        r"\b(host|client|mcp)\b",
        "docs/gotchas/store.md",
        "crates/postio-host/CLAUDE.md",
        "cargo nextest run -p postio-host --test host_suite",
    ),
    (
        r"\b(ci|build|release|flatpak|cargo|hakari|packaging|nix|flake)\b",
        "docs/gotchas/build.md",
        "",
        "scripts/verify.sh",
    ),
    (
        r"\b(test|tests|nextest|storyboard|flaky|ci-affected)\b",
        "docs/gotchas/tests.md",
        "",
        "scripts/verify.sh",
    ),
]


def brief(title: str, labels: str, root: Path = ROOT) -> list[str]:
    haystack = f"{title} {labels}".lower()
    gotchas: list[str] = []
    maps: list[str] = []
    tests: list[str] = []
    for pattern, gotcha, crate_map, cmd in AREAS:
        if not re.search(pattern, haystack):
            continue
        if gotcha and (root / gotcha).is_file() and gotcha not in gotchas:
            gotchas.append(gotcha)
        if crate_map and (root / crate_map).is_file() and crate_map not in maps:
            maps.append(crate_map)
        if cmd and cmd not in tests:
            tests.append(cmd)
    if not (gotchas or maps or tests):
        return []
    lines = ["briefing (inferred from issue title/labels):"]
    if gotchas:
        lines.append("  gotchas: " + ", ".join(gotchas[:3]))
    if maps:
        lines.append("  maps:    " + ", ".join(maps[:3]))
    if tests:
        lines.append("  verify:  " + tests[0])
    return lines


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--title", default="")
    parser.add_argument("--labels", default="")
    args = parser.parse_args()
    for line in brief(args.title, args.labels):
        print(line)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
