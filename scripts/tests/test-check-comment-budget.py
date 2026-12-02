#!/usr/bin/env python3
"""Self-test for scripts/checks/check-comment-budget.py's counting: a public
item's doc is its contract and is free; private docs and `//` lines are paid.

Usage: scripts/tests/test-check-comment-budget.py
Exit status: 0 all cases behaved, 1 otherwise.
"""

from __future__ import annotations

import importlib.util
import sys
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "checks" / "check-comment-budget.py"
spec = importlib.util.spec_from_file_location("check_comment_budget", SCRIPT)
budget = importlib.util.module_from_spec(spec)
spec.loader.exec_module(budget)

FAILURES: list[str] = []


def case(name: str, text: str, want: int, swift: bool = False) -> None:
    got = budget.comment_lines(text, swift=swift)
    print(f"{'ok   ' if got == want else 'FAIL '} {name}")
    if got != want:
        FAILURES.append(f"{name}: want {want}, got {got}")


def main() -> int:
    case("a pub fn's doc is not counted", "/// Returns x.\n/// Panics.\npub fn f() {}\n", 0)
    case("a private fn's doc is counted", "/// Returns x.\nfn f() {}\n", 1)
    case("a // comment is counted", "// why\nlet x = 1;\n", 1)
    case("a pub item's doc past an attribute is not counted",
         "/// Doc.\n#[derive(Debug)]\npub struct S;\n", 0)
    case("pub(crate) is not public", "/// Doc.\npub(crate) fn f() {}\n", 1)
    case("a module //! is counted", "//! Module.\npub fn f() {}\n", 1)
    case("a // line above a pub item is counted", "// why\npub fn f() {}\n", 1)
    case("a public Swift doc is not counted", "/// Contract.\npublic func f() {}\n", 0, swift=True)
    case("a Swift attribute before public is not counted",
         "/// Contract.\n@MainActor public final class C {}\n", 0, swift=True)
    case("an internal Swift doc is counted", "/// Doc.\nfunc f() {}\n", 1, swift=True)
    if FAILURES:
        print("\n".join(["", *FAILURES]))
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
