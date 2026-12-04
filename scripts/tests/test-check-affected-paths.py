#!/usr/bin/env python3
"""Self-test for scripts/checks/check-affected-paths.py: a crate that reads a
repo file no rule sends to it fails; one a rule places passes (ADR 0051).

Usage: scripts/tests/test-check-affected-paths.py
Exit status: 0 all cases behaved, 1 otherwise.
"""

from __future__ import annotations

import shutil
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "lib"))

import patience  # noqa: E402  -- enabled by the sys.path line above

ROOT = Path(__file__).resolve().parents[2]
FAILURES: list[str] = []
GRAPH = {"postio-core": [], "postio-ui": ["postio-core"], "postio-tui": ["postio-ui"],
         "postio-gtk": ["postio-ui"], "postio-storyboard": ["postio-ui"]}


def sandbox(tmp: Path, reader: str, literal: str, manifest_relative: bool = True) -> Path:
    (tmp / "scripts" / "checks").mkdir(parents=True)
    shutil.copy(ROOT / "scripts" / "ci-affected.py", tmp / "scripts")
    shutil.copy(ROOT / "scripts" / "checks" / "check-affected-paths.py", tmp / "scripts" / "checks")
    for name, deps in GRAPH.items():
        crate = tmp / "crates" / name
        (crate / "tests").mkdir(parents=True)
        lines = [f'[package]\nname = "{name}"\nversion = "0.1.0"\n[dependencies]']
        (crate / "Cargo.toml").write_text("\n".join(lines + [f"{d}.workspace = true" for d in deps]))
    for path in ("docs/keybindings.md", "docs/other.md", "storyboards/list/a.toml"):
        (tmp / path).parent.mkdir(parents=True, exist_ok=True)
        (tmp / path).write_text("x\n")
    if manifest_relative:
        code = f'let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("{literal}");\n'
    else:
        code = f'const DOC: &str = include_str!("{literal}");\n'
    (tmp / "crates" / reader / "tests" / "read.rs").write_text(code)
    return tmp


def case(name: str, reader: str, literal: str, passes: bool, manifest_relative: bool = True) -> None:
    with tempfile.TemporaryDirectory() as raw:
        tmp = sandbox(Path(raw), reader, literal, manifest_relative)
        result = patience.run(
            [sys.executable, str(tmp / "scripts" / "checks" / "check-affected-paths.py")],
            capture_output=True, text=True, timeout=30,
        )
        ok = (result.returncode == 0) == passes
        print(f"{'ok   ' if ok else 'FAIL '} {name}")
        if not ok:
            FAILURES.append(f"{name}: exit {result.returncode}\n{result.stdout}{result.stderr}")


def main() -> int:
    case("a golden doc its rule sends to the reader passes", "postio-ui",
         "../../docs/keybindings.md", passes=True)
    case("a crate above the rule's target is selected too", "postio-tui",
         "../../docs/keybindings.md", passes=True)
    case("a doc no rule sends anywhere fails", "postio-ui", "../../docs/other.md", passes=False)
    case("a directory read by a crate the rule names passes", "postio-gtk",
         "../../storyboards", passes=True)
    case("the same directory read by a crate outside the rule fails", "postio-tui",
         "../../storyboards", passes=False)
    case("a file-relative include is resolved from the file", "postio-ui",
         "../../../docs/other.md", passes=False, manifest_relative=False)
    case("a literal naming nothing on disk is not a read", "postio-ui",
         "../../docs/missing.md", passes=True)
    if FAILURES:
        print("\n".join(["", *FAILURES]))
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
