#!/usr/bin/env python3
"""Self-test for issue #418: 30s is not enough for the landed-check.

#406 taught `issue-land.sh` to poll `origin/main` for the landed commits
rather than checking once, because `gh pr merge` returns as soon as GitHub
*accepts* the merge and replication can lag a few seconds behind that. The
poll's ceiling, `POSTIO_LANDED_TIMEOUT`, defaulted to 30s -- and recurred on
PR #417: a ten-commit rebase merge took longer than that to replicate, and
the script printed "MERGE DID NOT LAND" for work that was, in fact, landed.

This reproduces the same shape of lag as #406's own test
(`test-issue-land-lagging-ref.py`), but past the *old* 30s default -- 50s --
to prove the default itself, not just the polling mechanism, is now wide
enough. `POSTIO_LANDED_TIMEOUT` is deliberately left unset: this is a test of
what the script does with nothing overridden.

Usage: scripts/tests/test-issue-land-timeout-floor.py
Exit status: 0 the lagging merge was accepted, 1 otherwise.
"""

from __future__ import annotations

import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "lib"))

import patience  # noqa: E402  -- enabled by the sys.path line above
import fixture_toolchain  # noqa: E402

HERE = Path(__file__).resolve().parent.parent
REPO_ROOT = HERE.parent
ISSUE_LAND = HERE / "issue-land.sh"
WAIT_FOR_CHECKS = HERE / "wait-for-checks.sh"
CI_EXPECTED_WORKFLOWS = HERE / "checks" / "ci-expected-workflows.py"
SANDBOXES = REPO_ROOT / "target" / "tmp"
SANDBOXES.mkdir(parents=True, exist_ok=True)

STUB_CHECKS = [
    "check-crate-boundaries.py",
    "check-no-personal-data.py",
    "check-no-silent-tracking.py",
    "check-toolchain-pinned.py",
    "check-no-gtk-init-in-unit-tests.py",
    "check-runtime-crossings.py",
]

FAILURES: list[str] = []

FIXTURE_CI_YML = "name: CI\non:\n  workflow_dispatch:\n"

GH_STUB_LAGGING = """#!/usr/bin/env bash
if [ "$1" = "--version" ]; then echo "gh version 2.98.0 (2026-01-01)"; exit 0; fi
printf '%s\\n' "$*" >> "$STUB_DIR/calls"
if [ "$1" = "pr" ] && [ "$2" = "view" ]; then
    printf '%s' "$*" | grep -q -- "--json state" && { echo "OPEN"; exit 0; }
    printf '%s' "$*" | grep -q -- "--json url" && { echo "https://example.com/pull/1"; exit 0; }
    printf '%s' "$*" | grep -q -- "--json number" && { echo "1"; exit 0; }
    exit 0
fi
if [ "$1" = "pr" ] && [ "$2" = "checks" ]; then echo "[]"; exit 0; fi
if [ "$1" = "pr" ] && [ "$2" = "merge" ]; then
    now=$(cat "$STUB_DIR/clock")
    printf '%s\\n' "$((now + 50))" > "$STUB_DIR/push_at"
    echo "Merged"
    exit 0
fi
exit 0
"""

DATE_STUB = """#!/usr/bin/env bash
if [ "$1" = "+%s" ]; then
    cat "$STUB_DIR/clock"
    exit 0
fi
exec REAL_DATE "$@"
"""

SLEEP_STUB = """#!/usr/bin/env bash
now=$(cat "$STUB_DIR/clock")
inc="${1%%.*}"
[ -n "$inc" ] || inc=1
now=$((now + inc))
printf '%s\\n' "$now" > "$STUB_DIR/clock"
if [ -f "$STUB_DIR/push_at" ] && [ ! -f "$STUB_DIR/pushed" ]; then
    target=$(cat "$STUB_DIR/push_at")
    if [ "$now" -ge "$target" ]; then
        touch "$STUB_DIR/pushed"
        REAL_GIT -C "$REPO_DIR" push -q "$ORIGIN" "HEAD:refs/heads/main" >/dev/null 2>&1 || true
    fi
fi
exit 0
"""


def build_sandbox(root: Path) -> None:
    fixture_toolchain.write(root)
    (root / "Cargo.toml").write_text(
        '[workspace]\nmembers = ["dummy"]\nresolver = "2"\n', encoding="utf-8"
    )
    dummy = root / "dummy" / "src"
    dummy.mkdir(parents=True)
    (root / "dummy" / "Cargo.toml").write_text(
        '[package]\nname = "dummy"\nversion = "0.1.0"\nedition = "2021"\n',
        encoding="utf-8",
    )
    (dummy / "lib.rs").write_text("pub fn x() {}\n", encoding="utf-8")
    workflows = root / ".github" / "workflows"
    workflows.mkdir(parents=True)
    (workflows / "ci.yml").write_text(FIXTURE_CI_YML, encoding="utf-8")
    scripts = root / "scripts"
    scripts.mkdir()
    (scripts / "checks").mkdir()
    shutil.copy(HERE / "check.sh", scripts / "check.sh")
    (scripts / "check.sh").chmod(0o755)
    shutil.copytree(HERE / "lib", scripts / "lib")
    for source in (ISSUE_LAND, WAIT_FOR_CHECKS, CI_EXPECTED_WORKFLOWS):
        into = scripts / "checks" if source.parent.name == "checks" else scripts
        shutil.copy(source, into / source.name)
        (into / source.name).chmod(0o755)
    for name in STUB_CHECKS:
        (scripts / "checks" / name).write_text(
            "#!/usr/bin/env python3\nraise SystemExit(0)\n", encoding="utf-8"
        )
        (scripts / "checks" / name).chmod(0o755)


def git(*args: str, cwd: Path) -> subprocess.CompletedProcess[bytes]:
    return subprocess.run(
        ["git", "-c", "user.email=test@example.com", "-c", "user.name=Test", *args],
        cwd=cwd, check=True, capture_output=True,
    )


def main() -> int:
    if shutil.which("cargo") is None:
        print("skip: no cargo on PATH", file=sys.stderr)
        return 0

    with tempfile.TemporaryDirectory(dir=SANDBOXES) as directory:
        base = Path(directory)
        root = base / "repo"
        origin = base / "origin.git"
        stub_dir = base / "stub"
        (stub_dir / "bin").mkdir(parents=True)
        real_date = shutil.which("date")
        real_git = shutil.which("git")
        assert real_date and real_git, "date and git must be on PATH"
        (stub_dir / "bin" / "gh").write_text(GH_STUB_LAGGING, encoding="utf-8")
        (stub_dir / "bin" / "gh").chmod(0o755)
        (stub_dir / "bin" / "date").write_text(
            DATE_STUB.replace("REAL_DATE", real_date), encoding="utf-8"
        )
        (stub_dir / "bin" / "date").chmod(0o755)
        (stub_dir / "bin" / "sleep").write_text(
            SLEEP_STUB.replace("REAL_GIT", real_git), encoding="utf-8"
        )
        (stub_dir / "bin" / "sleep").chmod(0o755)
        (stub_dir / "clock").write_text("1700000000\n", encoding="utf-8")
        (stub_dir / "calls").write_text("", encoding="utf-8")

        subprocess.run(["git", "init", "-q", "--bare", "-b", "main", str(origin)], check=True)
        root.mkdir()
        build_sandbox(root)
        git("init", "-q", "-b", "main", cwd=root)
        git("config", "user.email", "test@example.com", cwd=root)
        git("config", "user.name", "Test", cwd=root)
        git("add", "-A", cwd=root)
        git("commit", "-q", "-m", "init", cwd=root)
        git("remote", "add", "origin", str(origin), cwd=root)
        git("push", "-q", "origin", "main", cwd=root)
        git("checkout", "-q", "-b", "batch/418-x", cwd=root)
        (root / "dummy" / "src" / "extra.rs").write_text("// nothing\n", encoding="utf-8")

        environment = dict(os.environ)
        environment.pop("RUSTUP_TOOLCHAIN", None)
        environment.pop("POSTIO_LANDED_TIMEOUT", None)
        environment["CARGO_TARGET_DIR"] = str(base / "target")
        environment["GIT_CONFIG_GLOBAL"] = "/dev/null"
        environment["GIT_CONFIG_SYSTEM"] = "/dev/null"
        environment["PATH"] = f"{stub_dir / 'bin'}:{environment['PATH']}"
        environment["STUB_DIR"] = str(stub_dir)
        environment["ORIGIN"] = str(origin)
        environment["REPO_DIR"] = str(root)
        environment["POSTIO_LAND_WATCHDOG_SECONDS"] = "0"
        environment["POSTIO_CHECKS_GRACE"] = "0"
        environment["POSTIO_CHECKS_POLL"] = "1"
        result = patience.run(
            ["bash", "scripts/issue-land.sh", "-m", "feat(dummy): add a file"],
            cwd=root, env=environment, capture_output=True, text=True, timeout=180,
        )

        landed = git("log", "origin/main", "--format=%s", cwd=root).stdout.decode()
        remotes = git("ls-remote", "--heads", "origin", cwd=root).stdout.decode()
        final_clock = int((stub_dir / "clock").read_text(encoding="utf-8").strip())
        push_at = int((stub_dir / "push_at").read_text(encoding="utf-8").strip())
        waited = final_clock - (push_at - 50)

        if waited < 50:
            FAILURES.append(
                f"#418: fake clock only advanced {waited}s after merge; expected >= 50s"
            )

        if result.returncode != 0:
            FAILURES.append(
                "#418: a merge that landed 50s late -- past the old 30s "
                f"default -- was reported as one that did not land:\n"
                f"{result.stdout}\n{result.stderr}"
            )
        if "MERGE DID NOT LAND" in result.stderr:
            FAILURES.append(
                "#418: the default landed-check timeout is still too short "
                f"for a merge that replicates in 50s:\n{result.stderr}"
            )
        if "merged." not in result.stdout:
            FAILURES.append(f"the landing never reported success:\n{result.stdout}")
        if "feat(dummy): add a file" not in landed:
            FAILURES.append(
                f"origin/main never got the commit even after the script "
                f"returned:\n{landed}"
            )
        if "batch/418-x" in remotes:
            FAILURES.append(
                "a landing that succeeded should still delete the remote branch"
            )

    for failure in FAILURES:
        print(f"FAIL {failure}", file=sys.stderr)
    if FAILURES:
        print(f"\n{len(FAILURES)} case(s) failed.", file=sys.stderr)
        return 1
    print("issue-land timeout-floor self-test passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
