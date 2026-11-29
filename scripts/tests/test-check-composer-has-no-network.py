#!/usr/bin/env python3
"""Self-test for scripts/checks/check-composer-has-no-network.py.

Throwaway repositories in a temp dir, one per way the rule holds or breaks.
The real repository is never touched.

Usage: scripts/tests/test-check-composer-has-no-network.py
Exit status: 0 all cases behaved, 1 otherwise.
"""

from __future__ import annotations

import subprocess
import sys
import tempfile
from pathlib import Path

CHECK = Path(__file__).resolve().parent.parent / "checks" / "check-composer-has-no-network.py"
FAILURES: list[str] = []
COMPOSER = "crates/postio-widgets/src/composer/"


def expect(name: str, files: dict[str, str], code: int, *seen: str) -> None:
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        for rel, text in files.items():
            path = root / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text)
        result = subprocess.run(
            [sys.executable, str(CHECK), "--root", str(root)], capture_output=True, text=True
        )
    output = result.stdout + result.stderr
    if result.returncode != code:
        FAILURES.append(f"{name}: exit {result.returncode}, wanted {code}\n{output}")
    for text in seen:
        if text not in output:
            FAILURES.append(f"{name}: output lacks {text!r}\n{output}")


def main() -> int:
    expect("a composer with no network passes", {COMPOSER + "mod.rs": "fn draw() {}\n"}, 0)
    expect(
        "a socket fails",
        {COMPOSER + "native/mod.rs": "use std::net::TcpStream;\n"},
        1,
        "native/mod.rs:1: names `std::net`",
    )
    expect(
        "a URL loaded fails",
        {COMPOSER + "mod.rs": "fn f() {\n    view.load_uri(\"https://example.com/\");\n}\n"},
        1,
        "mod.rs:2: names `load_uri`",
    )
    expect("a script fails", {COMPOSER + "mod.rs": "view.evaluate_javascript(s);\n"}, 1)
    expect(
        "a word in a comment is not a call",
        {COMPOSER + "mod.rs": "// Not a WebView any more.\nfn f() {}\n"},
        0,
    )
    expect(
        "network code elsewhere is not the composer's",
        {COMPOSER + "mod.rs": "\n", "crates/postio-session/src/fetch.rs": "use std::net::TcpStream;\n"},
        0,
    )
    expect("no composer directory cannot run", {"crates/x.rs": "\n"}, 2)
    if FAILURES:
        print("\n\n".join(FAILURES))
        return 1
    print("check-composer-has-no-network: all cases behaved")
    return 0


if __name__ == "__main__":
    sys.exit(main())
