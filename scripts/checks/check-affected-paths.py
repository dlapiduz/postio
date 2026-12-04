#!/usr/bin/env python3
"""Every repo file a crate's code reads from outside that crate is placed by
`scripts/ci-affected.py` (ADR 0051), so a PR that changes it runs that crate.

A golden test that reads `docs/keybindings.md`, or a suite that plays
`storyboards/`, is invisible to a crate graph. Unplaced, a change to the file
runs no test and merges green. This finds every `"../…"` literal in
`crates/*/`, resolves it (against the manifest directory when
`CARGO_MANIFEST_DIR` is in sight, else the file's own directory) and asks the
rules whether a change there selects the reading crate.

Usage: scripts/checks/check-affected-paths.py [--root <repo>]
Exit status: 0 every read is placed, 1 otherwise.
"""

from __future__ import annotations

import importlib.util
import re
import sys
from pathlib import Path

LITERAL = re.compile(r'"((?:\.\./)+)([A-Za-z0-9_.][A-Za-z0-9_./-]*)"')


def load_rules(root: Path):
    spec = importlib.util.spec_from_file_location("ci_affected", root / "scripts" / "ci-affected.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)  # type: ignore[union-attr]
    return module


def reads(root: Path):
    """(reading crate directory, repo-relative path it reads, source file) for each escape."""
    for source in sorted(root.glob("crates/*/**/*.rs")):
        if "target" in source.relative_to(root).parts:
            continue
        crate = source.relative_to(root).parts[1]
        text = source.read_text(errors="ignore")
        for match in LITERAL.finditer(text):
            context = text[max(0, match.start() - 200):match.start()]
            base = root / "crates" / crate if "CARGO_MANIFEST_DIR" in context else source.parent
            target = (base / match.group(1) / match.group(2)).resolve()
            try:
                relative = target.relative_to(root.resolve())
            except ValueError:
                continue
            # A literal naming nothing (a traversal string under test, a fixture's name) is no read.
            if not target.exists() or not relative.parts:
                continue
            if relative.parts[:2] == ("crates", crate):
                continue
            path = relative.as_posix() + ("/" if target.is_dir() else "")
            yield crate, path, source.relative_to(root)


def main() -> int:
    root = Path(__file__).resolve().parents[2]
    if len(sys.argv) == 3 and sys.argv[1] == "--root":
        root = Path(sys.argv[2])
    rules = load_rules(root)
    dirs, deps = rules.read_graph(root)
    problems = []
    for crate, path, source in reads(root):
        changed = rules.changed_packages([path], dirs)
        if changed is None:
            continue
        reader = dirs.get(crate)
        if reader is None or reader not in rules.dependents(changed, deps):
            problems.append(
                f"{source} reads {path}, and a change to it does not run {reader or crate}'s tests:"
                f" place it in PATH_RULES in scripts/ci-affected.py"
            )
    for problem in sorted(set(problems)):
        print(problem)
    if problems:
        return 1
    print("ok: every file a crate reads from outside itself selects that crate's tests")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
