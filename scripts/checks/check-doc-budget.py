#!/usr/bin/env python3
"""Steering documents stay concise (CLAUDE.md, "Say it where it persists").

    scripts/checks/check-doc-budget.py [--update]

Counts words outside code fences in the files agents read to steer their
work. Always-loaded and core docs are ratcheted against
`scripts/checks/doc-budget.txt` (they may only get shorter). Lazily loaded
on-demand docs (crate maps, gotchas, skills) use flat per-file word caps so
recording a real trap does not fight a shrinking baseline.
`--update` rewrites the ratchet baseline.
"""
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BASELINE = ROOT / "scripts/checks/doc-budget.txt"
RATCHET_GLOBS = [
    "CLAUDE.md",
    "macos/CLAUDE.md",
    "docs/*.md",
    "docs/decisions/*.md",
    ".specify/memory/constitution.md",
    ".specify/templates/*.md",
    ".claude/agents/*.md",
]
FLAT_CAPS = [
    ("crates/*/CLAUDE.md", 200),
    ("docs/gotchas/*.md", 900),
    (".claude/skills/*/SKILL.md", 1600),
]
SKIP = {"docs/keybindings.md"}  # generated from the registry


def words(path):
    text = re.sub(r"(?ms)^```.*?^```", "", path.read_text(encoding="utf-8"))
    return len(text.split())


def ratchet_counts():
    out = {}
    for pattern in RATCHET_GLOBS:
        for path in sorted(ROOT.glob(pattern)):
            rel = str(path.relative_to(ROOT))
            if rel not in SKIP:
                out[rel] = words(path)
    return out


def main():
    now = ratchet_counts()
    if "--update" in sys.argv:
        BASELINE.write_text("".join(f"{k} {v}\n" for k, v in sorted(now.items())))
        return 0
    budget = {
        k: int(v)
        for k, v in (
            line.rsplit(None, 1)
            for line in BASELINE.read_text().splitlines()
            if line.strip()
        )
    }
    bad = 0
    for rel, n in sorted(now.items()):
        limit = budget.get(rel)
        if limit is None:
            print(
                f"{rel}: no budget; add `{rel} {n}` to {BASELINE.relative_to(ROOT)} (keep it short)"
            )
            bad = 1
        elif n > limit:
            print(
                f"{rel}: {n} words, budget {limit}. Say the rule once, as a rule; history is git's."
            )
            bad = 1
    for pattern, cap in FLAT_CAPS:
        for path in sorted(ROOT.glob(pattern)):
            rel = str(path.relative_to(ROOT))
            n = words(path)
            if n > cap:
                print(
                    f"{rel}: {n} words, cap {cap}. Keep on-demand docs scannable."
                )
                bad = 1
    return bad


if __name__ == "__main__":
    sys.exit(main())
