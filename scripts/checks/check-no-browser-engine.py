#!/usr/bin/env python3
"""Refuse a browser engine in the Linux app's dependency graph, and in the
Mac's composer.

The reader is Blitz (ADR 0042) and the composer is a native text view
(ADR 0039), so no part of the app needs WebKit. Without an engine, "the
composer reaches no network and runs no script" is a fact of the graph
rather than something an egress test has to keep catching (spec 015 US5).

Reads the manifests, the lock file and the Flatpak manifests as text and
never runs cargo, so it costs nothing and needs no toolchain. On the Mac the
reader is a hardened WKWebView, so `import WebKit` is allowed in the
reader's files, named below, and nowhere else.

Usage: check-no-browser-engine.py [--root DIR]
Exit status: 0 clean, 1 an engine is named.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

ENGINE = re.compile(
    r"(?<![\w-])(webkit6(?:-sys)?|webkit2gtk[\w.-]*|webkitgtk[\w.-]*|javascriptcore6(?:-sys)?)(?![\w-])",
    re.IGNORECASE,
)

READER = {
    "macos/Sources/PostioAppKit/MessageBodyView.swift",
    "macos/Sources/PostioAppKit/ReaderPolicy.swift",
    "macos/Sources/PostioAppKit/ReaderView.swift",
    "macos/Sources/PostioKit/ReaderConfiguration.swift",
    "macos/Sources/PostioKit/ReaderFind.swift",
    "macos/Sources/PostioKit/ReaderPaging.swift",
    "macos/Sources/PostioKit/ReaderSchemeHandlers.swift",
}

SWIFT_ENGINE = re.compile(r"^\s*(?:@\w+\s+)*import\s+(?:class\s+|struct\s+)?WebKit\b")


def scanned(root: Path) -> list[Path]:
    files = [root / "Cargo.toml", root / "Cargo.lock"]
    files += sorted(root.glob("crates/*/Cargo.toml"))
    files += sorted(root.glob("flatpak/*.json"))
    return [path for path in files if path.is_file()]


def violations(root: Path) -> list[str]:
    found = []
    for path in scanned(root):
        relative = path.relative_to(root).as_posix()
        for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
            for match in ENGINE.finditer(line):
                found.append(f"{relative}:{number}: names `{match.group(1)}`")
    for path in sorted(root.glob("macos/Sources/**/*.swift")):
        relative = path.relative_to(root).as_posix()
        if relative in READER:
            continue
        for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
            if SWIFT_ENGINE.match(line):
                found.append(f"{relative}:{number}: imports WebKit outside the reader")
    return found


def main(argv: list[str]) -> int:
    root = Path(__file__).resolve().parents[2]
    if len(argv) == 2 and argv[0] == "--root":
        root = Path(argv[1]).resolve()
    elif argv:
        print(__doc__, file=sys.stderr)
        return 2
    found = violations(root)
    if not found:
        return 0
    for line in found:
        print(line, file=sys.stderr)
    print(
        "\nA browser engine is back. The composer is a native text view on both platforms\n"
        "(ADR 0039) and the Linux reader is Blitz (ADR 0042): find what pulled it in\n"
        "(`cargo tree -i webkit6`, or the Swift import) and remove it.",
        file=sys.stderr,
    )
    return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
