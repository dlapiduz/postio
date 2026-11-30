#!/usr/bin/env python3
"""Hold the composer to no network path of its own (spec 015 FR-022).

The composer is a native text view: no scheme handler, no fetch, no script.
Its one request, Download and attach, is made by the session on the press
(`check-remote-image-fetch-site.py` holds that). So nothing under the
composer's sources may name a socket, a URL loader or a script engine. The
claim is structural, which is why the egress log carries no composer rows.

Exit status: 0 clean, 1 a network or script API is named, 2 the check could
not run.

Usage:
    python3 scripts/checks/check-composer-has-no-network.py
    python3 scripts/checks/check-composer-has-no-network.py --root DIR   # a fixture
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

COMPOSER = "crates/postio-widgets/src/composer"

FORBIDDEN = re.compile(
    r"\b(std::net|TcpStream|TcpListener|UdpSocket|SocketClient|SocketConnection|"
    r"load_uri|for_uri|reqwest|hyper|ureq|isahc|evaluate_javascript|WebView|webkit6)\b"
)


def main(argv: list[str]) -> int:
    root = Path(__file__).resolve().parents[2]
    args = argv[1:]
    if args[:1] == ["--root"] and len(args) > 1:
        root = Path(args[1])
    elif args:
        print(f"composer network check could not run: unknown argument {args[0]}", file=sys.stderr)
        return 2
    composer = root / COMPOSER
    if not composer.is_dir():
        print(f"composer network check could not run: no {composer}", file=sys.stderr)
        return 2
    problems: list[str] = []
    for path in sorted(composer.rglob("*.rs")):
        rel = path.relative_to(root).as_posix()
        for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), start=1):
            code = line.split("//", 1)[0]
            found = FORBIDDEN.search(code)
            if found:
                problems.append(
                    f"{rel}:{number}: names `{found.group(1)}`; the composer has no network or "
                    "script path of its own (spec 015 FR-022)"
                )
    if problems:
        print("composer network check FAILED", file=sys.stderr)
        for problem in problems:
            print(f"  {problem}", file=sys.stderr)
        return 1
    print("composer network check passed (no socket, URL loader or script engine).")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
