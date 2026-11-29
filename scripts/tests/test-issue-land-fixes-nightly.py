#!/usr/bin/env python3
"""Self-test for `issue-land.sh --fixes-nightly`.

Usage: scripts/tests/test-issue-land-fixes-nightly.py
"""

from __future__ import annotations

import importlib.util
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("closes", HERE / "test-issue-land-closes.py")
closes = importlib.util.module_from_spec(spec)
spec.loader.exec_module(closes)

FAILURES: list[str] = []
SANDBOXES = closes.SANDBOXES


def expect(name: str, condition: bool, detail: str) -> None:
    print(f"{'ok   ' if condition else 'FAIL '} {name}")
    if not condition:
        FAILURES.append(f"{name}: {detail}")


def labelled(calls: list[str]) -> bool:
    return any(c.startswith("pr edit") and "--add-label fixes-nightly" in c for c in calls)


def main() -> int:
    with tempfile.TemporaryDirectory(dir=SANDBOXES) as directory:
        base = Path(directory)

        result, calls, _ = closes.land(base / "fix", "fix/main-red", ["--fixes-nightly"])
        output = result.stdout + result.stderr
        expect("a landing that fixes main lands", result.returncode == 0, output)
        expect("its PR is labelled fixes-nightly", labelled(calls), f"calls: {calls}")
        created = next((i for i, c in enumerate(calls) if c.startswith("pr create")), None)
        edited = next((i for i, c in enumerate(calls) if labelled([c])), None)
        expect("the label goes on after the PR exists",
               created is not None and edited is not None and created < edited, f"calls: {calls}")

        result, calls, _ = closes.land(base / "plain", "fix/plain", [])
        expect("an ordinary landing is not labelled fixes-nightly",
               result.returncode == 0 and not labelled(calls), f"calls: {calls}")

        result, calls, origin = closes.land(base / "wip", "fix/wip", ["--fixes-nightly", "--wip"])
        output = result.stdout + result.stderr
        expect("--fixes-nightly with --wip is refused before anything is pushed",
               result.returncode == 2 and not closes.pushed(origin, "fix/wip"),
               f"exit {result.returncode}:\n{output}")
        expect("and the refusal says --wip opens no PR to label", "--wip" in output, output)

    for failure in FAILURES:
        print(f"FAIL: {failure}", file=sys.stderr)
    if FAILURES:
        print(f"\n{len(FAILURES)} case(s) failed.", file=sys.stderr)
        return 1
    print("issue-land --fixes-nightly self-test passed.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
