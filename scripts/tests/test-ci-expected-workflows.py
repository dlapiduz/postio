#!/usr/bin/env python3
"""Self-test for scripts/checks/ci-expected-workflows.py.

The predicate it implements decides whether `issue-land.sh` is allowed to
merge without seeing a check, so a wrong answer in one direction wastes a
re-run and in the other merges code CI never looked at (#139, #131). Both
directions are exercised here, against synthetic workflow trees in a temp
dir and against this repository's real `.github/workflows` and `.woodpecker`.

The last case is #135 verbatim in shape: a multi-crate Rust change that the
old `gh pr checks` heuristic called "prose-only" and merged unchecked.

Usage: scripts/tests/test-ci-expected-workflows.py
Exit status: 0 all cases behaved, 1 otherwise.
"""

from __future__ import annotations

import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
REPO = HERE.parent
SCRIPT = HERE / "checks" / "ci-expected-workflows.py"

FAILURES: list[str] = []

CI = """\
name: CI
on:
  push:
    branches: [main]
    paths-ignore: &prose
      - '*.md'
      - '.claude/**'
      - 'docs/PRODUCT.md'
  pull_request:
    paths-ignore: *prose
  workflow_dispatch:

jobs:
  build:
    runs-on: ubuntu-latest
"""

HOOKS = """\
name: Hooks
on:
  push:
    paths:
      - '.claude/hooks/**'
      - '.github/workflows/hooks.yml'
  pull_request:
    paths:
      - '.claude/hooks/**'
      - '.github/workflows/hooks.yml'
"""

RELEASE = """\
name: Release
on:
  push:
    tags: ["v*"]
  workflow_dispatch:
"""

ALWAYS = """\
name: Always
on:
  pull_request:
"""


def run(workflows: dict[str, str], paths: list[str], *, base: str = "main"):
    """Run the script against a throwaway workflow directory."""
    with tempfile.TemporaryDirectory() as tmp:
        wf = Path(tmp) / ".github" / "workflows"
        wf.mkdir(parents=True)
        for filename, body in workflows.items():
            (wf / filename).write_text(body, encoding="utf-8")
        return subprocess.run(
            [
                sys.executable,
                str(SCRIPT),
                "--workflows",
                str(wf),
                "--base",
                base,
                *paths,
            ],
            capture_output=True,
            text=True,
            stdin=subprocess.DEVNULL,
        )


def run_wp(pipelines: dict[str, str], paths: list[str], *, base: str = "main"):
    """Run the script against a throwaway `.woodpecker` directory only."""
    with tempfile.TemporaryDirectory() as tmp:
        wp = Path(tmp) / ".woodpecker"
        wp.mkdir()
        for filename, body in pipelines.items():
            (wp / filename).write_text(body, encoding="utf-8")
        return subprocess.run(
            [sys.executable, str(SCRIPT), "--woodpecker", str(wp), "--base", base, *paths],
            capture_output=True,
            text=True,
            stdin=subprocess.DEVNULL,
        )


def wp_case(
    label: str,
    *,
    pipelines: dict[str, str],
    paths: list[str],
    expected: list[str],
    base: str = "main",
) -> None:
    """`expected` is the commit-status contexts that should report, in file order."""
    proc = run_wp(pipelines, paths, base=base)
    if proc.returncode == 2:
        FAILURES.append(f"{label}: the script errored\n{proc.stderr}")
        return
    got = [line for line in proc.stdout.splitlines() if line.strip()]
    if got != expected:
        FAILURES.append(f"{label}: expected {expected}, got {got}")
        return
    if proc.returncode != (0 if expected else 1):
        FAILURES.append(f"{label}: expected exit {0 if expected else 1}, got {proc.returncode}")


WP_PR = """\
when:
  - event: pull_request
  - event: push
    branch: [main, "gh-readonly-queue/**"]
  # A manual run names what it runs.
  - event: manual
    evaluate: 'WORKFLOW == "ci"'

steps:
  - name: rust
    image: bash
    commands:
      - scripts/woodpecker/run.sh rust
"""

WP_CRON = """\
when:
  - event: cron
    cron: nightly
  - event: push
    branch: main
  - event: manual
    evaluate: 'WORKFLOW == "nightly"'
"""

WP_HOOKS = """\
when:
  - event: [pull_request, push]
    branch: [main, "gh-readonly-queue/**"]
    path:
      - ".claude/hooks/**"
      - ".woodpecker/hooks.yaml"
"""

WP_PAGES = """\
when:
  - event: [push, pull_request]
    path:
      include:
        - "site/**"
      exclude:
        - "site/drafts/**"
"""


def woodpecker_cases() -> None:
    every = {"hooks.yaml": WP_HOOKS, "nightly.yaml": WP_CRON, "rust.yaml": WP_PR}
    wp_case(
        "a pull_request pipeline reports under ci/woodpecker/<file>",
        pipelines=every,
        paths=["crates/postio-core/src/lib.rs"],
        expected=["ci/woodpecker/rust"],
    )
    wp_case(
        "cron, push-to-main and WORKFLOW-gated manual runs never report on a pull request",
        pipelines={"nightly.yaml": WP_CRON},
        paths=["crates/postio-core/src/lib.rs"],
        expected=[],
    )
    wp_case(
        "a path filter lets in its own files",
        pipelines=every,
        paths=[".claude/hooks/guard-shared-tree.py"],
        expected=["ci/woodpecker/hooks", "ci/woodpecker/rust"],
    )
    wp_case(
        "a path filter keeps everything else out",
        pipelines={"hooks.yaml": WP_HOOKS},
        paths=["README.md"],
        expected=[],
    )
    wp_case(
        "a branch filter is matched against the pull request's base",
        pipelines={"hooks.yaml": WP_HOOKS},
        paths=[".claude/hooks/x.py"],
        expected=[],
        base="release",
    )
    wp_case(
        "path include/exclude: an included file that is not excluded reports",
        pipelines={"pages.yaml": WP_PAGES},
        paths=["site/drafts/a.html", "site/index.html"],
        expected=["ci/woodpecker/pages"],
    )
    wp_case(
        "path include/exclude: every file excluded keeps it out",
        pipelines={"pages.yaml": WP_PAGES},
        paths=["site/drafts/a.html"],
        expected=[],
    )
    wp_case(
        "a pipeline with no when runs on every event",
        pipelines={"plain.yaml": "steps:\n  - name: x\n    image: bash\n"},
        paths=["README.md"],
        expected=["ci/woodpecker/plain"],
    )
    wp_case(
        "a single-mapping when is one constraint",
        pipelines={"one.yaml": "when:\n  event: pull_request\n  branch: main\n"},
        paths=["README.md"],
        expected=["ci/woodpecker/one"],
    )
    wp_case(
        "an empty diff reports nothing",
        pipelines=every,
        paths=[],
        expected=[],
    )


def case(
    label: str,
    *,
    workflows: dict[str, str],
    paths: list[str],
    expected: list[str],
    base: str = "main",
) -> None:
    """`expected` is the workflow names that should run, in file order."""
    proc = run(workflows, paths, base=base)
    if proc.returncode == 2:
        FAILURES.append(f"{label}: the script errored\n{proc.stderr}")
        return
    got = [line for line in proc.stdout.splitlines() if line.strip()]
    if got != expected:
        FAILURES.append(f"{label}: expected {expected}, got {got}")
        return
    want_status = 0 if expected else 1
    if proc.returncode != want_status:
        FAILURES.append(
            f"{label}: expected exit {want_status}, got {proc.returncode}"
        )


def main() -> int:
    if not SCRIPT.exists():
        print(f"missing {SCRIPT}", file=sys.stderr)
        return 1

    all_three = {"ci.yml": CI, "hooks.yml": HOOKS, "release.yml": RELEASE}

    case(
        "a Rust change is not prose and must be waited for",
        workflows=all_three,
        paths=["crates/postio-core/src/lib.rs"],
        expected=["CI"],
    )
    case(
        "an ignored file on its own schedules nothing",
        workflows=all_three,
        paths=["README.md"],
        expected=[],
    )
    case(
        "an alias to an anchored ignore list is resolved, not skipped",
        workflows={"ci.yml": CI},
        paths=["docs/PRODUCT.md"],
        expected=[],
    )
    case(
        "one non-ignored file among ignored ones still runs CI",
        workflows=all_three,
        paths=["README.md", "docs/PRODUCT.md", "crates/postio-gtk/src/list.rs"],
        expected=["CI"],
    )
    case(
        "a positive paths filter matches its own directory",
        workflows=all_three,
        paths=[".claude/hooks/guard-shared-tree.py"],
        expected=["Hooks"],
    )
    case(
        "a positive paths filter ignores everything else",
        workflows={"hooks.yml": HOOKS},
        paths=["crates/postio-core/src/lib.rs"],
        expected=[],
    )
    case(
        "a tags-only workflow never runs on a pull request",
        workflows={"release.yml": RELEASE},
        paths=["crates/postio-core/src/lib.rs", "README.md"],
        expected=[],
    )
    case(
        "a pull_request trigger with no filters always runs",
        workflows={"always.yml": ALWAYS},
        paths=["README.md"],
        expected=["Always"],
    )
    case(
        "two workflows can both be expected",
        workflows=all_three,
        paths=[".claude/hooks/guard-shared-tree.py", "crates/postio-core/src/x.rs"],
        expected=["CI", "Hooks"],
    )
    case(
        "an empty diff schedules nothing",
        workflows=all_three,
        paths=[],
        expected=[],
    )

    star = """\
name: Star
on:
  pull_request:
    paths-ignore:
      - '*.md'
"""
    case(
        "* does not cross a slash",
        workflows={"star.yml": star},
        paths=["docs/notes.md"],
        expected=["Star"],
    )
    case(
        "* matches at the top level",
        workflows={"star.yml": star},
        paths=["README.md"],
        expected=[],
    )

    doublestar = """\
name: DoubleStar
on:
  pull_request:
    paths-ignore:
      - 'docs/**'
"""
    case(
        "** crosses slashes",
        workflows={"ds.yml": doublestar},
        paths=["docs/decisions/0004-body.md"],
        expected=[],
    )

    negated = """\
name: Negated
on:
  pull_request:
    paths-ignore:
      - 'docs/**'
      - '!docs/keybindings.md'
"""
    case(
        "a later ! pattern rescues a path an earlier one ignored",
        workflows={"neg.yml": negated},
        paths=["docs/keybindings.md"],
        expected=["Negated"],
    )
    case(
        "a ! pattern does not rescue its siblings",
        workflows={"neg.yml": negated},
        paths=["docs/ARCHITECTURE.md"],
        expected=[],
    )

    branched = """\
name: Branched
on:
  pull_request:
    branches: [release]
"""
    case(
        "a base-branch filter that does not match keeps the workflow out",
        workflows={"br.yml": branched},
        paths=["crates/postio-core/src/lib.rs"],
        expected=[],
    )
    case(
        "a base-branch filter that matches lets it in",
        workflows={"br.yml": branched},
        paths=["crates/postio-core/src/lib.rs"],
        expected=["Branched"],
        base="release",
    )

    woodpecker_cases()

    real_wp = REPO / ".woodpecker"
    if real_wp.is_dir():
        def real(paths: list[str]) -> list[str]:
            proc = subprocess.run(
                [sys.executable, str(SCRIPT), "--woodpecker", str(real_wp), *paths],
                capture_output=True,
                text=True,
                stdin=subprocess.DEVNULL,
            )
            return [line for line in proc.stdout.splitlines() if line.strip()]

        rust = real(["crates/postio-core/src/command.rs", "crates/postio-gtk/src/reader.rs"])
        for context in ("ci/woodpecker/checks", "ci/woodpecker/rust", "ci/woodpecker/storyboards"):
            if context not in rust:
                FAILURES.append(f"a Rust change against the real .woodpecker must expect {context}, got {rust}")
        for never in ("ci/woodpecker/nightly", "ci/woodpecker/release-plan", "ci/woodpecker/hooks"):
            if never in rust:
                FAILURES.append(f"a Rust pull request must not expect {never}, got {rust}")
        hooks = real([".claude/hooks/guard-shared-tree.py"])
        if "ci/woodpecker/hooks" not in hooks:
            FAILURES.append(f"a hooks change against the real .woodpecker must expect ci/woodpecker/hooks, got {hooks}")

    real = REPO / ".github" / "workflows"
    if real.is_dir():
        proc = subprocess.run(
            [
                sys.executable,
                str(SCRIPT),
                "--workflows",
                str(real),
                "--base",
                "main",
                "crates/postio-core/src/command.rs",
                "crates/postio-gtk/src/reader.rs",
                "crates/postio-storage/src/lib.rs",
            ],
            capture_output=True,
            text=True,
            stdin=subprocess.DEVNULL,
        )
        if proc.returncode != 0 or "CI" not in proc.stdout:
            FAILURES.append(
                "a five-crate change against the real workflows must expect "
                "CI -- #135 was exactly this change called prose and merged "
                f"unchecked (exit {proc.returncode}, stdout {proc.stdout!r})"
            )
        prose = subprocess.run(
            [
                sys.executable,
                str(SCRIPT),
                "--workflows",
                str(real),
                "--base",
                "main",
                "README.md",
                "docs/archive/engineering-notes.md",
            ],
            capture_output=True,
            text=True,
            stdin=subprocess.DEVNULL,
        )
        scheduled = sorted(prose.stdout.split("\n")) if prose.returncode == 0 else []
        scheduled = [name for name in scheduled if name]
        if scheduled != ["CI", "Full suite on request", "PR title"]:
            FAILURES.append(
                "a prose-only change against the real workflows must schedule "
                f"CI, Full suite on request and PR title, whose expensive jobs then skip "
                f"themselves (exit {prose.returncode}, stdout {prose.stdout!r})"
            )

    for failure in FAILURES:
        print(f"FAIL {failure}", file=sys.stderr)
    if FAILURES:
        print(f"\n{len(FAILURES)} case(s) failed.", file=sys.stderr)
        return 1
    print("ci-expected-workflows self-test passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
