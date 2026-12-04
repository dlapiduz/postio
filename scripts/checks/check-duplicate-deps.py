#!/usr/bin/env python3
"""Refuse new duplicate crate versions in Cargo.lock.

    scripts/checks/check-duplicate-deps.py [--update] [--root DIR]

Counts how many versions of each crate appear in `Cargo.lock` and compares
every multi-version crate against `scripts/checks/duplicate-deps-baseline.txt`.
A crate that gains a duplicate (or another version) fails. A crate whose
duplicate count drops also fails with a reminder to lower or delete its
baseline line so the list may only shrink.

Exit status: 0 clean, 1 regression or stale baseline, 2 could not run.
"""

from __future__ import annotations

import argparse
import sys
import tomllib
from collections import Counter
from pathlib import Path

BASELINE_REL = Path("scripts/checks/duplicate-deps-baseline.txt")
HEADER = """\
# Multi-version crates in Cargo.lock. This list may only shrink.
# Format: <crate-name> <version-count>
"""


def current_duplicates(root: Path) -> dict[str, int]:
    lock_path = root / "Cargo.lock"
    lock = tomllib.loads(lock_path.read_text(encoding="utf-8"))
    counts = Counter(pkg["name"] for pkg in lock.get("package", []))
    return {name: count for name, count in sorted(counts.items()) if count > 1}


def load_baseline(path: Path) -> dict[str, int]:
    out: dict[str, int] = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        body = line.split("#", 1)[0].strip()
        if not body:
            continue
        name, count = body.split()
        out[name] = int(count)
    return out


def write_baseline(path: Path, dups: dict[str, int]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    lines = [HEADER]
    for name, count in sorted(dups.items()):
        lines.append(f"{name} {count}\n")
    path.write_text("".join(lines), encoding="utf-8")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[2])
    parser.add_argument("--update", action="store_true")
    args = parser.parse_args(argv)

    root: Path = args.root
    lock_path = root / "Cargo.lock"
    baseline_path = root / BASELINE_REL
    if not lock_path.is_file():
        print(f"duplicate-deps check could not run: {lock_path} is missing", file=sys.stderr)
        return 2

    dups = current_duplicates(root)
    if args.update:
        write_baseline(baseline_path, dups)
        return 0

    if not baseline_path.is_file():
        print(f"duplicate-deps check could not run: {baseline_path} is missing", file=sys.stderr)
        return 2

    baseline = load_baseline(baseline_path)
    problems = []
    for name, count in sorted(dups.items()):
        allowed = baseline.get(name, 1)
        if count > allowed:
            problems.append(
                f"  {name}: {count} versions in Cargo.lock (allowed {allowed})"
            )
    for name, allowed in sorted(baseline.items()):
        actual = dups.get(name, 1)
        if actual < allowed:
            problems.append(
                f"  {name}: baseline says {allowed} but Cargo.lock now has {actual} -- "
                f"lower or remove it in {BASELINE_REL.as_posix()}"
            )

    if problems:
        print("duplicate-deps check FAILED\n")
        print("\n".join(problems))
        print(
            "\nFix: align versions in Cargo.toml or refresh with "
            "`python3 scripts/checks/check-duplicate-deps.py --update` when shrinking."
        )
        return 1

    print(f"duplicate-deps check passed ({len(dups)} multi-version crates in Cargo.lock).")
    return 0


if __name__ == "__main__":
    sys.exit(main())
