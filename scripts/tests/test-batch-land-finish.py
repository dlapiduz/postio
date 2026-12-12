#!/usr/bin/env python3
"""Self-test for `batch_land.settle`, the decision `scripts/batch-land.sh --finish` acts on.

Pure: batches and pull requests are dictionaries shaped like `gh`'s JSON, and nothing reaches
GitHub.

Usage: scripts/tests/test-batch-land-finish.py
Exit status: 0 all cases behaved, 1 otherwise.
"""

from __future__ import annotations

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "lib"))

import batch_land  # noqa: E402  -- enabled by the sys.path line above

FAILURES: list[str] = []


def batch(number: int, state: str, *carried: tuple[int, str]) -> dict:
    marker = " ".join(f"{pr}@{sha}" for pr, sha in carried)
    return {"number": number, "state": state, "body": f"<!-- batch: {marker} -->",
            "mergeCommit": None}


def waiting(number: int, head: str) -> dict:
    return {"number": number, "headRefOid": head, "labels": [{"name": "in-batch"}]}


def expect(case: str, got: list[tuple[str, int, dict, str]], wanted: list[tuple[str, int, int]]):
    seen = [(verdict, number, decided["number"]) for verdict, number, decided, _ in got]
    if seen != wanted:
        FAILURES.append(f"{case}: wanted {wanted}, got {seen}")


expect(
    "a merged batch closes what it carried",
    batch_land.settle([batch(10, "MERGED", (1, "aaa"))], {1: waiting(1, "aaa")}),
    [("closed", 1, 10)],
)
expect(
    "a pull request pushed to after its batch took it stays open",
    batch_land.settle([batch(10, "MERGED", (1, "aaa"))], {1: waiting(1, "bbb")}),
    [("kept", 1, 10)],
)
expect(
    "an abandoned batch frees what it carried",
    batch_land.settle([batch(10, "CLOSED", (1, "aaa"))], {1: waiting(1, "aaa")}),
    [("freed", 1, 10)],
)
expect(
    "an abandoned batch does not free what an open one holds",
    batch_land.settle(
        [batch(10, "CLOSED", (1, "aaa")), batch(11, "OPEN", (1, "bbb"))], {1: waiting(1, "bbb")}
    ),
    [],
)
expect(
    "after an abandoned batch, the merged batch that carried it again closes it",
    batch_land.settle(
        [batch(10, "CLOSED", (1, "aaa")), batch(11, "MERGED", (1, "bbb"))], {1: waiting(1, "bbb")}
    ),
    [("closed", 1, 11)],
)

for failure in FAILURES:
    print(f"FAIL {failure}")
print("batch-land finish: " + ("all cases behaved" if not FAILURES else f"{len(FAILURES)} failed"))
sys.exit(1 if FAILURES else 0)
