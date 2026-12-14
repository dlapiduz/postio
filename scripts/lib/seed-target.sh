# Seeding a worktree's target/debug from a sibling's (#1102), shared by `issue-claim.sh` and
# `worktree-seed.sh` (#1717).
# Reads REPO_ROOT and WORKTREES, and COLD if set; sets SEEDED, SEED_CANDIDATE and SEED_FAILURE.
# Needs lib/drop-workspace-artifacts.sh sourced first.
# Sourced, not executed: every caller shares one `set -euo pipefail`.

# Copy a directory, sharing blocks where the filesystem can: `cp -a --reflink=auto` is GNU and BSD
# `cp` rejects it (#1208); APFS clones with `cp -c`; plain `cp -R` last.
# Decided once on a scratch directory: a candidate that cannot be copied must fail once so
# `seed_target` falls through to an older sibling (#1190).
CP_CLONE_FLAGS=""
detect_clone_flags() {
    local probe
    probe="$(mktemp -d)" || { CP_CLONE_FLAGS="-R"; return; }
    mkdir -p "$probe/src"
    if cp -a --reflink=auto "$probe/src" "$probe/gnu" 2>/dev/null; then
        CP_CLONE_FLAGS="-a --reflink=auto"
    elif cp -Rc "$probe/src" "$probe/bsd" 2>/dev/null; then
        CP_CLONE_FLAGS="-Rc"
    else
        CP_CLONE_FLAGS="-R"
    fi
    rm -rf "$probe"
}

clone_tree() { # <src> <dst>
    [ -n "$CP_CLONE_FLAGS" ] || detect_clone_flags
    # Unquoted on purpose: the flags are this script's own, and one of them is
    # two words.
    # shellcheck disable=SC2086
    cp $CP_CLONE_FLAGS "$1" "$2"
}

# Copy, never share, so writers cannot race on one target directory (#76).
# The newest sibling is also the likeliest to be mid-write, so retry older ones (#1191).
SEEDED=""
# Set as soon as a candidate is found, whatever `cp` does, to tell a failed seed from "nothing to
# try" (#1190).
SEED_CANDIDATE=""
# The first candidate's failure, "<path>: <cp's stderr>", kept: the newest candidate is the
# likeliest to be mid-write (#1191).
SEED_FAILURE=""
seed_target() { # <tree>
    [ "${COLD:-0}" = 0 ] || return 0
    [ "${POSTIO_CLAIM_SEED:-1}" != 0 ] || return 0
    local candidate deps_dirs="" deps src started error
    # Every sibling, not only `issue-*` trees: a spec branch or lane is as good a seed (#1717).
    for candidate in "$WORKTREES"/*/target/debug "$REPO_ROOT/target/debug"; do
        [ "$candidate" != "$1/target/debug" ] || continue
        # Cargo 1.100 stores units under build/ and may never create deps/.
        if [ -d "$candidate/deps" ]; then
            deps_dirs="$deps_dirs $candidate/deps"
        elif [ -d "$candidate/build" ]; then
            deps_dirs="$deps_dirs $candidate/build"
        fi
    done
    [ -n "$deps_dirs" ] || return 0
    # Try every candidate, newest first, rather than only the newest: a
    # sibling with an active build in it (the newest is the likeliest to)
    # fails a `cp -a` reading it mid-write, and giving up there paid a cold
    # build for a problem the next-newest candidate did not have (#1191).
    # shellcheck disable=SC2086 -- worktree paths carry no spaces, by construction
    for deps in $(ls -td $deps_dirs 2>/dev/null); do
        src="${deps%/*}"
        [ -n "$src" ] || continue
        SEED_CANDIDATE="$src"
        mkdir -p "$1/target"
        started=$(date +%s)
        if error="$(clone_tree "$src" "$1/target/debug" 2>&1)"; then
            drop_workspace_artifacts "$1/target"
            SEEDED="$src ($(( $(date +%s) - started ))s)"
            return 0
        fi
        rm -rf "$1/target/debug"
        [ -n "$SEED_FAILURE" ] || SEED_FAILURE="$src: $error"
    done
}
