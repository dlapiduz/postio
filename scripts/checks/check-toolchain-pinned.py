#!/usr/bin/env python3
"""Refuse a floating rustc: CI and every session must agree on one compiler.

CI used to run ``rustup default stable`` while the repository pinned nothing,
so the compiler that decided whether a PR was green was whatever shipped most
recently, and every session here built with whatever it happened to have
installed. That is not a hypothetical: rustc 1.98.0 (2026-08-18) tightened
``unused_imports`` for redundant glob imports and flagged ``use adw::prelude::*``
in ``compose::tests``. Sessions on 1.97.1 saw nothing, every local gate passed,
and the clippy job failed on ``-D warnings`` after the push -- a failure that
was unreproducible locally *by construction*. Issue #38.

It recurs on every rustc release, always the same way: green locally, red in
CI, on a lint nobody wrote.

# The rules

1. ``rust-toolchain.toml`` exists and names an **exact version**, not a
   channel. ``stable`` in that file floats exactly like ``rustup default
   stable`` did; the point of the pin is that a compiler change becomes a
   commit somebody made on purpose.
2. No CI pipeline selects a toolchain of its own. A ``rustup default
   stable`` (or ``cargo +stable``) in ``.woodpecker/`` or
   ``scripts/woodpecker/`` silently wins over the file for that job, which is
   the bug this check exists to prevent -- reintroduced in one line, in a file
   nobody re-reads. A literal version there is refused too: it is a second
   pin. Selecting the file's own channel through a variable is how
   ``scripts/woodpecker/lib.sh`` gives sandboxes a default, and passes.
3. ``rust-version`` in the workspace manifest does not claim an MSRV older
   than the pinned compiler. The manifest said ``1.90`` while the pin said
   ``1.98``, so nothing had ever built this workspace on 1.90 and the claim
   was evidence-free -- it would have become false the first time anyone used
   a 1.91 feature, and nobody would have found out. An MSRV is a promise to
   somebody; while the only consumer is this repository, the honest promise is
   the compiler that is actually used.

4. The repository's ``mise.toml`` does not name ``rust``. mise exports
   ``RUSTUP_TOOLCHAIN`` for every shell in the repository, which beats this
   file (below), so a ``rust`` entry there is a second pin that wins. One
   arrived as ``rust = "latest"`` in an unrelated commit (2026-09-05),
   resolved to the 1.98 that was installed, and kept every session on 1.98
   after the 1.99 bump. mise.toml's own header already said it must not.

5. CI runs the repository's Python from ``mise.toml``. The checks are Python
   scripts and ``mise.toml`` pins the interpreter, but a pipeline step that
   calls ``python3`` directly gets whatever the agent has, so local and CI
   could disagree about the language the gates are written in -- the compiler
   bug again, one layer up. Every Woodpecker step that runs a repository
   script or ``python`` goes through ``scripts/woodpecker/run.sh``, whose
   ``lib.sh`` runs ``mise install`` from ``mise.toml``, so the version is
   written once.

# What this check cannot see, and what to do about it

``RUSTUP_TOOLCHAIN`` in the environment **overrides rust-toolchain.toml**.
rustup's precedence is env var, then ``rustup override``, then the file. So a
machine that exports it -- this project's own workstation does, from
``~/.config/mise/config.toml`` -- ignores the pin while looking pinned, which
is the original bug wearing the fix's clothes.

A repository check cannot police anyone's shell, so this reports the skew
rather than failing on it: an exit status keyed to a developer's environment
would make CI's answer depend on the runner's, which is the thing being
fixed. ``--strict`` turns the warning into a failure for anyone who wants it
enforced locally. See ``docs/archive/engineering-notes.md``.

# Exit status

0 clean, 1 the pin is missing or a pipeline overrides it, 2 could not run.
"""

from __future__ import annotations

import os
import re
import subprocess
import sys
from pathlib import Path

# `rustup default <channel>` or `rustup toolchain install <channel>` with a floating channel:
# `1.98.0` is fine, `stable` is the bug.
# A dated nightly (`nightly-2026-08-24`) names one compiler exactly and is the only spelling
# libFuzzer's `-Z sanitizer=address` allows (#147); a bare `nightly` stays refused.
# The optional `run:` covers the one-line form, which went past the guard before.
FLOATING = re.compile(
    r"^\s*(?:-\s*)?(?:run:\s*)?rustup\s+(?:default|toolchain\s+install)\s+"
    r"(stable|beta|nightly)(?!-\d{4}-\d{2}-\d{2})\b",
    re.MULTILINE,
)

EXACT = re.compile(r'^\s*channel\s*=\s*"(\d+\.\d+(?:\.\d+)?)"\s*$', re.MULTILINE)


RUST_VERSION = re.compile(
    r'^\s*rust-version\s*=\s*"(\d+\.\d+(?:\.\d+)?)"\s*$', re.MULTILINE
)


def declared_msrv(root: Path) -> str | None:
    """`rust-version` from the workspace manifest, if it declares one."""
    try:
        text = (root / "Cargo.toml").read_text()
    except OSError:
        return None
    found = RUST_VERSION.search(text)
    return found.group(1) if found else None


def as_tuple(version: str) -> tuple[int, ...]:
    """`"1.98.0"` -> `(1, 98, 0)`, so versions compare as numbers rather than
    as strings -- `"1.9" > "1.10"` is true for strings and wrong."""
    return tuple(int(part) for part in version.split("."))


def repository_root() -> Path:
    """The checkout this script lives in."""
    try:
        top = subprocess.run(
            ["git", "rev-parse", "--show-toplevel"],
            capture_output=True,
            text=True,
            check=True,
            cwd=Path(__file__).resolve().parent,
        ).stdout.strip()
    except (subprocess.CalledProcessError, FileNotFoundError) as error:
        print(f"cannot find the repository root: {error}", file=sys.stderr)
        raise SystemExit(2) from error
    return Path(top)


def pinned_version(root: Path) -> str | None:
    """The exact version `rust-toolchain.toml` names, if it names one."""
    path = root / "rust-toolchain.toml"
    if not path.is_file():
        return None
    found = EXACT.search(path.read_text(encoding="utf-8"))
    return found.group(1) if found else None


MISE_RUST = re.compile(r'^\s*rust\s*=', re.MULTILINE)


def mise_pins_rust(root: Path) -> int | None:
    """The line of mise.toml that names `rust`, if any."""
    path = root / "mise.toml"
    if not path.is_file():
        return None
    text = path.read_text(encoding="utf-8")
    match = MISE_RUST.search(text)
    return None if match is None else text[: match.start()].count("\n") + 1


# Selecting a toolchain on a CI line: `rustup default|toolchain install|override set <arg>` or
# `cargo +<arg>`. The argument decides: a channel floats, a literal version is a second pin.
SELECTS = re.compile(
    r"\b(?:rustup\s+(?:default|toolchain\s+install|override\s+set)\s+|cargo\s+\+)"
    r"[\"']?([A-Za-z0-9.\-]+)"
)
DATED_NIGHTLY = re.compile(r"^nightly-\d{4}-\d{2}-\d{2}$")
VERSION = re.compile(r"^\d+\.\d+")


def ci_files(root: Path) -> list[Path]:
    """The Woodpecker pipelines and the scripts their steps run."""
    pipelines = root / ".woodpecker"
    scripts = root / "scripts" / "woodpecker"
    return (
        sorted(pipelines.glob("*.yml"))
        + sorted(pipelines.glob("*.yaml"))
        + sorted(scripts.rglob("*.sh"))
    )


def floating_workflows(root: Path) -> list[str]:
    """CI lines that pick a toolchain instead of honouring the file."""
    offenders: list[str] = []
    for path in ci_files(root):
        rel = path.relative_to(root)
        for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), start=1):
            if line.lstrip().startswith("#"):
                continue
            for match in SELECTS.finditer(line):
                arg = match.group(1)
                if arg in ("stable", "beta", "nightly"):
                    offenders.append(f"{rel}:{number}: {match.group(0).strip()} floats")
                elif VERSION.match(arg) and not DATED_NIGHTLY.match(arg):
                    offenders.append(
                        f"{rel}:{number}: {match.group(0).strip()} is a second pin"
                    )
    return offenders


# Running the repository's Python in a step command: the interpreter, a `.py` script, or any
# script under `scripts/`.
RUNS_PYTHON = re.compile(
    r"\bpython3?\b|\.py\b|(?<![\w./-])scripts/\w|\.claude/hooks"
)
RUNNER = "scripts/woodpecker/run.sh"
COMMANDS = re.compile(r"^(\s*)commands:\s*(.*)$")


def step_commands(text: str) -> list[tuple[int, str]]:
    """`(line number, text)` of every step command in a pipeline, comments dropped."""
    lines = text.splitlines()
    found: list[tuple[int, str]] = []
    index = 0
    while index < len(lines):
        head = COMMANDS.match(lines[index])
        index += 1
        if not head:
            continue
        indent, rest = len(head.group(1)), head.group(2).strip()
        if rest:
            found.append((index, rest))
            continue
        while index < len(lines) and (
            not lines[index].strip() or len(lines[index]) - len(lines[index].lstrip()) > indent
        ):
            if lines[index].strip() and not lines[index].lstrip().startswith("#"):
                found.append((index + 1, lines[index]))
            index += 1
    return found


def python_problems(root: Path) -> list[str]:
    """Rule 5: pipeline steps that run Python must go through run.sh, which uses mise.toml."""
    problems: list[str] = []
    pipelines = root / ".woodpecker"
    paths = sorted(pipelines.glob("*.yml")) + sorted(pipelines.glob("*.yaml"))
    for path in paths:
        rel = path.relative_to(root)
        for number, command in step_commands(path.read_text(encoding="utf-8")):
            if RUNS_PYTHON.search(command) and RUNNER not in command:
                problems.append(
                    f"{rel}:{number}: runs Python outside {RUNNER}; run the job through it, "
                    f"which sets Python up from mise.toml"
                )
    library = root / "scripts" / "woodpecker" / "lib.sh"
    if paths:
        live = []
        if library.is_file():
            live = [
                line for line in library.read_text(encoding="utf-8").splitlines()
                if not line.lstrip().startswith("#")
            ]
        if not any("mise install" in line for line in live):
            problems.append(
                f"{library.relative_to(root)} must run `mise install`, so CI's Python is "
                f"mise.toml's"
            )
    return problems


def report_environment_skew(pinned: str) -> None:
    """Say so when this shell will ignore the pin. Never fatal -- see the docs."""
    override = os.environ.get("RUSTUP_TOOLCHAIN")
    if override and not override.startswith(pinned):
        print(
            f"warning: RUSTUP_TOOLCHAIN={override} overrides rust-toolchain.toml "
            f"({pinned}), so this shell is not building with the pinned compiler.\n"
            f"         rustup reads the environment before the file. On this "
            f"project's workstation the export comes from ~/.config/mise/config.toml.",
            file=sys.stderr,
        )


def main() -> int:
    strict = "--strict" in sys.argv[1:]
    root = repository_root()

    pinned = pinned_version(root)
    if pinned is None:
        path = root / "rust-toolchain.toml"
        why = "does not name an exact version" if path.is_file() else "is missing"
        print(
            f"toolchain check FAILED: rust-toolchain.toml {why}.\n"
            f"  CI and every session must agree on one compiler, or a lint that "
            f"fires in one and not the other turns main red on a change nobody "
            f"made. Add:\n\n"
            f'    [toolchain]\n    channel = "1.98.0"\n',
            file=sys.stderr,
        )
        return 1

    offenders = floating_workflows(root)
    if offenders:
        print(
            f"toolchain check FAILED: {len(offenders)} CI line(s) select a "
            f"toolchain, which wins over rust-toolchain.toml ({pinned}):",
            file=sys.stderr,
        )
        for offender in offenders:
            print(f"  {offender}", file=sys.stderr)
        print(
            "  Drop the selection and let the file decide; `rustup show` installs "
            "what it names.",
            file=sys.stderr,
        )
        return 1

    msrv = declared_msrv(root)
    if msrv is not None and as_tuple(msrv) < as_tuple(pinned)[: len(as_tuple(msrv))]:
        print(
            f"toolchain check FAILED: Cargo.toml claims rust-version = "
            f'"{msrv}" but rust-toolchain.toml pins {pinned}.\n'
            f"  Nothing ever builds this workspace on {msrv}, so the claim is "
            f"untested -- it becomes false the first time anyone uses a newer\n"
            f"  feature, and no gate here would notice. Either set rust-version "
            f"to match the pin, or add a CI job that checks on {msrv}.",
            file=sys.stderr,
        )
        return 1

    mise_line = mise_pins_rust(root)
    if mise_line is not None:
        print(
            f"toolchain check FAILED: mise.toml:{mise_line} names rust, and mise "
            f"exports RUSTUP_TOOLCHAIN from it,\n"
            f"  which beats rust-toolchain.toml ({pinned}) in every shell in this "
            f"repository. Delete the line: the pin is rust-toolchain.toml's.",
            file=sys.stderr,
        )
        return 1

    python = python_problems(root)
    if python:
        print(
            f"toolchain check FAILED: {len(python)} CI Python problem(s). "
            f"mise.toml pins the interpreter the checks run on, and CI must "
            f"use it:",
            file=sys.stderr,
        )
        for problem in python:
            print(f"  {problem}", file=sys.stderr)
        return 1

    override = os.environ.get("RUSTUP_TOOLCHAIN")
    skewed = bool(override) and not override.startswith(pinned)
    if skewed:
        report_environment_skew(pinned)
        if strict:
            return 1

    print(f"toolchain check passed (pinned to {pinned}).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
