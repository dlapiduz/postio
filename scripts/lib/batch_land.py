"""What scripts/batch-land.sh does; its usage is documented there."""

from __future__ import annotations

import argparse
import json
import os
import platform
import re
import subprocess
import sys
import time
from datetime import date
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent.parent
FIELDS = (
    "number,title,state,isDraft,baseRefName,headRefName,mergeable,"
    "statusCheckRollup,labels,closingIssuesReferences"
)
# Not CANCELLED: a cancelled run was superseded or never ran, and the batch runs everything anyway.
FAILED = {"FAILURE", "ERROR", "TIMED_OUT"}
# What the Mac builds besides the workspace packages postio-ffi reaches.
MAC_PATHS = ("macos/", "Cargo.toml", "Cargo.lock", "rust-toolchain.toml")
# `--finish` and `--abandon` read a batch's constituents, and the head merged of each, back from
# this line of its body.
MARKER = re.compile(r"<!-- batch:((?: \d+@[0-9a-f]+)*) -->")
LABELS = {
    "ready-for-batch": ("0E8A16", "Queued for scripts/batch-land.sh"),
    "in-batch": ("FBCA04", "Merged into an open batch pull request"),
    "batch": ("5319E7", "Lands several pull requests in one combined run"),
    "batched": ("6F42C1", "Landed inside a batch pull request"),
}


class Refused(Exception):
    def __init__(self, message: str, status: int = 1) -> None:
        super().__init__(message)
        self.status = status


def run(*command: str, cwd: Path | None = None, check: bool = True) -> subprocess.CompletedProcess[str]:
    return subprocess.run(command, cwd=cwd, check=check, capture_output=True, text=True)


def git(*args: str, cwd: Path, check: bool = True) -> subprocess.CompletedProcess[str]:
    return run("git", *args, cwd=cwd, check=check)


def gh(*args: str, check: bool = True) -> str:
    result = run("gh", *args, check=False)
    if check and result.returncode != 0:
        raise Refused(f"gh {' '.join(args[:3])} failed: {result.stderr.strip()}")
    return result.stdout


def gh_json(*args: str) -> object:
    return json.loads(gh(*args) or "[]")


def names(pr: dict) -> set[str]:
    return {label.get("name", "") for label in pr.get("labels") or []}


def unfit(pr: dict) -> str | None:
    """Why `pr` cannot join a batch; `None` when it can."""
    if pr.get("state", "OPEN") != "OPEN":
        return f"it is {pr['state'].lower()}"
    if pr.get("isDraft"):
        return "it is a draft"
    if pr.get("baseRefName") != "main":
        return f"its base is {pr.get('baseRefName')}, not main"
    if pr.get("mergeable") == "CONFLICTING":
        return "it conflicts with main: merge origin/main into it"
    failed = sorted({
        check.get("name") or check.get("context") or "a check"
        for check in pr.get("statusCheckRollup") or []
        if (check.get("conclusion") or check.get("state")) in FAILED
    })
    if failed:
        return "failing: " + ", ".join(failed)
    return None


def candidates(numbers: list[int]) -> list[dict]:
    if numbers:
        return [gh_json("pr", "view", str(n), "--json", FIELDS) for n in sorted(set(numbers))]
    queued = gh_json(
        "pr", "list", "--state", "open", "--base", "main", "--label", "ready-for-batch",
        "--limit", "200", "--json", FIELDS,
    )
    waiting = [pr for pr in queued if not pr.get("isDraft") and "in-batch" not in names(pr)]
    return sorted(waiting, key=lambda pr: pr["number"])


def next_batch(repo: Path, worktrees: Path) -> tuple[str, Path]:
    day = os.environ.get("POSTIO_BATCH_DATE") or date.today().strftime("%Y%m%d")
    remote = git("ls-remote", "--heads", "origin", f"batch/{day}-*", cwd=repo).stdout
    taken = {int(n) for n in re.findall(rf"refs/heads/batch/{day}-(\d+)$", remote, re.M)}
    n = max(taken, default=0) + 1
    while True:
        branch, tree = f"batch/{day}-{n}", worktrees / f"batch-{day}-{n}"
        local = git("rev-parse", "--verify", "-q", f"refs/heads/{branch}", cwd=repo, check=False)
        if local.returncode != 0 and not tree.exists():
            return branch, tree
        n += 1


def changed(tree: Path, head: str) -> set[str]:
    return set(git("diff", "--name-only", f"origin/main...{head}", cwd=tree).stdout.split())


def merge(tree: Path, pr: dict, merged: list[dict]) -> str | None:
    """Merge `pr` into the batch; on a conflict, undo it and say what it collides with."""
    head = pr["headRefName"]
    fetched = git("fetch", "-q", "origin", f"+refs/heads/{head}:refs/remotes/origin/{head}",
                  cwd=tree, check=False)
    if fetched.returncode != 0:
        return f"its branch {head} is not on origin"
    pr["files"] = changed(tree, f"origin/{head}")
    pr["sha"] = git("rev-parse", f"origin/{head}", cwd=tree).stdout.strip()
    result = git("merge", "--no-ff", "--no-edit", f"origin/{head}", cwd=tree, check=False)
    if result.returncode == 0:
        return None
    conflicted = set(git("diff", "--name-only", "--diff-filter=U", cwd=tree).stdout.split())
    git("merge", "--abort", cwd=tree, check=False)
    if not conflicted:
        return "git would not merge it: " + (result.stderr.strip() or result.stdout.strip())
    against = [f"#{other['number']}" for other in merged if other["files"] & conflicted]
    files = ", ".join(sorted(conflicted)[:5])
    return f"it collides with {' and '.join(against) or 'main'} in {files}"


def mac_trigger(tree: Path) -> str | None:
    """A path the batch changes that the Mac app is built from; `None` when there is none."""
    touched = sorted(changed(tree, "HEAD"))
    for path in touched:
        if path.startswith("macos/") or path in MAC_PATHS:
            return path
    if not (tree / "Cargo.toml").exists():
        return None
    # `--no-deps` reads manifests only: nothing is resolved, fetched or built.
    asked = run("cargo", "metadata", "--format-version", "1", "--no-deps", cwd=tree, check=False)
    if asked.returncode != 0:
        return "the workspace, which cargo metadata could not read"
    packages = {package["name"]: package for package in json.loads(asked.stdout)["packages"]}
    reached, queue = set(), ["postio-ffi"]
    while queue:
        name = queue.pop()
        if name in reached or name not in packages:
            continue
        reached.add(name)
        queue += [d["name"] for d in packages[name]["dependencies"] if d.get("kind") != "dev"]
    root = tree.resolve()
    for name in sorted(reached):
        directory = Path(packages[name]["manifest_path"]).resolve().parent.relative_to(root)
        for path in touched:
            if path.startswith(f"{directory.as_posix()}/"):
                return path
    return None


def mac_checks(tree: Path, trigger: str | None) -> str:
    """Run the Mac's checks if the batch needs them; what to say of them in the PR."""
    if trigger is None:
        return "not needed: the batch touches nothing the Mac app is built from."
    system = os.environ.get("POSTIO_BATCH_UNAME") or platform.system()
    if system != "Darwin":
        raise Refused(
            f"this batch touches {trigger}, which the Mac app is built from, and CI has no Mac:\n"
            "the Mac suite runs locally before anything lands. Run scripts/batch-land.sh from the Mac.",
            2,
        )
    if os.environ.get("POSTIO_BATCH_SEED", "1") != "0" and (tree / "scripts/worktree-seed.sh").exists():
        subprocess.run([str(tree / "scripts/worktree-seed.sh"), str(tree)], check=False)
    for script in ("macos-build.sh", "macos-test.sh"):
        print(f"running scripts/{script} in {tree} ...", flush=True)
        if subprocess.run([str(tree / "scripts" / script)], cwd=tree).returncode != 0:
            raise Refused(f"scripts/{script} failed in {tree}: nothing was pushed. Fix it, or\n"
                          "batch without the pull request that broke it.")
    return ("scripts/macos-build.sh and the full scripts/macos-test.sh passed locally; "
            f"run because the batch touches {trigger}.")


def body(merged: list[dict], left_out: list[tuple[dict, str]], mac: str) -> str:
    lines = ["One combined run for these pull requests:", ""]
    lines += [f"- #{pr['number']} {pr['title']}" for pr in merged]
    closes = sorted({
        issue["number"] for pr in merged for issue in pr.get("closingIssuesReferences") or []
    })
    if closes:
        lines += [""] + [f"Closes #{number}" for number in closes]
    lines += ["", f"Mac checks: {mac}"]
    if left_out:
        lines += ["", "Left out:", ""]
        lines += [f"- #{pr['number']} {pr['title']}: {why}" for pr, why in left_out]
    carried = " ".join("{number}@{sha}".format(**pr) for pr in merged)
    lines += ["", f"<!-- batch: {carried} -->"]
    return "\n".join(lines) + "\n"


def ensure_labels(*wanted: str) -> None:
    for name in wanted:
        colour, description = LABELS[name]
        gh("label", "create", name, "--color", colour, "--description", description, check=False)


def arm(number: str) -> None:
    for attempt in (1, 2, 3):
        result = run("gh", "pr", "merge", number, "--auto", "--squash", check=False)
        if result.returncode == 0:
            print(f"auto-merge armed on #{number}: GitHub merges it when the batch's checks pass.")
            return
        # The checks are not created yet, so GitHub has nothing to wait for.
        if "clean status" not in result.stderr + result.stdout or attempt == 3:
            break
        time.sleep(attempt * 5)
    print(f"WARNING: auto-merge was not armed on #{number}: {result.stderr.strip()}\n"
          f"         gh pr merge {number} --auto --squash", file=sys.stderr)


def discard(repo: Path, tree: Path, branch: str) -> None:
    git("worktree", "remove", "--force", str(tree), cwd=repo, check=False)
    git("branch", "-D", branch, cwd=repo, check=False)


def land(numbers: list[int], dry_run: bool) -> int:
    repo = Path(git("rev-parse", "--show-toplevel", cwd=Path.cwd()).stdout.strip())
    worktrees = Path(os.environ.get("POSTIO_WORKTREES") or Path.home() / "src/postio-worktrees")
    left_out: list[tuple[dict, str]] = []
    fit: list[dict] = []
    for pr in candidates(numbers):
        why = unfit(pr)
        if why:
            left_out.append((pr, why))
        else:
            fit.append(pr)

    merged: list[dict] = []
    collided: list[tuple[dict, str]] = []
    branch, tree = "", Path()
    if fit:
        git("fetch", "-q", "origin", "main", cwd=repo)
        branch, tree = next_batch(repo, worktrees)
        worktrees.mkdir(parents=True, exist_ok=True)
        git("worktree", "add", "-q", str(tree), "-b", branch, "origin/main", cwd=repo)
        for pr in fit:
            why = merge(tree, pr, merged)
            if why:
                collided.append((pr, why))
            else:
                merged.append(pr)
    left_out += collided

    for pr, why in left_out:
        print(f"left out #{pr['number']} {pr['title']}: {why}")
    if not merged:
        if branch:
            discard(repo, tree, branch)
        print("nothing to batch.")
        return 0

    title = f"chore(workspace): land batch {branch.removeprefix('batch/')}"
    print(f"{branch} in {tree}:")
    for pr in merged:
        print(f"    #{pr['number']} {pr['title']}")
    trigger = mac_trigger(tree)
    if dry_run:
        if trigger:
            print(f"it touches {trigger}: the Mac build and full suite would run first.")
        print(f"dry run: would push {branch} and open '{title}'. Nothing was pushed or labelled.")
        discard(repo, tree, branch)
        return 0

    checked = run(sys.executable, str(SCRIPTS / "commit-msg.py"), "--title", title, check=False)
    if checked.returncode != 0:
        raise Refused(f"the batch's title is refused:\n{checked.stderr}")
    mac = mac_checks(tree, trigger)

    pushed = git("push", "-q", "-u", "origin", branch, cwd=tree, check=False)
    if pushed.returncode != 0:
        raise Refused(f"could not push {branch}: {pushed.stderr.strip()}")
    # CI gates the heavy pipelines on the labels a PR opens with; one added later triggers nothing.
    ensure_labels("batch", "in-batch")
    labels = ["--label", "batch"]
    if any("fixes-nightly" in names(pr) for pr in merged):
        labels += ["--label", "fixes-nightly"]
    url = gh("pr", "create", "--base", "main", "--head", branch, "--title", title, *labels,
             "--body", body(merged, left_out, mac)).strip().splitlines()[-1]
    batch = url.rstrip("/").rsplit("/", 1)[-1]
    print(f"opened {url}")

    arm(batch)
    for pr in merged:
        gh("pr", "edit", str(pr["number"]), "--add-label", "in-batch", check=False)
        gh("pr", "comment", str(pr["number"]), "--body", f"In batch #{batch}", check=False)
    for pr, why in collided:
        gh("pr", "comment", str(pr["number"]), "--body",
           f"Left out of batch #{batch}: {why}. Merge origin/main into it once that batch has "
           "landed; the next batch takes it.", check=False)
    print(f"when #{batch} merges: scripts/batch-land.sh --finish")
    return 0


def constituents(pr: dict) -> dict[int, str]:
    """Each pull request a batch carries, and the head of it the batch merged."""
    found = MARKER.search(pr.get("body") or "")
    pairs = (entry.split("@") for entry in found.group(1).split()) if found else ()
    return {int(number): sha for number, sha in pairs}


def open_in_batch() -> dict[int, dict]:
    held = gh_json("pr", "list", "--state", "open", "--label", "in-batch", "--limit", "300",
                   "--json", "number,headRefOid,labels")
    return {pr["number"]: pr for pr in held}


def settle(batches: list[dict], waiting: dict[int, dict]) -> list[tuple[str, int, dict, str]]:
    """What `--finish` does to each waiting pull request: `kept`, `closed` or `freed`, with the
    batch that decided it and the head that batch took. Tested by
    `scripts/tests/test-batch-land-finish.py`."""
    # The newest batch to carry a pull request speaks for it: walking oldest first let an
    # abandoned batch free one that a later batch merged, and nothing closed it after.
    newest: dict[int, tuple[dict, str]] = {}
    for batch in sorted(batches, key=lambda pr: pr["number"]):
        for number, batched in constituents(batch).items():
            newest[number] = (batch, batched)
    verdicts = []
    for number, (batch, batched) in sorted(newest.items()):
        if number not in waiting:
            continue
        head = waiting[number].get("headRefOid") or ""
        if batch["state"] == "MERGED" and head != batched:
            verdicts.append(("kept", number, batch, batched))
        elif batch["state"] == "MERGED":
            verdicts.append(("closed", number, batch, batched))
        elif batch["state"] == "CLOSED":
            verdicts.append(("freed", number, batch, batched))
    return verdicts


def finish() -> int:
    batches = gh_json("pr", "list", "--state", "all", "--label", "batch", "--limit", "50",
                      "--json", "number,state,body,mergeCommit")
    waiting = open_in_batch()
    done = False
    for verdict, number, batch, batched in settle(batches, waiting):
        if verdict == "kept":
            # Closing it would drop what was pushed after the batch took its head.
            gh("pr", "comment", str(number), "--body",
               f"Commits after {batched[:7]} did not land in #{batch['number']}; "
               "the next batch takes them")
            gh("pr", "edit", str(number), "--remove-label", "in-batch")
            print(f"kept #{number} open: it was pushed to after batch #{batch['number']} took it")
        elif verdict == "closed":
            if not done:
                ensure_labels("batched")
                done = True
            sha = ((batch.get("mergeCommit") or {}).get("oid") or "")[:7]
            gh("pr", "comment", str(number), "--body", f"Landed in #{batch['number']} ({sha})")
            # `gh pr edit` fails on removing a label the PR lacks, and one queued by hand has
            # no `ready-for-batch`.
            stale = [flag for name in ("ready-for-batch", "in-batch")
                     if name in names(waiting[number]) for flag in ("--remove-label", name)]
            gh("pr", "edit", str(number), "--add-label", "batched", *stale)
            gh("pr", "close", str(number))
            print(f"closed #{number}: landed in #{batch['number']} ({sha})")
        else:
            gh("pr", "edit", str(number), "--remove-label", "in-batch")
            print(f"freed #{number}: batch #{batch['number']} closed without merging")
    return 0


def abandon(number: int) -> int:
    batch = gh_json("pr", "view", str(number), "--json", "number,state,body")
    held = constituents(batch)
    if not held:
        raise Refused(f"#{number} is not a batch: its body names no constituents.", 2)
    if batch.get("state") == "MERGED":
        raise Refused(f"#{number} has merged: scripts/batch-land.sh --finish closes what it carried.", 2)
    if batch.get("state") == "OPEN":
        gh("pr", "close", str(number), "--comment", "Abandoned: its constituents go to the next batch.")
    for constituent in held:
        gh("pr", "edit", str(constituent), "--remove-label", "in-batch", check=False)
    print(f"abandoned #{number}; freed " + ", ".join(f"#{n}" for n in held))
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(prog="scripts/batch-land.sh")
    parser.add_argument("--dry-run", action="store_true")
    parser.add_argument("--finish", action="store_true")
    parser.add_argument("--abandon", type=int, metavar="BATCH_PR")
    parser.add_argument("prs", nargs="*", type=lambda text: int(text.lstrip("#")), metavar="PR")
    arguments = parser.parse_args()
    if arguments.finish + (arguments.abandon is not None) + bool(arguments.prs or arguments.dry_run) > 1:
        parser.error("--finish, --abandon and a batch are three different runs")
    try:
        if arguments.finish:
            return finish()
        if arguments.abandon is not None:
            return abandon(arguments.abandon)
        return land(arguments.prs, arguments.dry_run)
    except Refused as refusal:
        print(f"batch-land: {refusal}", file=sys.stderr)
        return refusal.status


if __name__ == "__main__":
    raise SystemExit(main())
