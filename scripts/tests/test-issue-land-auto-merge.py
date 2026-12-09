#!/usr/bin/env python3
"""Self-test for issue #167: issue-land.sh's merge step and the local worktree.

`gh pr merge --rebase --delete-branch` deletes the *local* branch too, which
makes `gh` switch the current worktree off it first -- and in this
repository's layout `main` (the PR's base) is permanently checked out in the
shared checkout, so git refuses the checkout and `gh` reports failure even
though the merge already went through on GitHub. Confirmed on #159 and #163.

The fix drops `--delete-branch` and has the script delete the *remote*
branch itself afterward, since `issue-release.sh` already deletes the local
one once the worktree it belongs to is removed.

`gh` is stubbed on PATH and logs every call it is given: the stub fails
loudly, with the real bug's own error text, if it is ever asked to
`--delete-branch` -- which is what makes this a regression test rather than
a demonstration. `git` is real throughout, including the final
`push origin --delete`, so the branch's actual removal from a real (bare,
local) remote is what this checks, not a stubbed opinion about it.

Since landings go through one combined run, only a `batch/*` branch arms
auto-merge. A lane branch is labelled `ready-for-batch` and left for
`scripts/batch-land.sh`; these cases cover both, and the flags that differ.

Usage: scripts/tests/test-issue-land-auto-merge.py
Exit status: 0 all cases behaved, 1 otherwise.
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

DELETE_BRANCH_ERROR = (
    "failed to run git: fatal: 'main' is already used by worktree at "
    "'/home/user/src/postio'"
)

GH_STUB = """#!/usr/bin/env bash
if [ "$1" = "--version" ]; then echo "gh version 2.98.0 (2026-01-01)"; exit 0; fi
printf '%s\\n' "$*" >> "$STUB_DIR/calls"
if [ "$1" = "pr" ] && [ "$2" = "view" ]; then
    if printf '%s' "$*" | grep -q -- "--json number"; then
        exit 1
    fi
    if printf '%s' "$*" | grep -q -- "--json url"; then
        echo "https://example.com/pull/1"
        exit 0
    fi
    exit 0
fi
if [ "$1" = "pr" ] && [ "$2" = "create" ]; then
    exit 0
fi
if [ "$1" = "pr" ] && [ "$2" = "checks" ]; then
    if printf '%s' "$*" | grep -q -- "--json name,bucket"; then
        echo "[]"
        exit 0
    fi
    if printf '%s' "$*" | grep -q -- "--json name"; then
        echo "[]"
        exit 0
    fi
    exit 1
fi
# The REST field PATCH sets is `allow_auto_merge`; `gh repo view --json` has
# no field for it at all (#1136), so a script asking there gets an error
# and an empty answer, and takes the watching path for ever.
if [ "$1" = "repo" ] && [ "$2" = "view" ]; then
    echo "Unknown JSON field: \"autoMergeAllowed\"" >&2
    exit 1
fi
if [ "$1" = "api" ] && printf '%s' "$*" | grep -q 'allow_auto_merge'; then
    echo "true"
    exit 0
fi
if [ "$1" = "pr" ] && [ "$2" = "merge" ]; then
    for arg in "$@"; do
        case "$arg" in
            --auto) echo "auto-merge enabled for pull request #1"; exit 0 ;;
        esac
    done
    for arg in "$@"; do
        case "$arg" in
            --delete-branch|-d)
                echo "STUB_DELETE_BRANCH_ERROR" >&2
                exit 1
                ;;
        esac
    done
    # Actually move the base, as a real rebase-merge does. #312 taught this
    # stub to stop lying: the script now verifies that the work reached
    # `main` before reporting success, so a stub that says "Merged" without
    # merging fails the very check that exists to catch a merge which did
    # not happen.
    git push -q "$ORIGIN" "HEAD:refs/heads/main" || exit 1
    echo "Merged"
    exit 0
fi
exit 0
"""

FIXTURE_CI_YML = "name: CI\non:\n  workflow_dispatch:\n"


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
        cwd=cwd,
        check=True,
        capture_output=True,
    )


def land(
    root: Path, target: Path, stub_dir: Path, origin: Path, *flags: str
) -> subprocess.CompletedProcess[str]:
    environment = dict(os.environ)
    environment.pop("RUSTUP_TOOLCHAIN", None)
    environment["CARGO_TARGET_DIR"] = str(target)
    environment["GIT_CONFIG_GLOBAL"] = "/dev/null"
    environment["GIT_CONFIG_SYSTEM"] = "/dev/null"
    environment["PATH"] = f"{stub_dir / 'bin'}:{environment['PATH']}"
    environment["STUB_DIR"] = str(stub_dir)
    environment["ORIGIN"] = str(origin)
    environment["POSTIO_CHECKS_GRACE"] = "1"
    environment["POSTIO_CHECKS_POLL"] = "1"
    environment["POSTIO_LAND_REAP"] = "0"
    return patience.run(
        ["bash", "scripts/issue-land.sh", "-m", "feat(dummy): add a file", *flags],
        cwd=root,
        env=environment,
        capture_output=True,
        text=True,
        timeout=60,
    )


def landed(
    base: Path, name: str, branch: str, *flags: str
) -> tuple[subprocess.CompletedProcess[str], str, str]:
    """Land `branch` in a sandbox of its own: the result, gh's calls, the remote's heads."""
    case = base / name
    root = case / "repo"
    origin = case / "origin.git"
    stub_dir = case / "stub"
    (stub_dir / "bin").mkdir(parents=True)
    gh = stub_dir / "bin" / "gh"
    gh.write_text(GH_STUB, encoding="utf-8")
    gh.chmod(0o755)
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
    git("checkout", "-q", "-b", branch, cwd=root)
    (root / "dummy" / "src" / "extra.rs").write_text("// nothing\n", encoding="utf-8")

    result = land(root, base / "target", stub_dir, origin, *flags)
    calls = (stub_dir / "calls").read_text(encoding="utf-8")
    heads = git("ls-remote", "--heads", "origin", cwd=root).stdout.decode()
    return result, calls, heads


def said(result: subprocess.CompletedProcess[str], calls: str) -> str:
    return (
        f"--- stdout ---\n{result.stdout}\n--- stderr ---\n{result.stderr}\n"
        f"--- gh calls ---\n{calls}"
    )


def a_batch_branch_arms_auto_merge(base: Path) -> None:
    result, calls, heads = landed(base, "batch", "batch/20261208-1")
    if result.returncode != 0:
        FAILURES.append(f"the batch landing failed:\n{said(result, calls)}")
    if "pr merge --auto --squash" not in calls:
        FAILURES.append(f"auto-merge was not armed on a batch branch:\n{calls}")
    if "ready-for-batch" in calls:
        FAILURES.append(f"a batch was queued for another batch:\n{calls}")
    if "pr checks --watch" in calls:
        FAILURES.append(f"the script still watched the checks:\n{calls}")
    if "auto-merge" not in result.stdout:
        FAILURES.append(f"the script did not say auto-merge is armed:\n{result.stdout}")
    if "merged." in result.stdout:
        FAILURES.append(f"the script claimed a merge that has not happened:\n{result.stdout}")
    if "batch/20261208-1" not in heads:
        FAILURES.append("the remote branch was deleted; GitHub deletes it on merge, and until then it is the PR")


def a_lane_branch_is_queued_for_a_batch(base: Path) -> None:
    result, calls, heads = landed(base, "lane", "issue-1-x")
    if result.returncode != 0:
        FAILURES.append(f"the lane landing failed:\n{said(result, calls)}")
    if "pr edit --add-label ready-for-batch" not in calls:
        FAILURES.append(f"a lane PR was not labelled ready-for-batch:\n{calls}")
    if "pr merge" in calls:
        FAILURES.append(f"a lane PR was merged or armed outside a batch:\n{calls}")
    if "pr checks" in calls:
        FAILURES.append(f"a lane landing waited on checks only a batch runs:\n{calls}")
    if "scripts/batch-land.sh" not in result.stdout:
        FAILURES.append(f"the script did not say what lands the PR:\n{result.stdout}")
    if "issue-1-x" not in heads:
        FAILURES.append("the lane branch was not pushed")


def no_merge_leaves_a_lane_pr_out_of_the_queue(base: Path) -> None:
    result, calls, _ = landed(base, "no-merge", "issue-1-x", "--no-merge")
    if result.returncode != 0:
        FAILURES.append(f"the --no-merge landing failed:\n{said(result, calls)}")
    if "pr create" not in calls:
        FAILURES.append(f"--no-merge opened no PR:\n{calls}")
    if "ready-for-batch" in calls or "pr merge" in calls:
        FAILURES.append(f"--no-merge queued or merged the PR:\n{calls}")


def fixes_nightly_is_queued_with_both_labels(base: Path) -> None:
    result, calls, _ = landed(base, "nightly", "issue-1-x", "--fixes-nightly")
    if result.returncode != 0:
        FAILURES.append(f"the --fixes-nightly landing failed:\n{said(result, calls)}")
    for label in ("fixes-nightly", "ready-for-batch"):
        if f"pr edit --add-label {label}" not in calls:
            FAILURES.append(f"--fixes-nightly did not label the PR {label}:\n{calls}")


def wait_is_refused_off_a_batch_branch(base: Path) -> None:
    result, calls, heads = landed(base, "wait", "issue-1-x", "--wait")
    if result.returncode != 2:
        FAILURES.append(f"--wait on a lane branch was not refused:\n{said(result, calls)}")
    if "batch" not in result.stderr:
        FAILURES.append(f"the refusal did not say its checks only run in a batch:\n{result.stderr}")
    if "pr create" in calls or "issue-1-x" in heads:
        FAILURES.append(f"a refused --wait still pushed or opened a PR:\n{calls}\n{heads}")


def main() -> int:
    if shutil.which("cargo") is None:
        print("skip: no cargo on PATH", file=sys.stderr)
        return 0

    with tempfile.TemporaryDirectory(dir=SANDBOXES) as directory:
        base = Path(directory)
        a_batch_branch_arms_auto_merge(base)
        a_lane_branch_is_queued_for_a_batch(base)
        no_merge_leaves_a_lane_pr_out_of_the_queue(base)
        fixes_nightly_is_queued_with_both_labels(base)
        wait_is_refused_off_a_batch_branch(base)
    if FAILURES:
        print(f"{len(FAILURES)} case(s) failed:\n", file=sys.stderr)
        for failure in FAILURES:
            print(f"- {failure}\n", file=sys.stderr)
        return 1
    print("issue-land auto-merge check passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
