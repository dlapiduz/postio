#!/usr/bin/env python3
"""Self-test for scripts/issue-closed.sh: a closed issue sheds its claim labels.

With auto-merge `issue-land.sh` returns before GitHub closes the issue, the
reaper drops the claim lock, and `issue-release.sh --stale` walks only locks,
so nothing removed `in-progress` or `ready` from a merged issue: six in two
days still wore them. A Woodpecker cron now runs the cleanup on every closed
issue still claimed.

Cases:
  * closed, wearing in-progress and ready -> both removed, other labels kept;
  * closed, wearing neither               -> no edit at all;
  * open again (reopened before the job)  -> no edit: the claim may be live;
  * the `issue-closed` cron runs the script on each closed, claimed issue.

Usage: scripts/tests/test-issue-closed.py
Exit status: 0 all cases behaved, 1 otherwise.
"""

from __future__ import annotations

import os
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "lib"))

import patience  # noqa: E402  -- enabled by the sys.path line above

HERE = Path(__file__).resolve().parent.parent
SCRIPT = HERE / "issue-closed.sh"
PIPELINE = HERE.parent / ".woodpecker" / "issue-closed.yaml"
JOB = HERE / "woodpecker" / "jobs" / "issue-closed.sh"

GH_STUB = """#!/usr/bin/env bash
if [ "$1" = "--version" ]; then echo "gh version 2.98.0 (2026-01-01)"; exit 0; fi
echo "$*" >> "$GH_LOG"
if [ "$1" = "issue" ] && [ "$2" = "view" ]; then
    echo "$ISSUE_STATE $ISSUE_LABELS"
    exit 0
fi
if [ "$1" = "issue" ] && [ "$2" = "edit" ]; then exit 0; fi
exit 1
"""

FAILURES: list[str] = []


def case(name: str, condition: bool, detail: str) -> None:
    if condition:
        print(f"ok    {name}")
    else:
        FAILURES.append(f"{name}: {detail}")


def run(base: Path, state: str, labels: str) -> tuple[subprocess.CompletedProcess, list[str]]:
    log = base / f"gh-{state}-{labels or 'none'}.log"
    log.write_text("", encoding="utf-8")
    environment = dict(os.environ)
    environment["PATH"] = f"{base / 'bin'}:{environment['PATH']}"
    environment["GH_LOG"] = str(log)
    environment["ISSUE_STATE"] = state
    environment["ISSUE_LABELS"] = labels
    result = patience.run(
        ["bash", str(SCRIPT), "42"],
        env=environment,
        capture_output=True,
        text=True,
        timeout=60,
    )
    edits = [line for line in log.read_text(encoding="utf-8").splitlines()
             if line.startswith("issue edit")]
    return result, edits


def main() -> int:
    with tempfile.TemporaryDirectory() as raw:
        base = Path(raw)
        (base / "bin").mkdir()
        gh = base / "bin" / "gh"
        gh.write_text(GH_STUB, encoding="utf-8")
        gh.chmod(0o755)

        result, edits = run(base, "CLOSED", "area:integration,ready,in-progress,p2")
        out = result.stdout + result.stderr
        case(
            "a closed issue loses in-progress and its queue label, and keeps the rest",
            result.returncode == 0
            and len(edits) == 1
            and "--remove-label in-progress" in edits[0]
            and "--remove-label ready" in edits[0]
            and "p2" not in edits[0]
            and "area:integration" not in edits[0],
            f"exit {result.returncode}, edits {edits}:\n{out}",
        )

        result, edits = run(base, "CLOSED", "chore,p2")
        case(
            "a closed issue wearing no claim label is not edited",
            result.returncode == 0 and edits == [],
            f"exit {result.returncode}, edits {edits}:\n{result.stdout}{result.stderr}",
        )

        result, edits = run(base, "OPEN", "ready,in-progress")
        case(
            "an issue reopened before the job ran keeps its claim",
            result.returncode == 0 and edits == [],
            f"exit {result.returncode}, edits {edits}:\n{result.stdout}{result.stderr}",
        )

    pipeline = PIPELINE.read_text(encoding="utf-8") if PIPELINE.exists() else ""
    job = JOB.read_text(encoding="utf-8") if JOB.exists() else ""
    calls = [
        line for line in job.splitlines()
        if not line.lstrip().startswith("#") and "scripts/issue-closed.sh" in line
    ]
    case(
        "the issue-closed cron runs the script on each closed, claimed issue",
        "cron: issue-closed" in pipeline
        and "scripts/woodpecker/run.sh issue-closed" in pipeline
        and bool(calls),
        f"{PIPELINE} must run on the issue-closed cron and {JOB} must call scripts/issue-closed.sh",
    )

    if FAILURES:
        print(f"\n{len(FAILURES)} case(s) failed:", file=sys.stderr)
        for failure in FAILURES:
            print(f"- {failure}", file=sys.stderr)
        return 1
    print("issue-closed label check passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
