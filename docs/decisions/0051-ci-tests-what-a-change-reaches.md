# ADR 0051 — CI tests what a change reaches, and the merge queue tests the combination

- **Status:** Accepted 2026-12-02
- **Decision:** A pull request runs the tests of every crate its diff reaches (`rdeps` of the changed crates), GTK suites included, chosen by `scripts/ci-affected.py`. A merge queue (`merge_group`) runs the same selection on the PR rebased on what merges ahead of it.

## Rules
- A path outside `crates/` is placed in `PATH_RULES`: the crates whose tests read it, every crate (Cargo.lock, toolchain, workspace-hack, `.cargo/`, `.config/`, the CI Rust job) or none. `check-affected-paths.py` fails when a crate reads an unplaced file. An unknown path runs everything.
- A pipeline reporting a required check runs on pull requests and queue pushes (`gh-readonly-queue/*`) and decides in its job whether there is work, never by `when: path:`: one that never starts reports nothing.
- The queue triggers stay in place; the queue isn't enabled while the repo is user-owned.
- The diff comes from `wp_changed_files` (`scripts/woodpecker/lib.sh`); no range builds everything.
- `every_command` and `storyboard_catalogue` run on a PR when the registry, a GTK crate or `storyboards/` changes, in one run on the agent's warm build.

## Why
- PRs ran `--lib` plus two suites; `main` broke seven times in a day on suites a PR never ran, and twice on PRs that passed alone.
- nextest's `rdeps()` resolves the graph itself; the script only maps paths to crates, reading manifests so `What changed` needs no toolchain.
- guppy's determinator, rejected for now: it also diffs Cargo.lock per package, but needs a Rust tool and both graphs built.
- Cost: a core change runs most integration suites (~10 min on 4 cores), and a GTK change adds the GTK job (~10 min) and storyboard shards (5 runners, ~12 min), all beside macOS (~12 min). The queue adds one CI run per merge.

## Revisit when
- Lockfile bumps run everything often enough to pay for the determinator.
- The queue's wait outgrows the nightly breaks it prevents.
