#!/usr/bin/env python3
"""Self-test for scripts/checks/check-times-have-one-home.py.

Throwaway repositories in a temp dir, one per way the rule holds or breaks.

Usage: scripts/tests/test-check-times-have-one-home.py
Exit status: 0 all cases behaved, 1 otherwise.
"""

from __future__ import annotations

import subprocess
import sys
import tempfile
from pathlib import Path

CHECK = Path(__file__).resolve().parent.parent / "checks" / "check-times-have-one-home.py"
FAILURES: list[str] = []
OWNER = 'pub fn time() -> String { at.strftime("%H:%M").to_string() }\n'


def expect(name: str, files: dict[str, str], ok: bool, *seen: str, owner: bool = True) -> None:
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        if owner:
            files = {"crates/postio-ui/src/times.rs": OWNER, **files}
        for rel, text in files.items():
            path = root / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text)
        result = subprocess.run(
            [sys.executable, str(CHECK), "--root", str(root)], capture_output=True, text=True
        )
    if (result.returncode == 0) != ok:
        FAILURES.append(f"{name}: exit {result.returncode}\n{result.stdout}{result.stderr}")
    for text in seen:
        if text not in result.stdout:
            FAILURES.append(f"{name}: output lacks {text!r}\n{result.stdout}")


expect("the owner alone passes", {}, True)
expect("no owner fails", {}, False, "times.rs is missing", owner=False)
expect(
    "an hour pattern in a drawing crate fails",
    {"crates/postio-gtk/src/row.rs": 'let s = at.strftime("%a %H:%M");\n'},
    False,
    "crates/postio-gtk/src/row.rs:1",
)
expect(
    "a pattern held in a constant fails",
    {"crates/postio-ui/src/privacy.rs": 'pub const WHEN: &str = "%d %b %I:%M %p";\n'},
    False,
    "privacy.rs:1",
)
expect(
    "a hand-rolled clock fails",
    {"crates/postio-tui/src/a.rs": 'format!("{:02}:{:02}", h, m)\n'},
    False,
    "a.rs:1",
)
expect(
    "a date-only pattern passes",
    {"crates/postio-ui/src/row.rs": 'at.strftime("%a %-d %b %Y")\n'},
    True,
)
expect(
    "a test module may pin a pattern",
    {"crates/postio-ui/src/row.rs": '#[cfg(test)]\nmod tests { "%H:%M" }\n'},
    True,
)
expect(
    "code after a test module is still checked",
    {
        "crates/postio-ui/src/notify.rs": (
            '#[cfg(test)]\nmod tests {\n    fn f() { "%H:%M" }\n}\n\n'
            'pub fn reminder() { at.strftime("%H:%M") }\n'
        )
    },
    False,
    "notify.rs:6",
)
expect(
    "a single test item is skipped, not the rest of the file",
    {
        "crates/postio-ui/src/row.rs": (
            '#[cfg(test)]\nfn pinned() -> &str { "%H:%M" }\npub fn shown() { "%I %p" }\n'
        )
    },
    False,
    "row.rs:3",
)
expect(
    "a crate that writes mail content is not checked",
    {"crates/postio-session/src/forward.rs": 'at.strftime("%Y-%m-%d %H:%M")\n'},
    True,
)

if FAILURES:
    print("\n\n".join(FAILURES))
    sys.exit(1)
print("check-times-have-one-home: all cases behaved")
