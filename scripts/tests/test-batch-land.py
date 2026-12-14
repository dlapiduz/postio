#!/usr/bin/env python3
"""Self-test for scripts/batch-land.sh: many pull requests, one combined run.

`gh` is stubbed on PATH: it logs every call and answers `pr list` and
`pr view` from JSON files the case writes. `git` is real, against a bare
local remote, so what reaches the batch branch is what this checks.

Usage: scripts/tests/test-batch-land.py
Exit status: 0 all cases behaved, 1 otherwise.
"""

from __future__ import annotations

import json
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
BATCH_LAND = HERE / "batch-land.sh"
SANDBOXES = HERE.parent / "target" / "tmp"
SANDBOXES.mkdir(parents=True, exist_ok=True)

FAILURES: list[str] = []
DATE = "20261208"

GH_STUB = r'''#!/usr/bin/env python3
import os, sys
from pathlib import Path

stub = Path(os.environ["STUB_DIR"])
args = sys.argv[1:]
if args == ["--version"]:
    print("gh version 2.98.0 (2026-01-01)")
    raise SystemExit(0)
with (stub / "calls").open("a", encoding="utf-8") as log:
    log.write(" ".join(a.replace("\n", "\\n") for a in args) + "\n")

def value(flag):
    return args[args.index(flag) + 1] if flag in args else ""

def answer(name):
    file = stub / name
    sys.stdout.write(file.read_text(encoding="utf-8") if file.exists() else "[]")

if args[:2] == ["pr", "list"]:
    answer(f"list-{value('--label')}.json")
elif args[:2] == ["pr", "view"]:
    answer(f"view-{args[2]}.json")
elif args[:2] == ["pr", "create"]:
    print("https://example.com/pull/90")
'''


def case(name: str, condition: bool, detail: object = "") -> None:
    print(f"{'ok   ' if condition else 'FAIL '} {name}")
    if not condition:
        FAILURES.append(f"{name}: {detail}")


def git(*args: str, cwd: Path) -> str:
    return subprocess.run(
        ["git", "-c", "user.email=test@example.com", "-c", "user.name=Test", *args],
        cwd=cwd, check=True, capture_output=True, text=True,
    ).stdout.strip()


def pull(number: int, head: str, **fields) -> dict:
    base = {
        "number": number,
        "title": f"fix(dummy): change {number}",
        "state": "OPEN",
        "isDraft": False,
        "baseRefName": "main",
        "headRefName": head,
        "mergeable": "MERGEABLE",
        "statusCheckRollup": [{"conclusion": "SUCCESS", "status": "COMPLETED", "name": "checks"}],
        "labels": [{"name": "ready-for-batch"}],
        "closingIssuesReferences": [],
    }
    base.update(fields)
    return base


class Sandbox:
    def __init__(self, base: Path, name: str) -> None:
        self.box = base / name
        self.repo = self.box / "repo"
        self.origin = self.box / "origin.git"
        self.worktrees = self.box / "worktrees"
        self.stub = self.box / "stub"
        (self.stub / "bin").mkdir(parents=True)
        self.worktrees.mkdir()
        gh = self.stub / "bin" / "gh"
        gh.write_text(GH_STUB, encoding="utf-8")
        gh.chmod(0o755)
        (self.stub / "calls").write_text("", encoding="utf-8")

        subprocess.run(["git", "init", "-q", "--bare", "-b", "main", str(self.origin)], check=True)
        self.repo.mkdir()
        git("init", "-q", "-b", "main", cwd=self.repo)
        git("config", "user.email", "test@example.com", cwd=self.repo)
        git("config", "user.name", "Test", cwd=self.repo)
        (self.repo / "a.txt").write_text("one\ntwo\nthree\n", encoding="utf-8")
        scripts = self.repo / "scripts"
        scripts.mkdir()
        for script in ("macos-build.sh", "macos-test.sh"):
            (scripts / script).write_text(
                f'#!/usr/bin/env bash\necho "{script}" >> "$STUB_DIR/mac"\n'
                f'[ "${{MAC_FAILS:-}}" != "{script}" ]\n',
                encoding="utf-8",
            )
            (scripts / script).chmod(0o755)
        git("add", "-A", cwd=self.repo)
        git("commit", "-q", "-m", "init", cwd=self.repo)
        git("remote", "add", "origin", str(self.origin), cwd=self.repo)
        git("push", "-q", "origin", "main", cwd=self.repo)

    def branch(self, name: str, path: str, text: str) -> None:
        git("checkout", "-q", "-b", name, "main", cwd=self.repo)
        file = self.repo / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(text, encoding="utf-8")
        git("add", "-A", cwd=self.repo)
        git("commit", "-q", "-m", f"fix(dummy): {name}", cwd=self.repo)
        git("push", "-q", "origin", name, cwd=self.repo)
        git("checkout", "-q", "main", cwd=self.repo)

    def workspace(self) -> None:
        """A workspace on main: ffi builds on ui, core (through ui) and gen; gtk and fixtures do not count."""
        members = {
            "postio-ffi": '[dependencies]\npostio-ui = { path = "../postio-ui" }\n'
                          '[build-dependencies]\npostio-gen = { path = "../postio-gen" }\n'
                          '[dev-dependencies]\npostio-fixtures = { path = "../postio-fixtures" }\n',
            "postio-ui": '[dependencies]\npostio-core = { path = "../postio-core" }\n',
            "postio-core": "",
            "postio-session": "",
            "postio-gen": "",
            "postio-fixtures": "",
            "postio-gtk": '[dependencies]\npostio-ui = { path = "../postio-ui" }\n',
        }
        fixture_toolchain.write(self.repo)
        (self.repo / "Cargo.toml").write_text(
            "[workspace]\nresolver = \"2\"\nmembers = ["
            + ", ".join(f'"crates/{name}"' for name in members) + "]\n", encoding="utf-8")
        (self.repo / "Cargo.lock").write_text("# lock\n", encoding="utf-8")
        for name, dependencies in members.items():
            crate = self.repo / "crates" / name
            (crate / "src").mkdir(parents=True)
            (crate / "Cargo.toml").write_text(
                f'[package]\nname = "{name}"\nversion = "0.1.0"\nedition = "2021"\n{dependencies}',
                encoding="utf-8")
            (crate / "src" / "lib.rs").write_text("", encoding="utf-8")
        git("add", "-A", cwd=self.repo)
        git("commit", "-q", "-m", "a workspace", cwd=self.repo)
        git("push", "-q", "origin", "main", cwd=self.repo)

    def answers(self, name: str, value: object) -> None:
        (self.stub / name).write_text(json.dumps(value), encoding="utf-8")

    def run(self, *args: str, **env: str) -> subprocess.CompletedProcess[str]:
        environment = dict(os.environ)
        environment.pop("RUSTUP_TOOLCHAIN", None)
        environment["GIT_CONFIG_GLOBAL"] = "/dev/null"
        environment["GIT_CONFIG_SYSTEM"] = "/dev/null"
        environment["PATH"] = f"{self.stub / 'bin'}:{environment['PATH']}"
        environment["STUB_DIR"] = str(self.stub)
        environment["POSTIO_WORKTREES"] = str(self.worktrees)
        environment["POSTIO_BATCH_DATE"] = DATE
        environment["POSTIO_BATCH_SEED"] = "0"
        environment.update(env)
        return patience.run(
            ["bash", str(BATCH_LAND), *args],
            cwd=self.repo, env=environment, capture_output=True, text=True, timeout=120,
        )

    def calls(self) -> list[str]:
        return (self.stub / "calls").read_text(encoding="utf-8").splitlines()

    def heads(self) -> str:
        return git("ls-remote", "--heads", "origin", cwd=self.repo)


def three_pull_requests(box: Sandbox) -> None:
    box.branch("issue-1-a", "a.txt", "ONE\ntwo\nthree\n")
    box.branch("issue-2-b", "b.txt", "new\n")
    box.branch("issue-3-c", "a.txt", "uno\ntwo\nthree\n")
    box.answers("list-ready-for-batch.json", [
        pull(3, "issue-3-c"),
        pull(1, "issue-1-a", closingIssuesReferences=[{"number": 11}]),
        pull(2, "issue-2-b", closingIssuesReferences=[{"number": 12}, {"number": 13}],
             labels=[{"name": "ready-for-batch"}, {"name": "fixes-nightly"}]),
    ])


def said(result: subprocess.CompletedProcess[str], box: Sandbox) -> str:
    return (
        f"exit {result.returncode}\n--- stdout ---\n{result.stdout}\n--- stderr ---\n"
        f"{result.stderr}\n--- gh calls ---\n" + "\n".join(box.calls())
    )


def a_batch_takes_what_merges_and_leaves_out_what_collides(base: Path) -> None:
    box = Sandbox(base, "batch")
    three_pull_requests(box)
    result = box.run()
    calls = box.calls()
    detail = said(result, box)
    branch = f"batch/{DATE}-1"
    case("the batch succeeds", result.returncode == 0, detail)
    case("the batch branch is pushed", branch in box.heads(), detail)
    tree = box.worktrees / f"batch-{DATE}-1"
    case("it has a worktree of its own", tree.is_dir(), detail)
    merges = git("log", "--merges", "--format=%s", f"origin/main..origin/{branch}", cwd=box.repo) \
        if branch in box.heads() else ""
    case("two pull requests are merged, each with its own merge commit",
         len(merges.splitlines()) == 2 and "issue-1-a" in merges and "issue-2-b" in merges, merges)
    case("the one that collides is left out",
         "issue-3-c" not in merges and "#3" in result.stdout, detail)
    collided = [c for c in calls if c.startswith("pr comment 3 ")]
    case("and is told which batched pull request it collides with",
         len(collided) == 1 and "#1" in collided[0] and "#2" not in collided[0], collided)
    created = [c for c in calls if c.startswith("pr create ")]
    case("one pull request is opened for the batch", len(created) == 1, detail)
    body = created[0] if created else ""
    case("its title is the batch's",
         f"--title chore(workspace): land batch {DATE}-1" in body, body)
    case("its body lists each constituent",
         "#1 fix(dummy): change 1" in body and "#2 fix(dummy): change 2" in body
         and "#3 fix(dummy)" not in body.split("Left out")[0], body)
    case("and closes what they close",
         all(f"Closes #{n}" in body for n in (11, 12, 13)), body)
    case("and says what the Mac checks came to", "Mac checks" in body, body)
    heads = {n: git("rev-parse", f"origin/{h}", cwd=box.repo) for n, h in ((1, "issue-1-a"), (2, "issue-2-b"))}
    case("and records the head it merged of each",
         f"<!-- batch: 1@{heads[1]} 2@{heads[2]} -->" in body, body)
    case("it opens labelled batch, and fixes-nightly because a constituent is",
         "--label batch" in body and "--label fixes-nightly" in body, body)
    made = [i for i, c in enumerate(calls) if c.startswith("label create batch ")]
    case("the label exists before the pull request that opens with it",
         bool(made) and bool(created) and made[0] < calls.index(created[0]), detail)
    case("no label is added to the batch after it opens: CI reads them at the open",
         not any(c.startswith("pr edit 90 ") and "--add-label" in c for c in calls), detail)
    case("auto-merge is armed on it", "pr merge 90 --auto --squash" in calls, detail)
    for number in (1, 2):
        case(f"#{number} is labelled in-batch and told the batch",
             f"pr edit {number} --add-label in-batch" in calls
             and f"pr comment {number} --body In batch #90" in calls, detail)
    case("the one left out is not labelled in-batch",
         not any(c.startswith("pr edit 3 ") for c in calls), detail)
    case("nothing is forced", not any("--force" in c or " -f " in c for c in calls), detail)

    box.answers("view-1.json", pull(1, "issue-1-a"))
    box.answers("view-2.json", pull(2, "issue-2-b"))
    again = box.run("1", "2")
    case("the next batch of the day takes the next number",
         f"batch/{DATE}-2" in box.heads(), said(again, box))


def what_cannot_merge_is_left_out_with_its_reason(base: Path) -> None:
    box = Sandbox(base, "unfit")
    box.branch("issue-1-a", "a.txt", "ONE\ntwo\nthree\n")
    box.branch("issue-10-j", "j.txt", "new\n")
    box.answers("list-ready-for-batch.json", [
        pull(1, "issue-1-a"),
        pull(4, "issue-4-d", mergeable="CONFLICTING"),
        pull(5, "issue-5-e", statusCheckRollup=[{"conclusion": "FAILURE", "name": "checks"}]),
        pull(6, "issue-6-f", statusCheckRollup=[{"state": "ERROR", "context": "ci/woodpecker"}]),
        pull(7, "issue-7-g", baseRefName="feature/x"),
        pull(8, "issue-8-h", isDraft=True),
        pull(9, "issue-9-i", labels=[{"name": "ready-for-batch"}, {"name": "in-batch"}]),
        pull(10, "issue-10-j", statusCheckRollup=[{"conclusion": "CANCELLED", "name": "macOS build"}]),
    ])
    result = box.run("--dry-run")
    out = result.stdout
    case("a conflicting pull request is left out, and why", "#4" in out and "conflict" in out, out)
    case("a failing check is named", "#5" in out and "checks" in out, out)
    case("a failing status is named", "#6" in out and "ci/woodpecker" in out, out)
    case("another base is named", "#7" in out and "feature/x" in out, out)
    case("a cancelled check is not a failing one: the batch runs everything",
         "    #10 " in out and "left out #10" not in out, out)
    case("a draft and one already in a batch are not candidates",
         "#8" not in out and "#9" not in out, out)


def a_dry_run_pushes_and_labels_nothing(base: Path) -> None:
    box = Sandbox(base, "dry")
    three_pull_requests(box)
    result = box.run("--dry-run")
    calls = box.calls()
    detail = said(result, box)
    case("the dry run succeeds", result.returncode == 0, detail)
    case("it prints the plan",
         all(text in result.stdout for text in ("#1", "#2", "#3", f"batch/{DATE}-1")), detail)
    case("it pushes nothing", "batch/" not in box.heads(), box.heads())
    case("it opens, labels and comments on nothing",
         all(c.startswith(("pr list", "pr view")) for c in calls), calls)
    case("it leaves no worktree or branch behind",
         not any(box.worktrees.iterdir())
         and "batch/" not in git("branch", "--list", "batch/*", cwd=box.repo), detail)


def the_mac_suite_runs_here_before_a_batch_that_can_break_the_mac(base: Path) -> None:
    def touching(name: str, path: str) -> Sandbox:
        box = Sandbox(base, name)
        box.workspace()
        box.branch("issue-1-x", path, "// changed\n")
        box.answers("list-ready-for-batch.json", [pull(1, "issue-1-x")])
        return box

    def refused_on_linux(name: str, path: str, what: str) -> None:
        box = touching(name, path)
        result = box.run(POSTIO_BATCH_UNAME="Linux")
        case(f"Linux refuses a batch that touches {what}",
             result.returncode != 0 and "Mac" in result.stderr and path in result.stderr
             and "batch/" not in box.heads()
             and not any(c.startswith("pr create") for c in box.calls()), said(result, box))

    local = Sandbox(base, "mac-local")
    for relative in ("verify.sh", "ci-affected.py", "lib/mac_inputs.py", "test-home.sh"):
        target = local.repo / "scripts" / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy(HERE / relative, target)
    local.workspace()
    swift = local.repo / "macos" / "Sources" / "App.swift"
    swift.parent.mkdir(parents=True)
    swift.write_text("// Swift only\n")
    for flags in ([], ["--fast"]):
        result = patience.run(["scripts/verify.sh", "--dry-run", *flags], cwd=local.repo,
                              capture_output=True, text=True, timeout=30)
        case(f"a Swift-only edit selects Mac checks with {flags}",
             result.returncode == 0 and "tests=none" in result.stdout
             and "scripts/macos-test.sh" in result.stdout
             and (sys.platform != "darwin" or ("--fast" in result.stdout) == bool(flags)),
             result.stdout + result.stderr)

    (local.repo / "crates/postio-session/src/lib.rs").write_text("// changed session\n")
    for flags in ([], ["--fast"]):
        result = patience.run(["scripts/verify.sh", "--dry-run", *flags], cwd=local.repo,
                              capture_output=True, text=True, timeout=30)
        helper = result.stdout.find("cargo build -p postio-extract-helper")
        suite = result.stdout.find("cargo nextest run -p postio-session")
        case(f"session integration tests have their helper before running with {flags}",
             result.returncode == 0 and ((helper < 0 and suite < 0) if flags else 0 <= helper < suite),
             result.stdout + result.stderr)

    refused_on_linux("mac-app", "macos/Sources/App.swift", "macos/")
    refused_on_linux("mac-ffi", "crates/postio-ffi/src/lib.rs", "postio-ffi")
    refused_on_linux("mac-ui", "crates/postio-ui/src/lib.rs", "a crate postio-ffi builds on")
    refused_on_linux("mac-core", "crates/postio-core/src/lib.rs", "one it reaches through another")
    refused_on_linux("mac-build", "crates/postio-gen/src/lib.rs", "a build dependency of it")
    refused_on_linux("mac-lock", "Cargo.lock", "the lock file")
    refused_on_linux("mac-toolchain", "rust-toolchain.toml", "the toolchain pin")
    refused_on_linux("mac-generator", "scripts/ffi-bindgen.sh", "the bindings generator")
    refused_on_linux("mac-scripts", "scripts/macos-test.sh", "the Swift test driver")
    refused_on_linux("mac-inputs", "scripts/lib/mac_inputs.py", "Mac change detection")
    refused_on_linux("mac-config", ".cargo/config.toml", "shared Cargo configuration")
    refused_on_linux("mac-tokens", "Design/_ds/industry-example/styles.css", "the design tokens")

    for name, path, what in (
        ("mac-gtk", "crates/postio-gtk/src/lib.rs", "only a crate the Mac does not build"),
        ("mac-dev", "crates/postio-fixtures/src/lib.rs", "only a dev-dependency of postio-ffi"),
        ("mac-docs", "docs/notes.md", "no crate at all"),
        ("mac-prose", "macos/CLAUDE.md", "Mac instructions alone"),
    ):
        box = touching(name, path)
        result = box.run(POSTIO_BATCH_UNAME="Linux")
        created = [c for c in box.calls() if c.startswith("pr create ")]
        case(f"a batch touching {what} skips the Mac",
             result.returncode == 0 and len(created) == 1 and "not needed" in created[0]
             and "--label batch" in created[0] and "--label fixes-nightly" not in created[0]
             and not (box.stub / "mac").exists(), said(result, box))

    box = touching("mac-red", "crates/postio-ui/src/lib.rs")
    result = box.run(POSTIO_BATCH_UNAME="Darwin", MAC_FAILS="macos-test.sh")
    case("a failing Mac suite stops the batch before it is pushed",
         result.returncode != 0 and "batch/" not in box.heads()
         and not any(c.startswith("pr create") for c in box.calls()), said(result, box))

    box = touching("mac-green", "crates/postio-ui/src/lib.rs")
    result = box.run(POSTIO_BATCH_UNAME="Darwin")
    ran = (box.stub / "mac").read_text(encoding="utf-8").split() if (box.stub / "mac").exists() else []
    case("the build and the full suite both run",
         ran == ["macos-build.sh", "macos-test.sh"], said(result, box))
    created = [c for c in box.calls() if c.startswith("pr create ")]
    case("and the batch says they passed, and which path asked for them",
         len(created) == 1 and "Mac checks" in created[0] and "passed" in created[0]
         and "crates/postio-ui/src/lib.rs" in created[0], created)

    box = touching("mac-dry", "crates/postio-ui/src/lib.rs")
    result = box.run("--dry-run", POSTIO_BATCH_UNAME="Linux")
    case("a dry run says the Mac checks would run, and why",
         result.returncode == 0 and "crates/postio-ui/src/lib.rs" in result.stdout
         and not (box.stub / "mac").exists(), said(result, box))


SHA = {n: f"{n:x}" * 40 for n in range(1, 8)}
BATCH_BODY = (
    "- #1 fix(dummy): change 1\n- #2 fix(dummy): change 2\n- #3 fix(dummy): change 3\n\n"
    f"<!-- batch: 1@{SHA[1]} 2@{SHA[2]} 3@{SHA[3]} -->\n"
)


def finish_closes_what_a_merged_batch_carried(base: Path) -> None:
    box = Sandbox(base, "finish")
    box.answers("list-batch.json", [
        {"number": 90, "state": "MERGED", "body": BATCH_BODY,
         "mergeCommit": {"oid": "abc1234def5678"}},
        {"number": 80, "state": "CLOSED", "body": f"<!-- batch: 5@{SHA[5]} 6@{SHA[6]} -->",
         "mergeCommit": None},
        {"number": 95, "state": "OPEN", "body": f"<!-- batch: 6@{SHA[6]} -->", "mergeCommit": None},
        {"number": 96, "state": "MERGED", "body": f"<!-- batch: 4@{SHA[4]} -->",
         "mergeCommit": {"oid": "fed4321"}},
    ])
    queued = [{"name": "ready-for-batch"}, {"name": "in-batch"}]
    box.answers("list-in-batch.json", [
        {"number": 1, "headRefOid": SHA[1], "labels": queued},
        {"number": 3, "headRefOid": SHA[7], "labels": queued},
        {"number": 4, "headRefOid": SHA[4], "labels": [{"name": "in-batch"}]},
        {"number": 5, "headRefOid": SHA[5], "labels": queued},
        {"number": 6, "headRefOid": SHA[6], "labels": queued},
    ])
    result = box.run("--finish")
    calls = box.calls()
    detail = said(result, box)
    case("finish succeeds", result.returncode == 0, detail)
    case("an open constituent of a merged batch is told where it landed",
         "pr comment 1 --body Landed in #90 (abc1234)" in calls, detail)
    edit = next((c for c in calls if c.startswith("pr edit 1 ")), "")
    case("its labels are put right",
         "--add-label batched" in edit and "--remove-label ready-for-batch" in edit
         and "--remove-label in-batch" in edit, detail)
    case("and it is closed", "pr close 1" in calls, detail)
    by_hand = next((c for c in calls if c.startswith("pr edit 4 ")), "")
    case("one labelled by hand loses only the labels it has: gh refuses to remove another",
         by_hand == "pr edit 4 --add-label batched --remove-label in-batch"
         and "pr close 4" in calls, detail)
    case("one already closed is left alone", not any(" 2 " in f"{c} " and c.startswith(
        ("pr comment", "pr edit", "pr close")) for c in calls), detail)
    case("one pushed to after it was batched is told what did not land",
         f"pr comment 3 --body Commits after {SHA[3][:7]} did not land in #90; "
         "the next batch takes them" in calls, detail)
    case("and stays open and queued for the next batch",
         "pr edit 3 --remove-label in-batch" in calls and "pr close 3" not in calls
         and not any(c.startswith("pr edit 3 ") and "ready-for-batch" in c for c in calls), detail)
    case("a batch closed unmerged gives its constituents back",
         "pr edit 5 --remove-label in-batch" in calls and "pr close 5" not in calls, detail)
    case("unless another open batch holds them",
         not any(c.startswith("pr edit 6 ") for c in calls), detail)

    box.answers("list-in-batch.json", [{"number": 6, "headRefOid": SHA[6], "labels": queued}])
    (box.stub / "calls").write_text("", encoding="utf-8")
    box.run("--finish")
    case("finishing twice does nothing more",
         all(c.startswith("pr list") for c in box.calls()), box.calls())


def abandon_closes_the_batch_and_frees_its_constituents(base: Path) -> None:
    box = Sandbox(base, "abandon")
    box.answers("view-90.json", {"number": 90, "state": "OPEN", "body": BATCH_BODY})
    result = box.run("--abandon", "90")
    calls = box.calls()
    detail = said(result, box)
    case("abandon succeeds", result.returncode == 0, detail)
    case("the batch is closed", any(c.startswith("pr close 90") for c in calls), detail)
    case("its constituents leave the batch and stay queued",
         all(f"pr edit {n} --remove-label in-batch" in calls for n in (1, 2, 3))
         and not any("ready-for-batch" in c for c in calls), detail)


def main() -> int:
    with tempfile.TemporaryDirectory(dir=SANDBOXES) as directory:
        base = Path(directory)
        a_batch_takes_what_merges_and_leaves_out_what_collides(base)
        what_cannot_merge_is_left_out_with_its_reason(base)
        a_dry_run_pushes_and_labels_nothing(base)
        the_mac_suite_runs_here_before_a_batch_that_can_break_the_mac(base)
        finish_closes_what_a_merged_batch_carried(base)
        abandon_closes_the_batch_and_frees_its_constituents(base)
    if FAILURES:
        print(f"\n{len(FAILURES)} case(s) failed:", file=sys.stderr)
        for failure in FAILURES:
            print(f"- {failure}\n", file=sys.stderr)
        return 1
    print("batch-land self-test passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
