#!/usr/bin/env python3
"""Comment lines per crate may only go down (CLAUDE.md, "Comments").

    scripts/checks/check-comment-budget.py [--update]

Counts whole-line `//` comments in each crate's `.rs` files and in `macos/`
Swift, except `///` docs attached to a `pub` (Rust) or `public`/`open` (Swift)
item: a caller's contract is required, so it is not paid for. Compares them with scripts/checks/comment-budget.txt. A crate over
its line fails, naming the remedy; one under it prints the lower number.
`--update` rewrites the baseline from the tree (only to lower it, or for a
new crate).
"""
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BASELINE = ROOT / "scripts/checks/comment-budget.txt"


def unignored(*patterns):
    """Files git would track under `patterns`, so a build's generated Swift or Rust never counts."""
    listed = subprocess.run(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", *patterns],
        cwd=ROOT, check=True, capture_output=True).stdout.decode().split("\0")
    return sorted({ROOT / p for p in listed if p and (ROOT / p).is_file()})


RUST_PUBLIC = re.compile(r"pub(\s|$)")
SWIFT_PUBLIC = re.compile(r"(@\w+(\([^)]*\))?\s+)*(public|open)\s")


def is_attribute(line, swift):
    return line.startswith("@") if swift else line.startswith("#[")


def comment_lines(text, swift=False):
    """`//` lines that count: every one except `///` runs whose item is public."""
    public = SWIFT_PUBLIC if swift else RUST_PUBLIC
    lines = [l.lstrip() for l in text.splitlines()]
    total = 0
    for i, line in enumerate(lines):
        if not line.startswith("//"):
            continue
        if line.startswith("///") and not line.startswith("////"):
            j = i + 1
            while j < len(lines) and (lines[j].startswith("///") or (
                    is_attribute(lines[j], swift) and not public.match(lines[j]))):
                j += 1
            if j < len(lines) and public.match(lines[j]):
                continue
        total += 1
    return total


def counts():
    out = {}
    for path in unignored(":(glob)crates/*/**/*.rs"):
        crate = path.relative_to(ROOT).parts[1]
        n = comment_lines(path.read_text(encoding="utf-8", errors="replace"))
        out[crate] = out.get(crate, 0) + n
    out["macos"] = sum(
        comment_lines(p.read_text(encoding="utf-8", errors="replace"), swift=True)
        for p in unignored(":(glob)macos/**/*.swift"))
    return out


def main():
    now = counts()
    if "--update" in sys.argv:
        BASELINE.write_text("".join(f"{k} {v}\n" for k, v in sorted(now.items())))
        return 0
    budget = {k: int(v) for k, v in (l.split() for l in BASELINE.read_text().splitlines() if l.strip())}
    bad = 0
    for crate, n in sorted(now.items()):
        limit = budget.get(crate)
        if limit is None:
            print(f"{crate}: no budget; add `{crate} {n}` to {BASELINE.relative_to(ROOT)}")
            bad = 1
        elif n > limit:
            print(f"{crate}: {n} comment lines, budget {limit}. Keep only a why the code "
                  f"cannot show (CLAUDE.md, Comments); move history to the commit body.")
            bad = 1
        elif n < limit:
            print(f"{crate}: {n} < {limit}; lower its line in {BASELINE.relative_to(ROOT)}")
    return bad


if __name__ == "__main__":
    sys.exit(main())
