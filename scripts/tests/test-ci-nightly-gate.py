#!/usr/bin/env python3
"""Self-test for scripts/ci-nightly-gate.sh, the `Nightly is green` check.

The label is read from the API, not the event: a label added after the push is
not in the event's payload, and a re-run replays that payload, so a gate that
read it could only be cleared by closing and reopening the pull request.

Usage: scripts/tests/test-ci-nightly-gate.py
Exit status: 0 all cases behaved, 1 otherwise.
"""

from __future__ import annotations

import os
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(HERE / "lib"))
import patience  # noqa: E402  -- enabled by the sys.path line above

SCRIPT = HERE / "ci-nightly-gate.sh"
SANDBOXES = HERE.parent / "target" / "tmp"
SANDBOXES.mkdir(parents=True, exist_ok=True)
RED_RUN = "https://github.com/example/postio/actions/runs/1"

FAILURES: list[str] = []

GH_STUB = """#!/usr/bin/env bash
printf '%s\\n' "$*" >> "$STUB_DIR/calls"
[ -f "$STUB_DIR/broken" ] && { echo "HTTP 502" >&2; exit 1; }
cat "$STUB_DIR/labels"
"""


def case(name: str, condition: bool, detail: str) -> None:
    print(f"{'ok   ' if condition else 'FAIL '} {name}")
    if not condition:
        FAILURES.append(f"{name}: {detail}")


def gate(base: Path, *, green: bool, event: str, labels: list[str], broken: bool = False):
    stub = base / "stub"
    (stub / "bin").mkdir(parents=True)
    gh = stub / "bin" / "gh"
    gh.write_text(GH_STUB, encoding="utf-8")
    gh.chmod(0o755)
    (stub / "labels").write_text("".join(f"{label}\n" for label in labels), encoding="utf-8")
    (stub / "calls").write_text("", encoding="utf-8")
    if broken:
        (stub / "broken").write_text("", encoding="utf-8")
    environment = dict(os.environ)
    environment.update({
        "PATH": f"{stub / 'bin'}:{environment['PATH']}",
        "STUB_DIR": str(stub),
        "GREEN": "true" if green else "false",
        "URL": RED_RUN,
        "EVENT": event,
        "PR": "42" if event == "pull_request" else "",
        "MERGE_GROUP_REF": "refs/heads/gh-readonly-queue/main/pr-42-0a1b2c" if event == "merge_group" else "",
        "GITHUB_REPOSITORY": "example/postio",
    })
    result = patience.run(["bash", str(SCRIPT)], env=environment,
                          capture_output=True, text=True, timeout=30)
    calls = (stub / "calls").read_text(encoding="utf-8")
    return result, result.stdout + result.stderr, calls


def main() -> int:
    with tempfile.TemporaryDirectory(dir=SANDBOXES) as directory:
        base = Path(directory)

        result, output, _ = gate(base / "green", green=True, event="pull_request", labels=[])
        case("a green main lets a pull request through", result.returncode == 0, output)

        result, output, _ = gate(base / "push", green=False, event="push", labels=[])
        case("main's own run is not locked", result.returncode == 0, output)

        result, output, calls = gate(base / "fixes", green=False, event="pull_request",
                                     labels=["interactions-unreviewed", "fixes-nightly"])
        case("a red main lets through the pull request labelled fixes-nightly now",
             result.returncode == 0, output)
        case("and it asked the API for that pull request's labels",
             "repos/example/postio/pulls/42" in calls, f"calls: {calls!r}")

        result, output, _ = gate(base / "locked", green=False, event="pull_request",
                                 labels=["interactions-unreviewed"])
        case("a red main locks any other pull request", result.returncode == 1, output)
        case("the lock names the red run", RED_RUN in output, output)
        case("and says a label and a re-run clear it",
             "--add-label fixes-nightly" in output and "re-run" in output, output)

        result, output, _ = gate(base / "near", green=False, event="pull_request",
                                 labels=["fixes-nightly-maybe"])
        case("a label that only starts with fixes-nightly does not count",
             result.returncode == 1, output)

        result, output, _ = gate(base / "broken", green=False, event="pull_request",
                                 labels=["fixes-nightly"], broken=True)
        case("labels that cannot be read lock it", result.returncode == 1, output)
        case("and say so", "could not read" in output, output)

        result, output, _ = gate(base / "queue", green=False, event="merge_group", labels=[])
        case("a red main locks a merge group too", result.returncode == 1, output)

        result, output, calls = gate(base / "queue-fix", green=False, event="merge_group",
                                     labels=["fixes-nightly"])
        case("a merge group whose pull request fixes main goes through",
             result.returncode == 0, output)
        case("and its pull request is read from the queue's ref",
             "repos/example/postio/pulls/42" in calls, f"calls: {calls!r}")

    for failure in FAILURES:
        print(f"FAIL: {failure}", file=sys.stderr)
    if FAILURES:
        print(f"\n{len(FAILURES)} case(s) failed.", file=sys.stderr)
        return 1
    print("ci-nightly-gate self-test passed.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
