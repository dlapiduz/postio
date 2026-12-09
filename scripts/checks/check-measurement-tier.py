#!/usr/bin/env python3
"""Keep the measurement tier's filter and its markers from drifting apart.

`.config/nextest.toml`'s `profile.default` holds a handful of tests off the
merge path because what they produce is numbers a person reads rather than an
assertion (#1450). Two things have to stay true about that set, and neither is
true by construction:

* **Every test the filter excludes says so in its own docs.** A name in a TOML
  filter is invisible from the file it silences. Without this, a test stops
  running and the only record is a line in a config nobody opens.
* **Every test that says it is a measurement is actually excluded.** This is
  the direction that matters: a marker is a claim about when something runs,
  and a claim nothing enforces is how `header_block_size` and its five
  neighbours came to be `#[ignore]`d for a tier that did not exist.

And one rule the tier must never break:

* **A measurement is never also `#[ignore]`d.** Conflating the two is the bug
  #1450 fixed. `#[ignore]` means *this machine may not have what I need* -- a
  live IMAP server, a system D-Bus, the real desktop -- and CI's checks job greps
  the pipelines to be sure nothing ever opts back into those. If a measurement
  wore `#[ignore]` too, the only way to run it would be the flag that guard
  forbids, which is exactly the trap the six were in.

This reads the filter and the sources and compiles nothing, so it belongs in
`check.sh` beside the other invariants rather than behind a build.

Usage: scripts/checks/check-measurement-tier.py
Exit status: 0 clean, 1 a drift this names.
"""

from __future__ import annotations

import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CONFIG = ROOT / ".config" / "nextest.toml"
MARKER = "POSTIO-MEASUREMENT:"

BINARY = re.compile(r"binary\(([A-Za-z0-9_]+)\)")
# `(package(p) & test(/^m::/))` holds a module name two suites share out of one crate only.
MODULE = re.compile(r"(?:package\(([A-Za-z0-9_-]+)\)\s*&\s*)?test\(/\^([A-Za-z0-9_]+)::/\)")
# `(package(p) & test(=module::case))`: one case of a mostly fast file; the marker sits on that
# case.
CASE = re.compile(r"package\(([A-Za-z0-9_-]+)\)\s*&\s*test\(=([A-Za-z0-9_:]+)\)")


def excluded_filter() -> str | None:
    """`profile.default`'s `default-filter`, or None if it has none."""
    parsed = tomllib.loads(CONFIG.read_text())
    return parsed.get("profile", {}).get("default", {}).get("default-filter")


def sources_for(binary: str, module: str | None = None, package: str | None = None) -> list[Path]:
    """The file(s) a filter term names.

    A `binary(x)` term is `crates/*/tests/x.rs` or a custom-harness directory
    `crates/*/tests/x/`; a `test(/^m::/)` term is a module inside one of those
    harnesses, `crates/*/tests/*/m.rs`, or `crates/p/tests/*/m.rs` when the
    term is scoped to `package(p)`.
    """
    if module is None:
        found = list(ROOT.glob(f"crates/*/tests/{binary}.rs"))
        found += [p for p in ROOT.glob(f"crates/*/tests/{binary}/main.rs")]
        return found
    base = f"crates/{package or '*'}/tests/*"
    return list(ROOT.glob(f"{base}/{module}.rs")) + list(ROOT.glob(f"{base}/{module}/*.rs"))


def case_sites(package: str, path: str) -> list[tuple[Path, int]]:
    """Where `fn <last segment of path>` is defined in `package`'s tests or sources."""
    name = path.rsplit("::", 1)[-1]
    pattern = re.compile(r"^\s*(?:pub(?:\(crate\))?\s+)?(?:async\s+)?fn\s+" + re.escape(name) + r"\s*\(", re.M)
    found = []
    for source in sorted(ROOT.glob(f"crates/{package}/tests/**/*.rs")) + sorted(ROOT.glob(f"crates/{package}/src/**/*.rs")):
        text = source.read_text()
        for match in pattern.finditer(text):
            found.append((source, text.count("\n", 0, match.start()) + 1))
    return found


def marked_above(source: Path, line: int) -> bool:
    """True if the doc and attribute lines directly above `line` carry the marker."""
    lines = source.read_text().split("\n")
    i = line - 2
    while i >= 0 and lines[i].lstrip().startswith(("///", "//", "#[")):
        if MARKER in lines[i]:
            return True
        i -= 1
    return False


def main() -> int:
    problems: list[str] = []

    expression = excluded_filter()
    if expression is None:
        print("no profile.default.default-filter in .config/nextest.toml", file=sys.stderr)
        return 1

    named: dict[str, list[Path]] = {}
    for binary in BINARY.findall(expression):
        named[f"binary({binary})"] = sources_for(binary)
    for package, module in MODULE.findall(expression):
        scope = f"package({package}) & " if package else ""
        named[f"{scope}test(/^{module}::/)"] = sources_for(module, module, package or None)

    cases: dict[str, list[tuple[Path, int]]] = {}
    for package, path in CASE.findall(expression):
        cases[f"package({package}) & test(={path})"] = case_sites(package, path)

    for term, sites in cases.items():
        if not sites:
            problems.append(f"{term} in the filter names no test fn under crates/")
        for source, line in sites:
            if not marked_above(source, line):
                problems.append(
                    f"{term} is excluded from profile.default, but "
                    f"{source.relative_to(ROOT)}:{line} does not say so "
                    f"(add a `/// {MARKER} ...` line above that case)"
                )
    for term, paths in named.items():
        if not paths:
            problems.append(f"{term} in the filter names no file under crates/*/tests/")
            continue
        for path in paths:
            if MARKER not in path.read_text():
                problems.append(
                    f"{term} is excluded from profile.default, but "
                    f"{path.relative_to(ROOT)} does not say so "
                    f"(add a `//! {MARKER} ...` line to its module docs)"
                )

    claimed = {
        path
        for path in ROOT.glob("crates/*/tests/**/*.rs")
        if MARKER in path.read_text()
    }
    covered = {path for paths in named.values() for path in paths}
    covered |= {source for sites in cases.values() for source, _ in sites}
    for path in sorted(claimed - covered):
        problems.append(
            f"{path.relative_to(ROOT)} carries `{MARKER}` but nothing in "
            f"profile.default's default-filter excludes it, so it still runs "
            f"on every pull request"
        )

    # 3. No `#[ignore]` may mean "slow" (#1450): nothing in CI passes --run-ignored, so an ignored
    # measurement runs nowhere.
    # Asked of every test file: a file may hold a measurement and a test ignored for a missing
    # capability.
    slow_words = re.compile(r"bench|measurement|slow|minutes|seeds \d|writes two", re.I)
    for path in sorted(ROOT.glob("crates/*/tests/**/*.rs")):
        for reason in re.findall(r'^\s*#\[ignore\s*=\s*"([^"]*)"', path.read_text(), re.MULTILINE):
            if slow_words.search(reason):
                problems.append(
                    f"{path.relative_to(ROOT)} has `#[ignore = \"{reason}\"]`, which "
                    f"is a scheduling reason wearing `#[ignore]`. Nothing in CI may "
                    f"pass --run-ignored, so this test runs nowhere. Drop the "
                    f"attribute and exclude it in .config/nextest.toml's "
                    f"profile.default instead, with a `//! {MARKER} ...` line "
                    f"saying so (#1450)."
                )

    # 4. What `profile.ci-full` holds out must be what `profile.ci-storyboards` selects; the
    # expression is written twice, so a rename reaching one copy would run neither.
    profiles = tomllib.loads(CONFIG.read_text()).get("profile", {})
    passes = profiles.get("ci-storyboards", {}).get("default-filter")
    if passes is not None:
        full = profiles.get("ci-full", {}).get("default-filter", "")
        if not (full.startswith("not ") and f"({passes})" in full):
            problems.append(
                "profile.ci-full's default-filter does not hold out exactly "
                f"what profile.ci-storyboards runs ({passes!r}); the two must "
                "name the same tests, or one is held out of the nightly and "
                "run nowhere"
            )

    if problems:
        print("measurement-tier check failed:", file=sys.stderr)
        for problem in problems:
            print(f"  - {problem}", file=sys.stderr)
        return 1

    print(f"measurement-tier check passed ({len(claimed)} measurement file(s)).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
