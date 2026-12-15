#!/usr/bin/env python3
"""Self-test: cargo's test runner creates the TMPDIR it points at.

`.cargo/config.toml` sets ``TMPDIR = { value = "target/tmp", relative = true }``
to keep rustc's and the linker's scratch off the tmpfs, and nothing creates
that directory. ``tempfile`` opens a file inside ``$TMPDIR`` and reports what
the OS said, so in a fresh clone or worktree the first temp file fails with
``NotFound`` -- naming a ``.tmpXXXXXX`` nobody wrote, under a ``target/`` that
plainly exists, three directories from the config that pointed there. It reads
as a bug in whatever was just run. Issue #613.

``headless-runner.sh`` is cargo's ``runner`` on Linux, so it fronts every
binary cargo executes there -- tests, benches, examples, ``cargo run``. It must
create the directory *before* its fail-open bail-outs, or a contributor with no
compositor gets the original failure back, and it must stay fail-open: a
directory that cannot be created costs the pinning, never the run.

Usage: scripts/tests/test-tmpdir-created.py
Exit status: 0 all cases behaved, 1 otherwise.
"""

from __future__ import annotations

import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent.parent
RUNNER = SCRIPTS / "headless-runner.sh"

FAILURES: list[str] = []


def check(name: str, condition: bool, detail: str) -> None:
    if condition:
        print(f"ok: {name}")
    else:
        print(f"FAIL: {name} -- {detail}")
        FAILURES.append(name)


TRUE = shutil.which("true") or "/usr/bin/true"


def run(script: Path, tmpdir: Path) -> int:
    """Run `script` over /bin/true with TMPDIR pointed at a missing directory."""
    environment = dict(os.environ)
    environment["PATH"] = "/usr/bin:/bin"
    environment["TMPDIR"] = str(tmpdir)
    environment["POSTIO_HEADLESS"] = "0"
    environment.pop("XDG_RUNTIME_DIR", None)
    return subprocess.run(
        [str(script), TRUE],
        env=environment,
        capture_output=True,
        text=True,
    ).returncode


with tempfile.TemporaryDirectory() as raw:
    root = Path(raw)

    missing = root / "tree-a" / "target" / "tmp"
    code = run(RUNNER, missing)
    check(
        "the runner creates a missing TMPDIR",
        missing.is_dir(),
        f"{missing} still does not exist (exit {code})",
    )
    check("the runner still ran the binary", code == 0, f"exit {code}")

    blocker = root / "blocker"
    blocker.write_text("not a directory")
    code = run(RUNNER, blocker / "target" / "tmp")
    check(
        "the runner fails open when TMPDIR cannot be created",
        code == 0,
        f"a TMPDIR under a regular file stopped the run (exit {code})",
    )

if FAILURES:
    print(f"\n{len(FAILURES)} case(s) failed: {', '.join(FAILURES)}")
    sys.exit(1)
print("\ntmpdir-created check passed.")
