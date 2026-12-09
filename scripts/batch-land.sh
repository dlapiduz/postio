#!/usr/bin/env bash
# Land the queued pull requests as one batch: one branch, one PR, one combined test run.
#
# The heavy pipelines run only on a `batch/*` branch's PR, and only that PR can satisfy the
# required checks. `issue-land.sh` labels a lane's PR `ready-for-batch`; this merges the queued PRs
# into `batch/<yyyymmdd>-<n>` in a worktree of its own, opens that PR and arms auto-merge on it.
#
# Usage:
#   scripts/batch-land.sh [--dry-run] [PR ...]   # default: every open PR labelled ready-for-batch
#   scripts/batch-land.sh --finish               # close what merged batches carried; free what
#                                                # unmerged ones held
#   scripts/batch-land.sh --abandon <batch-pr>   # close a red batch and free its constituents
#
# A PR that conflicts, has a failing check or another base is left out and the reason printed.
# A batch touching what the Mac app is built from (macos/, the workspace manifest, lock or toolchain
# pin, or any workspace package postio-ffi builds on) runs scripts/macos-build.sh and the full
# scripts/macos-test.sh first and is not pushed unless both pass: CI has no Mac, so on Linux such a
# batch is refused.
# `--finish` closes a constituent only at the head the batch merged; one pushed to since stays open
# for the next batch.
#
# Exit status: 0 done, or nothing to do; 1 the Mac checks failed or GitHub refused a step; 2 usage,
# or a batch for the Mac asked of Linux.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$HERE/lib/require-gh.sh"
exec python3 "$HERE/lib/batch_land.py" "$@"
