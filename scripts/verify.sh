#!/usr/bin/env bash
# Affected-scope local verification: invariants + the tests your diff actually touches.
#
# Faster than landing (`scripts/issue-land.sh`), broader than `scripts/test-fast.sh`
# (`--lib` only): asks `scripts/ci-affected.py` which crates depend on your branch's
# changed files (uncommitted edits included), runs `scripts/check.sh`, and runs the
# matching nextest suites for this host.
#
# Usage:
#   scripts/verify.sh                # checks + affected suites
#   scripts/verify.sh --fast         # Rust units and fast Swift tests for direct Mac edits
#   scripts/verify.sh --no-checks    # skip scripts/check.sh
#   scripts/verify.sh --dry-run      # print what would run, without executing it
set -euo pipefail

TREE=$(git rev-parse --show-toplevel)
cd "$TREE"
[ -x scripts/install-shims.sh ] && scripts/install-shims.sh
[ -x scripts/jobserver.sh ] && eval "$(scripts/jobserver.sh env 2>/dev/null || true)"
export MISE_CONFIG_DIR="${MISE_CONFIG_DIR:-${XDG_CONFIG_HOME:-$HOME/.config}/mise}"
export MISE_STATE_DIR="${MISE_STATE_DIR:-${XDG_STATE_HOME:-$HOME/.local/state}/mise}"
export MISE_DATA_DIR="${MISE_DATA_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/mise}"
export MISE_CACHE_DIR="${MISE_CACHE_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/mise}"
eval "$(scripts/test-home.sh --export)"

FAST=0
RUN_CHECKS=1
DRY_RUN=0
while [ $# -gt 0 ]; do
    case "$1" in
        --fast) FAST=1; shift ;;
        --no-checks) RUN_CHECKS=0; shift ;;
        --dry-run) DRY_RUN=1; shift ;;
        -h|--help) sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
done

BASE=$(cat "$(git rev-parse --git-dir)/postio-base" 2>/dev/null || echo main)
CHANGED=$(
    {
        git diff --name-only "origin/$BASE...HEAD" 2>/dev/null || true
        git diff --name-only HEAD 2>/dev/null || true
        git ls-files --others --exclude-standard 2>/dev/null || true
    } | sed '/^$/d' | sort -u
)

if [ -z "$CHANGED" ]; then
    echo "no changes relative to origin/$BASE; nothing to verify."
    exit 0
fi

AFFECTED=$(printf '%s\n' "$CHANGED" | python3 scripts/ci-affected.py)
get_field() { printf '%s\n' "$AFFECTED" | sed -n "s/^$1=//p" | head -1; }

TESTS=$(get_field tests)
PACKAGES=$(get_field packages)
GTK_PACKAGES=$(get_field gtk_packages)
TEST_ARGS=$(get_field test_args)
GTK_ARGS=$(get_field gtk_args)

echo "affected (vs origin/$BASE): tests=$TESTS"
[ -n "$PACKAGES" ] && echo "  crates: $PACKAGES"
[ -n "$GTK_PACKAGES" ] && echo "  gtk:    $GTK_PACKAGES"

run_cmd() {
    if [ "$DRY_RUN" = 1 ]; then
        echo "+ $*"
    else
        "$@"
    fi
}

if [ "$RUN_CHECKS" = 1 ]; then
    run_cmd scripts/check.sh
fi

if [ "$TESTS" = "none" ]; then
    echo "no Rust test suites affected."
elif [ "$FAST" = 1 ]; then
    run_cmd scripts/test-fast.sh
elif [ -n "$TEST_ARGS" ]; then
    # The session tests launch the PDF helper. Cargo's test graph does not build that executable.
    if [ "$TESTS" = all ] || [[ " $PACKAGES " == *" postio-session "* ]]; then
        run_cmd cargo build -p postio-extract-helper --bin postio-extract-helper
    fi
    # shellcheck disable=SC2086
    run_cmd cargo nextest run $TEST_ARGS --no-tests=pass
fi

if [ "$FAST" = 0 ] && [ -n "$GTK_ARGS" ]; then
    if command -v pkg-config >/dev/null 2>&1 && pkg-config --exists gtk4 2>/dev/null; then
        # shellcheck disable=SC2086
        run_cmd cargo nextest run $GTK_ARGS --no-tests=pass
    else
        echo "skipping GTK suites on this host (gtk4 unavailable): $GTK_PACKAGES"
    fi
fi

if [ "$FAST" = 1 ]; then set -- --fast; fi
MAC_INPUT=$(printf '%s\n' "$CHANGED" | python3 scripts/lib/mac_inputs.py "$@")
if [ -n "$MAC_INPUT" ]; then
    if [ "$(uname -s)" = "Darwin" ]; then
        run_cmd scripts/macos-test.sh "$@"
    else
        echo "$MAC_INPUT changed; run scripts/macos-test.sh on a Mac host."
    fi
fi
