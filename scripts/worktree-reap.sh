#!/usr/bin/env bash
# Reclaims worktrees nothing will miss (#1428, #1460).
#
#   scripts/worktree-reap.sh            # report: what would go, what stays, and why
#   scripts/worktree-reap.sh --reap     # remove what the report says can go
#   scripts/worktree-reap.sh --days 3   # a tree is stale after 3 quiet days (default 1)
#   scripts/worktree-reap.sh --merged-hours 6   # rule 2's quiet (default 2)
#   scripts/worktree-reap.sh --dirty-days 5     # rule 1's quiet (default 3)
#
# Fifty-two worktrees once held a 475 GB disk at 100%, each keeping its own
# 11 GB target/ -- deliberately, since #76 forbids sharing one -- and more
# than thirty of them held branches whose every commit had landed hours or
# days before. Nothing removed them: `issue-claim.sh` creates trees and
# `issue-release.sh` removes one only when a session explicitly stops, and
# sessions mostly end some other way. A landing on the full disk then died
# reporting a compile error, or SIGBUS (#1428, #1460).
#
# Four rules, checked in this order; the first that applies wins:
#
#   1. A tree with uncommitted changes keeps its source. Quiet for --dirty-days (default 3), it
#      loses its build: a session that stopped mid-edit is not coming back for its target/, and
#      eleven such trees held most of a Mac's 211 GB (2026-12-04).
#   2. A clean tree whose branch's pull request has merged, quiet for
#      --merged-hours (default 2), loses only target/. Squash merges put the
#      work on main as a commit whose patch matches none of the branch's, so
#      rule 3 below calls it unlanded for ever -- and the disk filled twice
#      on 2026-09-24 with exactly these trees, each keeping 30 GB of build
#      for work that had already merged. Hours rather than a day, because a
#      session that has landed and moved on stops touching its tree at once;
#      not minutes, because one that has just landed often reuses the tree
#      for its next issue, build and all.
#   3. A tree with commits not on its base keeps them and loses only
#      target/ -- the expensive part, and the regenerable one.
#   4. A clean tree whose every commit is upstream is build output and goes
#      whole: the worktree, its local branch, and its claim lock.
#
# "Upstream" is by patch id (`git cherry`) against the base the tree was cut
# from -- `postio-base` in its git dir, `main` otherwise -- because
# `issue-land.sh` merges by rebase and a sha comparison calls every landed
# branch unlanded for ever. A base origin no longer has cannot be reasoned
# about, and such a tree is kept.
#
# "Its build" is target/ and, where `build-dir` keeps the units outside the tree (the Linux box),
# that directory too: target/ there is about 15% of it. A build directory holding postio units that
# no worktree (or its `fuzz/` workspace) builds into goes too, once an hour quiet: a tree removed
# other than by rule 4 (`issue-release.sh`, `git worktree remove`) leaves 3 to 30 GB there.
#
# Quiet means nothing has touched the tree's git index, HEAD or landing log
# for --days. A session between commits touches those every few minutes, so
# a day of silence is a session that is gone, not one that is thinking. The
# tree this runs from is never a candidate, and the main checkout is not a
# worktree and is never listed.
#
# `issue-land.sh` runs `--reap` after every landing, detached, and `issue-claim.sh` before seeding
# onto a disk below its floor.
set -euo pipefail

HERE_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$HERE_DIR/lib/build-dir.sh"
REPO_ROOT=$(git -C "$HERE_DIR/.." rev-parse --show-toplevel)
WORKTREES="${POSTIO_WORKTREES:-$HOME/src/postio-worktrees}"
CLAIMS="${POSTIO_CLAIMS:-$HOME/.cache/postio/claims}"

REAP=0
DAYS=1
MERGED_HOURS=2
DIRTY_DAYS=3
while [ $# -gt 0 ]; do
    case "$1" in
        --reap) REAP=1; shift ;;
        --days) DAYS="${2:?--days needs a number}"; shift 2 ;;
        --merged-hours) MERGED_HOURS="${2:?--merged-hours needs a number}"; shift 2 ;;
        --dirty-days) DIRTY_DAYS="${2:?--dirty-days needs a number}"; shift 2 ;;
        -h|--help) sed -n '2,52p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
done

if [ ! -d "$WORKTREES" ]; then
    echo "no worktrees under $WORKTREES"
    exit 0
fi
WORKTREES="$(cd "$WORKTREES" && pwd -P)"
HERE="$(pwd -P)"
NOW=$(date +%s)

last_touched() {
    local gitdir="$1" tree="$2" newest=0 file stamp
    for file in "$gitdir/index" "$gitdir/HEAD" "$gitdir/ORIG_HEAD" \
                "$gitdir/postio-land.log" "$tree/.git"; do
        [ -e "$file" ] || continue
        stamp=$(stat -c %Y "$file" 2>/dev/null || stat -f %m "$file")
        [ "$stamp" -gt "$newest" ] && newest=$stamp
    done
    echo "$newest"
}

FETCHED=""
UNREACHABLE=""
base_is_on_origin() {
    local base="$1"
    case " $FETCHED " in *" $base "*) return 0 ;; esac
    case " $UNREACHABLE " in *" $base "*) return 1 ;; esac
    if git -C "$REPO_ROOT" fetch --quiet origin "$base" 2>/dev/null; then
        FETCHED="$FETCHED $base"
        return 0
    fi
    UNREACHABLE="$UNREACHABLE $base"
    return 1
}

# Branches whose pull request has merged, asked of GitHub once; POSTIO_MERGED_BRANCHES stands in for
# the self-test. No answer is an empty list, so rule 2 never applies and the others still do.
if [ -n "${POSTIO_MERGED_BRANCHES+set}" ]; then
    MERGED=$(printf '%b' "$POSTIO_MERGED_BRANCHES")
else
    ORIGIN_URL=$(git -C "$REPO_ROOT" remote get-url origin)
    MERGED=$(gh pr list --repo "$ORIGIN_URL" \
        --state merged --limit 300 --json headRefName --jq '.[].headRefName' 2>/dev/null || true)
    # A PR that landed inside a batch is closed, not merged: `batch-land.sh --finish` labels it.
    BATCHED=$(gh pr list --repo "$ORIGIN_URL" --state closed --label batched \
        --limit 300 --json headRefName --jq '.[].headRefName' 2>/dev/null || true)
    MERGED=$(printf '%s\n%s\n' "$MERGED" "$BATCHED")
fi
is_merged() {
    printf '%s\n' "$MERGED" | grep -qxF -- "$1"
}

# An upper bound, not a cost: a reflink-seeded tree shares extents with its sibling and `du` counts
# them per tree (11 GB each freed ~5 GB; docs/notes/2026-09-09-where-475-gigabytes-went.md).
size_of() {
    local size
    size=$(du -shc "$@" 2>/dev/null | tail -1 | cut -f1)
    echo "up to ${size:-0}"
}

# target/ and the build-dir behind it; the build-dir is found before anything is removed, since
# `cargo metadata` needs the tree.
build_of() { # <tree>
    [ -d "$1/target" ] && printf '%s\n' "$1/target"
    build_dir_of "$1"
}

drop_build() { # <tree>
    local path
    while IFS= read -r path; do
        [ -n "$path" ] && rm -rf "$path"
    done < <(build_of "$1")
}

kept=0
going=0
gone=0
while IFS= read -r tree; do
    [ -n "$tree" ] || continue
    [ -d "$tree" ] || continue
    tree="$(cd "$tree" && pwd -P)"
    case "$tree" in "$WORKTREES"/*) ;; *) continue ;; esac
    name="${tree#"$WORKTREES"/}"
    case "$HERE" in "$tree"|"$tree"/*)
        echo "keep    $name: this is where you are"
        kept=$((kept + 1))
        continue
        ;;
    esac

    gitdir=$(git -C "$tree" rev-parse --absolute-git-dir)
    branch=$(git -C "$tree" rev-parse --abbrev-ref HEAD)

    if [ -n "$(git -C "$tree" --no-optional-locks status --porcelain)" ]; then
        dirty_age=$(( (NOW - $(last_touched "$gitdir" "$tree")) / 86400 ))
        builds=$(build_of "$tree")
        if [ "$dirty_age" -lt "$DIRTY_DAYS" ] || [ -z "$builds" ]; then
            echo "keep    $name: uncommitted changes, touched ${dirty_age}d ago (its build goes after ${DIRTY_DAYS}d)"
            kept=$((kept + 1))
        elif [ "$REAP" = 1 ]; then
            size=$(size_of $builds)
            drop_build "$tree"
            echo "dropped $name's build ($size): uncommitted changes, quiet ${dirty_age}d; the source stays"
            gone=$((gone + 1))
        else
            echo "build   $name: uncommitted changes, quiet ${dirty_age}d; would drop its build ($(size_of $builds)) and keep the source"
            going=$((going + 1))
        fi
        continue
    fi

    base=$(cat "$gitdir/postio-base" 2>/dev/null || echo main)
    base="${base%%[[:space:]]*}"
    if ! base_is_on_origin "$base"; then
        echo "keep    $name: cut from '$base', which origin no longer has, so nothing can be proven landed"
        kept=$((kept + 1))
        continue
    fi
    unlanded=$(git -C "$tree" cherry "origin/$base" HEAD 2>/dev/null | grep -c '^+' || true)

    quiet=$(( NOW - $(last_touched "$gitdir" "$tree") ))
    if is_merged "$branch"; then
        hours=$(( quiet / 3600 ))
        if [ "$hours" -lt "$MERGED_HOURS" ]; then
            echo "keep    $name: merged, touched ${hours}h ago (target/ goes after ${MERGED_HOURS}h)"
            kept=$((kept + 1))
            continue
        fi
        builds=$(build_of "$tree")
        if [ -n "$builds" ]; then
            size=$(size_of $builds)
            if [ "$REAP" = 1 ]; then
                drop_build "$tree"
                echo "dropped $name's build ($size): its pull request merged"
                gone=$((gone + 1))
            else
                echo "target  $name: its pull request merged; would drop its build ($size) and keep the rest"
                going=$((going + 1))
            fi
            continue
        fi
    fi

    age=$(( quiet / 86400 ))
    if [ "$age" -lt "$DAYS" ]; then
        echo "keep    $name: touched ${age}d ago (stale after ${DAYS}d)"
        kept=$((kept + 1))
        continue
    fi

    if [ "${unlanded:-0}" -ne 0 ]; then
        builds=$(build_of "$tree")
        size=$(size_of $builds)
        if [ "$REAP" = 1 ]; then
            drop_build "$tree"
            echo "dropped $name's build ($size): $unlanded commit(s) not on origin/$base stay on $branch"
            gone=$((gone + 1))
        else
            echo "target  $name: $unlanded commit(s) not on origin/$base; would drop its build ($size) and keep the rest"
            going=$((going + 1))
        fi
        continue
    fi

    outside=$(build_dir_of "$tree")
    size=$(size_of "$tree" $outside)
    if [ "$REAP" = 1 ]; then
        if git -C "$REPO_ROOT" worktree remove "$tree" 2>/dev/null; then
            [ -z "$outside" ] || rm -rf "$outside"
            git -C "$REPO_ROOT" branch -D "$branch" >/dev/null 2>&1 || true
            case "$name" in
                issue-[0-9]*) rm -rf "$CLAIMS/${name%%-[a-z]*}" 2>/dev/null || true ;;
            esac
            echo "removed $name ($size): every commit on origin/$base"
            gone=$((gone + 1))
        else
            echo "keep    $name: git would not remove it (see 'git worktree remove $tree')"
            kept=$((kept + 1))
        fi
    else
        echo "remove  $name: every commit on origin/$base and clean; would remove whole ($size)"
        going=$((going + 1))
    fi
done < <(git -C "$REPO_ROOT" worktree list --porcelain | awk '/^worktree /{ print substr($0, 10) }')

# Matched by the full path cargo reports, two levels deep as `{workspace-path-hash}` lays them out;
# only directories with postio units, since `build-dir` is machine-wide and other projects' builds
# sit beside these. One tree cargo cannot read leaves every directory alone: its own is unknown.
LIVE_BUILDS=""
BLIND=""
while IFS= read -r tree; do
    for workspace in "$tree" "$tree/fuzz"; do
        [ -f "$workspace/Cargo.toml" ] || continue
        if dir=$(cargo_build_directory "$workspace"); then
            [ -z "$dir" ] || LIVE_BUILDS="$LIVE_BUILDS$(cd "$dir" 2>/dev/null && pwd -P || echo "$dir")
"
        else
            BLIND="$workspace"
        fi
    done
done < <(git -C "$REPO_ROOT" worktree list --porcelain | awk '/^worktree /{ print substr($0, 10) }')
BUILD_ROOT=""
ROOT_BUILD=$(cargo_build_directory "$REPO_ROOT" || true)
case "$ROOT_BUILD" in
    "" | "$REPO_ROOT" | "$REPO_ROOT"/*) ;;
    *) BUILD_ROOT=$(dirname "$(dirname "$ROOT_BUILD")") ;;
esac
case "$BUILD_ROOT" in "" | / | "$HOME") BUILD_ROOT="" ;; esac
if [ -n "$BLIND" ] && [ -n "$BUILD_ROOT" ]; then
    echo "keep    build directories: cargo could not read $BLIND, so which are orphaned is unknown"
elif [ -n "$BUILD_ROOT" ] && [ -d "$BUILD_ROOT" ]; then
    # Resolved as each directory is: macOS's /var is /private/var, and the label would keep the path.
    BUILD_ROOT="$(cd "$BUILD_ROOT" && pwd -P)"
    for dir in "$BUILD_ROOT"/*/*; do
        [ -f "$dir/CACHEDIR.TAG" ] || continue
        ls -d "$dir"/*/build/postio-* >/dev/null 2>&1 || continue
        dir="$(cd "$dir" && pwd -P)"
        if printf '%s' "$LIVE_BUILDS" | grep -qxF "$dir"; then continue; fi
        label="${dir#"$BUILD_ROOT"/}"
        if [ -n "$(find "$dir" -mindepth 1 -maxdepth 4 -mmin -60 -print -quit 2>/dev/null)" ]; then
            echo "keep    $label: no worktree builds here, but it was written within the hour"
            kept=$((kept + 1))
        elif [ "$REAP" = 1 ]; then
            size=$(size_of "$dir")
            rm -rf "$dir"
            rmdir "$(dirname "$dir")" 2>/dev/null || true
            echo "removed $label ($size): no worktree builds here"
            gone=$((gone + 1))
        else
            echo "orphan  $label: no worktree builds here; would remove ($(size_of "$dir"))"
            going=$((going + 1))
        fi
    done
fi

if [ "$REAP" = 1 ]; then
    echo "reaped $gone, kept $kept"
else
    echo "$going would go, $kept kept -- scripts/worktree-reap.sh --reap does it"
fi
