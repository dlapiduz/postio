#!/usr/bin/env python3
"""Self-test for scripts/ci-changed-files.sh: the diff range each event gives,
a merge group's included, and no range where there is none (ADR 0051).

A wrong range is quiet: the job compares the wrong commits and selects tests
for a change that is not the one merging.

Usage: scripts/tests/test-ci-changed-files.py
Exit status: 0 all cases behaved, 1 otherwise.
"""

from __future__ import annotations

import json
import os
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "lib"))

import patience  # noqa: E402  -- enabled by the sys.path line above

SCRIPT = Path(__file__).resolve().parents[1] / "ci-changed-files.sh"
FAILURES: list[str] = []


def case(name: str, event: str, payload: dict, want: str) -> None:
    with tempfile.TemporaryDirectory() as raw:
        path = Path(raw) / "event.json"
        path.write_text(json.dumps(payload))
        env = {**os.environ, "GITHUB_EVENT_NAME": event, "GITHUB_EVENT_PATH": str(path)}
        result = patience.run(["bash", str(SCRIPT), "--range"], env=env,
                                capture_output=True, text=True, timeout=30)
        got = result.stdout.strip()
        ok = result.returncode == 0 and got == want
        print(f"{'ok   ' if ok else 'FAIL '} {name}")
        if not ok:
            FAILURES.append(f"{name}: want {want!r}, got {got!r} (exit {result.returncode})")


def main() -> int:
    case("a pull request compares its base and head", "pull_request",
         {"pull_request": {"base": {"sha": "b1"}, "head": {"sha": "h1"}}}, "b1...h1")
    case("a merge group compares the queue's base and its head", "merge_group",
         {"merge_group": {"base_sha": "b2", "head_sha": "h2",
                          "head_ref": "refs/heads/gh-readonly-queue/main/pr-7-abc"}}, "b2...h2")
    case("a push compares before and after", "push", {"before": "b3", "after": "h3"}, "b3...h3")
    case("a new branch's push has no range", "push", {"before": "0" * 40, "after": "h4"}, "")
    case("a dispatch has no range", "workflow_dispatch", {}, "")
    case("a payload missing the fields has no range", "merge_group", {"merge_group": {}}, "")
    if FAILURES:
        print("\n".join(["", *FAILURES]))
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
