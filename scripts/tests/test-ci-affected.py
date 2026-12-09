#!/usr/bin/env python3
"""Self-test for scripts/ci-affected.py, which turns a PR's changed files into
the tests CI runs on it (ADR 0051).

The selection fails in two directions. Too little, and a change merges with
the suite that would have caught it never run: that is how `main`'s nightly
went red seven times in a day. Too much, and every PR pays for the whole
workspace. So the cases are the shapes of change that land most: a change to
the core every crate depends on, a GTK-only change, a docs-only change, and
a lockfile bump, plus the fail-safe edges (an unknown path, an empty list).

The workspaces here are built in a sandbox with a graph of their own, so a
case proves the answer is derived from the manifests, not remembered.

Usage: scripts/tests/test-ci-affected.py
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
SCRIPT = ROOT / "scripts" / "ci-affected.py"
FAILURES: list[str] = []

GRAPH = {
    "postio-workspace-hack": [],
    "postio-core": [],
    "postio-config": ["postio-core"],
    "postio-ui": ["postio-core", "postio-config"],
    "postio-storyboard": ["postio-core", "postio-ui"],
    "postio-widgets": ["postio-ui"],
    "postio-gtk": ["postio-widgets", "postio-core"],
    "postio-tui": ["postio-ui"],
    "postio-vcard": [],
}


def build(tmp: Path) -> Path:
    for name, deps in GRAPH.items():
        crate = tmp / "crates" / name
        crate.mkdir(parents=True)
        body = [f'[package]\nname = "{name}"\nversion = "0.1.0"\n', "[dependencies]"]
        body += [f"{dep}.workspace = true" for dep in deps]
        (crate / "Cargo.toml").write_text("\n".join(body) + "\n")
    return tmp


def affected(tmp: Path, files: list[str]) -> dict[str, str]:
    result = patience.run(
        [sys.executable, str(SCRIPT), "--root", str(tmp)],
        input="\n".join(files) + ("\n" if files else ""),
        capture_output=True, text=True, timeout=30,
    )
    if result.returncode != 0:
        FAILURES.append(f"exit {result.returncode} for {files}: {result.stderr}")
        return {}
    return dict(line.split("=", 1) for line in result.stdout.splitlines() if "=" in line)


def case(tmp: Path, name: str, files: list[str], **want: str) -> None:
    got = affected(tmp, files)
    wrong = {key: (value, got.get(key)) for key, value in want.items() if got.get(key) != value}
    print(f"{'ok   ' if not wrong else 'FAIL '} {name}")
    for key, (value, actual) in wrong.items():
        FAILURES.append(f"{name}: {key} want {value!r}, got {actual!r}")


def empty_selection_is_not_a_failure() -> None:
    """A GTK-only change selects no test for the tests job (`test_args=""`), and nextest fails on none."""
    job = (Path(__file__).resolve().parents[2] / "scripts/woodpecker/jobs/tests.sh").read_text()
    lines = job.splitlines()
    # A command continues onto the next line after a trailing backslash.
    commands = [
        line + (" " + lines[n + 1] if line.rstrip().endswith("\\") and n + 1 < len(lines) else "")
        for n, line in enumerate(lines)
    ]
    # Every run in the job: it selects by filter over the build's binaries, not by `$test_args`.
    runs = [line for line in commands if "cargo nextest run" in line]
    name = "the tests job's nextest lines pass on an empty selection"
    bad = [line.strip() for line in runs if "--no-tests=pass" not in line]
    print(f"{'ok   ' if runs and not bad else 'FAIL '} {name}")
    if not runs or bad:
        FAILURES.append(f"{name}: {bad or 'no nextest line found'}")


def main() -> int:
    empty_selection_is_not_a_failure()
    with tempfile.TemporaryDirectory() as raw:
        tmp = build(Path(raw))

        case(tmp, "a core change runs every crate above it, the GTK suites included",
             ["crates/postio-core/src/state.rs"],
             tests="some", filter="rdeps(=postio-core)",
             packages="postio-config postio-core postio-storyboard postio-tui postio-ui",
             gtk="yes", gtk_packages="postio-gtk postio-widgets", storyboards="no",
             test_args="-p postio-config -p postio-core -p postio-storyboard -p postio-tui -p postio-ui",
             gtk_args="-p postio-gtk -p postio-widgets")
        case(tmp, "the command registry obliges the storyboard passes",
             ["crates/postio-core/src/registry.rs"], storyboards="yes", gtk="yes")
        case(tmp, "a GTK-only change runs the GTK suites and nothing else",
             ["crates/postio-gtk/src/window.rs", "crates/postio-gtk/tests/focus_suite/rows.rs"],
             tests="some", filter="rdeps(=postio-gtk)", packages="",
             gtk="yes", gtk_packages="postio-gtk", storyboards="yes",
             test_args="", gtk_args="-p postio-gtk", doc_args="-p postio-gtk")
        case(tmp, "a widgets change reaches the app that draws with them",
             ["crates/postio-widgets/src/lib.rs"],
             filter="rdeps(=postio-widgets)", gtk_packages="postio-gtk postio-widgets")
        case(tmp, "a docs-only change runs no tests",
             ["docs/decisions/0001-x.md", "Design/a.png", "README.md"],
             tests="none", filter="", packages="", gtk="no", gtk_packages="",
             storyboards="no", test_args="", gtk_args="", doc_args="")
        case(tmp, "a generated doc a golden test reads runs that test's crate",
             ["docs/keybindings.md"],
             tests="some", filter="rdeps(=postio-ui)", gtk="yes")
        case(tmp, "Cargo.lock changes the whole workspace",
             ["Cargo.lock"],
             tests="all", filter="all()", gtk="yes",
             gtk_packages="postio-gtk postio-widgets", storyboards="yes",
             test_args="--workspace --exclude postio-gtk --exclude postio-widgets",
             gtk_args="-p postio-gtk -p postio-widgets", doc_args="--workspace")
        for whole in ("Cargo.toml", "rust-toolchain.toml", ".cargo/config.toml",
                      ".config/nextest.toml", "crates/postio-workspace-hack/Cargo.toml",
                      ".woodpecker/tests.yaml", "scripts/woodpecker/lib.sh", "scripts/test-home.sh"):
            case(tmp, f"{whole} changes the whole workspace", [whole], tests="all")
        case(tmp, "a leaf crate nothing GTK uses leaves the GTK suites alone",
             ["crates/postio-vcard/src/lib.rs"],
             tests="some", filter="rdeps(=postio-vcard)", packages="postio-vcard",
             gtk="no", storyboards="no")
        case(tmp, "two crates are a union",
             ["crates/postio-vcard/src/lib.rs", "crates/postio-tui/src/app.rs"],
             filter="rdeps(=postio-tui) | rdeps(=postio-vcard)",
             packages="postio-tui postio-vcard", gtk="no")
        case(tmp, "a storyboard runs the catalogue",
             ["storyboards/list/flag.toml"],
             tests="some", gtk="yes", gtk_packages="postio-gtk", storyboards="yes")
        case(tmp, "macOS and the tooling run no Rust tests",
             ["macos/Sources/App.swift", "scripts/issue-land.sh", "scripts/tests/test-x.py"],
             tests="none", gtk="no")
        case(tmp, "a path nobody placed runs everything", ["newdir/thing.bin"], tests="all")
        case(tmp, "a crate directory the workspace lacks runs everything",
             ["crates/postio-gone/src/lib.rs"], tests="all")
        case(tmp, "an empty list proves nothing, so everything runs", [], tests="all",
             gtk="yes", storyboards="yes")

        (tmp / "crates" / "postio-vcard" / "Cargo.toml").write_text("[package]\n")
        case(tmp, "a manifest it cannot read runs everything",
             ["crates/postio-core/src/lib.rs"], tests="all")

    if FAILURES:
        print("\n".join(["", *FAILURES]))
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
