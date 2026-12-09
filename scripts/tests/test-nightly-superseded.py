#!/usr/bin/env python3
"""Self-test for wp_superseded (scripts/woodpecker/scheduled.sh).

A nightly that main has moved past skips, so a stack of them behind the
nightly lock drains in seconds instead of hours: but only when the last
recorded run passed (a red verdict stands), never for a release's nightly
(its green stands in for the release's suite), and never when the push's
files are unknown.
"""
from __future__ import annotations

import os
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCHEDULED = ROOT / "scripts" / "woodpecker" / "scheduled.sh"
FAILURES: list[str] = []

sys.path.insert(0, str(ROOT / "scripts" / "lib"))
import patience  # noqa: E402  -- enabled by the sys.path line above


def git(cwd: Path, *args: str) -> str:
    return subprocess.run(
        ["git", *args], cwd=cwd, check=True, capture_output=True, text=True
    ).stdout.strip()


def commit(repo: Path, name: str) -> str:
    (repo / name).write_text(name, encoding="utf-8")
    git(repo, "add", name)
    git(repo, "-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", name)
    return git(repo, "rev-parse", "HEAD")


def superseded(tree: Path, cache: Path, env: dict[str, str]) -> subprocess.CompletedProcess[str]:
    environment = {
        key: value for key, value in os.environ.items() if not key.startswith("CI_")
    }
    environment.update({"HOMELAB_CI_CACHE": str(cache), **env})
    return patience.run(
        ["bash", "-c", f". '{SCHEDULED}'; wp_superseded nightly"],
        cwd=tree, env=environment, capture_output=True, text=True, timeout=60,
    )


def case(name: str, result: subprocess.CompletedProcess[str], skips: bool) -> None:
    ok = (result.returncode == 0) == skips
    print(f"{'ok   ' if ok else 'FAIL '} {name}")
    if not ok:
        FAILURES.append(
            f"{name}: wanted {'a skip' if skips else 'a run'}, exit {result.returncode}\n"
            f"{result.stdout}{result.stderr}"
        )


def main() -> int:
    with tempfile.TemporaryDirectory() as raw:
        base = Path(raw)
        origin = base / "origin.git"
        work = base / "work"
        subprocess.run(["git", "init", "-q", "--bare", "-b", "main", str(origin)], check=True)
        subprocess.run(["git", "clone", "-q", str(origin), str(work)], check=True,
                       capture_output=True)
        older = commit(work, "a")
        git(work, "push", "-q", "origin", "HEAD:main")
        newer = commit(work, "b")
        git(work, "push", "-q", "origin", "HEAD:main")

        tree = base / "tree"
        subprocess.run(["git", "clone", "-q", str(origin), str(tree)], check=True,
                       capture_output=True)
        git(tree, "checkout", "-q", "--detach", older)
        cache = base / "cache"
        results = cache / "postio" / "nightly-results"
        results.mkdir(parents=True)
        last = results / "last"

        code = '["crates/postio-core/src/lib.rs"]'
        last.write_text(f"{older} success\n", encoding="utf-8")
        case("a timer's run main has moved past, after a green one, skips",
             superseded(tree, cache, {"CI_PIPELINE_EVENT": "cron"}), skips=True)
        case("a push's run main has moved past, after a green one, skips",
             superseded(tree, cache, {"CI_PIPELINE_EVENT": "push", "CI_PIPELINE_FILES": code}),
             skips=True)
        case("a release's run never skips",
             superseded(tree, cache, {"CI_PIPELINE_EVENT": "push",
                                      "CI_PIPELINE_FILES": '["Cargo.toml","Cargo.lock"]'}),
             skips=False)
        case("release notes make a release's run too",
             superseded(tree, cache, {"CI_PIPELINE_EVENT": "push",
                                      "CI_PIPELINE_FILES": '["docs/releases/0.9.0.md"]'}),
             skips=False)
        case("a push whose files are unknown runs",
             superseded(tree, cache, {"CI_PIPELINE_EVENT": "push", "CI_PIPELINE_FILES": ""}),
             skips=False)
        case("someone asking (manual) runs",
             superseded(tree, cache, {"CI_PIPELINE_EVENT": "manual"}), skips=False)

        last.write_text(f"{older} failure\n", encoding="utf-8")
        case("after a red run, the verdict stands: it runs",
             superseded(tree, cache, {"CI_PIPELINE_EVENT": "cron"}), skips=False)

        last.unlink()
        case("with no run recorded, it runs",
             superseded(tree, cache, {"CI_PIPELINE_EVENT": "cron"}), skips=False)

        last.write_text(f"{older} success\n", encoding="utf-8")
        git(tree, "checkout", "-q", "--detach", newer)
        case("main's own tip runs",
             superseded(tree, cache, {"CI_PIPELINE_EVENT": "cron"}), skips=False)

        git(tree, "checkout", "-q", "--detach", older)
        side = commit(tree, "side")
        git(tree, "checkout", "-q", "--detach", side)
        case("a commit main does not contain runs",
             superseded(tree, cache, {"CI_PIPELINE_EVENT": "cron"}), skips=False)

    if FAILURES:
        print("\n" + "\n".join(FAILURES), file=sys.stderr)
        return 1
    print("\nnightly-superseded self-test passed.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
