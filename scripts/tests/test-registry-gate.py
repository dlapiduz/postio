#!/usr/bin/env python3
"""Self-test for scripts/registry-gate.sh's decision: which diffs run the
registry's parity checks before a push (ADR 0051).

A registry change landed without `registry_parity` was main's most frequent
nightly break; a gate that also fires on every other diff would cost every
landing minutes of GTK build.

Usage: scripts/tests/test-registry-gate.py
Exit status: 0 all cases behaved, 1 otherwise.
"""

from __future__ import annotations

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "lib"))

import patience  # noqa: E402  -- enabled by the sys.path line above

SCRIPT = Path(__file__).resolve().parents[1] / "registry-gate.sh"
FAILURES: list[str] = []


def case(name: str, files: list[str], want: str) -> None:
    result = patience.run(["bash", str(SCRIPT), "--decide"], input="\n".join(files) + "\n",
                            capture_output=True, text=True, timeout=30)
    got = result.stdout.strip()
    ok = result.returncode == 0 and got == want
    print(f"{'ok   ' if ok else 'FAIL '} {name}")
    if not ok:
        FAILURES.append(f"{name}: want {want}, got {got!r} (exit {result.returncode})")


def main() -> int:
    case("the registry", ["crates/postio-core/src/registry.rs"], "yes")
    case("the command vocabulary", ["docs/x.md", "crates/postio-core/src/command.rs"], "yes")
    case("the storyboard gap list", ["storyboards/gaps/focus.toml"], "yes")
    case("registry_parity's NOT_YET list",
         ["crates/postio-gtk/tests/focus_suite/registry_parity.rs"], "yes")
    case("the Mac's KNOWN_ORPHANS list",
         ["crates/postio-ffi/tests/ffi_suite/command_coverage.rs"], "yes")
    case("another core file", ["crates/postio-core/src/state.rs"], "no")
    case("a storyboard that is not a gap list", ["storyboards/list/flag.toml"], "no")
    case("a file that only ends like the registry", ["crates/postio-x/src/registry.rs"], "no")
    case("nothing", [], "no")
    if FAILURES:
        print("\n".join(["", *FAILURES]))
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
