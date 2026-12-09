# Sourced by scripts/woodpecker/run.sh. Portable to macOS's bash 3.2: no associative arrays, no
# flock, no nproc.

section() { printf '\n=== %s ===\n' "$*"; }

die() {
    echo "error: $*" >&2
    exit 1
}

wp_cpus() { getconf _NPROCESSORS_ONLN 2>/dev/null || echo 4; }

# A lock that a killed run cannot leave behind. flock where there is one (the Linux agent runs each
# workflow in its own container, where another's pid is invisible; the kernel drops the lock with
# the container); elsewhere a directory holding the holder's pid.
wp_try_lock() {
    local dir=$1 holder
    if command -v flock >/dev/null 2>&1; then
        exec 9>"$dir.flock"
        flock -n 9 && return 0
        exec 9>&-
        return 1
    fi
    if ! mkdir "$dir" 2>/dev/null; then
        holder=$(cat "$dir/pid" 2>/dev/null || true)
        # A zombie answers kill -0: the agent never reaps a cancelled step's shell.
        [ -n "$holder" ] && kill -0 "$holder" 2>/dev/null &&
            [ "$(ps -o stat= -p "$holder" 2>/dev/null | cut -c1)" != Z ] && return 1
        rm -rf "$dir"
        mkdir "$dir" 2>/dev/null || return 1
    fi
    echo $$ > "$dir/pid"
    WP_LOCKS="${WP_LOCKS:-} $dir"
    trap 'for l in $WP_LOCKS; do rm -rf "$l"; done' EXIT
}

# Woodpecker kills a cancelled step's shell but not what it started: nextest, test binaries and the
# setsid'd mutters the headless runner brings up live on in the tree. Stops this user's processes
# working in <tree> or using <runtime-dir>, before a new job takes the tree over. Linux only (/proc).
wp_reap() {
    local tree=$1 runtime=$2 proc pid cwd
    [ -d /proc/self ] || return 0
    for proc in /proc/[0-9]*; do
        pid=${proc#/proc/}
        [ "$pid" = "$$" ] && continue
        [ -O "$proc" ] || continue
        cwd=$(readlink "$proc/cwd" 2>/dev/null || true)
        case "$cwd" in
            "$tree" | "$tree"/*) ;;
            *) { tr '\0' '\n' < "$proc/environ"; } 2>/dev/null | grep -qx "XDG_RUNTIME_DIR=$runtime" || continue ;;
        esac
        kill -9 "$pid" 2>/dev/null && echo "stopped $pid, left over from a cancelled run"
    done
    return 0
}

# A persistent checkout under $HOMELAB_CI_CACHE/postio, so cargo's build stays warm: Woodpecker's
# own checkout is a fresh random directory per workflow, and cargo keys a build on its path. Jobs
# that compile share the `build` pool, so each of its trees is a full workspace build and a job
# rebuilds only what differs from the last commit built there; jobs that don't (checks, docs, ...)
# use `aux`, so they never leave a compiling job a cold tree. HOMELAB_CI_TREES trees per pool.
# Leaves the shell in the checkout and sets WP_TREE.
wp_checkout() {
    local job=$1 pool=${2:-build} cache slot ref head trees
    cache=${HOMELAB_CI_CACHE:?the agent exports HOMELAB_CI_CACHE}/postio
    trees=${HOMELAB_CI_TREES:-2}
    mkdir -p "$cache"
    while :; do
        slot=1
        while [ "$slot" -le "$trees" ]; do
            if wp_try_lock "$cache/$pool-$slot.lock"; then
                # Handed to a pipeline's tests (wp_handoff): its binaries run in place, so it is
                # not checked out again until they finish, or the reservation is an hour stale.
                if [ -n "$(find "$cache/$pool-$slot.reserved" -mmin -60 2>/dev/null)" ]; then
                    exec 9>&-
                else
                    rm -f "$cache/$pool-$slot.reserved"
                    break 2
                fi
            fi
            slot=$((slot + 1))
        done
        sleep 5
    done
    WP_TREE="$cache/$pool-$slot"
    echo "job $job in $WP_TREE"
    # The headless test runner keeps compositor sockets and start locks in XDG_RUNTIME_DIR; one per
    # tree keeps two workflows apart, and a cancelled run's lock no longer makes every later test
    # binary wait out its timeout.
    if [ "$(uname -s)" = Linux ]; then
        export XDG_RUNTIME_DIR="$WP_TREE.run"
        wp_reap "$WP_TREE" "$XDG_RUNTIME_DIR"
        rm -rf "$XDG_RUNTIME_DIR"
        mkdir -m 700 "$XDG_RUNTIME_DIR"
    fi

    [ -d "$WP_TREE/.git" ] || git clone --quiet --no-checkout "$CI_REPO_CLONE_URL" "$WP_TREE"
    cd "$WP_TREE"
    # The weekly prune goes by the directory's age; a tree in use must never look abandoned.
    touch "$WP_TREE"
    git remote set-url origin "$CI_REPO_CLONE_URL"
    ref=${CI_COMMIT_REF:-refs/heads/main}
    git fetch --quiet --no-tags origin "+$ref:refs/ci/head" \
        "+refs/heads/main:refs/remotes/origin/main"
    head=$CI_COMMIT_SHA
    # A pull request's merge ref tests it merged with its base, as GitHub Actions did; use it only
    # while it still merges this pipeline's head.
    case "$ref" in
        refs/pull/*/merge)
            if [ "$(git rev-parse refs/ci/head^2 2>/dev/null)" = "$CI_COMMIT_SHA" ]; then
                head=$(git rev-parse refs/ci/head)
            fi
            ;;
    esac
    git cat-file -e "$head^{commit}" 2>/dev/null || git fetch --quiet --no-tags origin "$CI_COMMIT_SHA"
    git checkout --quiet --force --detach "$head"
    # The warm builds this checkout exists for: cargo's and SwiftPM's.
    git clean -ffdxq -e /target/ -e /macos/.build/
    mkdir -p target
    wp_scratch
    wp_changed_files > target/ci-changed-files
    WP_CHANGED="$WP_TREE/target/ci-changed-files"
    echo "event $WP_EVENT, $(wc -l < "$WP_CHANGED" | tr -d ' ') changed files"
}

# A light job's checkout is Woodpecker's shallow one, without origin/main: no base is found and the
# list is empty, which every reader takes as "everything".
# Tests' scratch on the agent's RAM disk (HOMELAB_CI_TMP): their SQLite stores and demo seeds on a
# spinning disk took 27 s instead of 0.9 s, past the merge path's 10 s budget. TMPDIR wins over
# .cargo/config.toml's target/tmp (not forced); target/test-home (scripts/test-home.sh) is a link.
# target/tmp stays a real directory: git won't answer check-ignore past a symlink.
wp_scratch() {
    local scratch
    [ -n "${HOMELAB_CI_TMP:-}" ] || return 0
    scratch="$HOMELAB_CI_TMP/$(basename "$WP_TREE")"
    rm -rf "$scratch" target/tmp target/test-home
    mkdir -p "$scratch/tmp" "$scratch/test-home" target/tmp
    ln -s "$scratch/test-home" target/test-home
    export TMPDIR="$scratch/tmp"
}

# The event as postio's scripts name it (`pull_request`, `merge_group`, `push`, `schedule`,
# `workflow_dispatch`), and the diff it obliges CI to check. An empty list checks everything.
wp_changed_files() {
    local base=""
    case "${CI_PIPELINE_EVENT:-}" in
        pull_request|pull_request_metadata)
            WP_EVENT=pull_request
            base=$(git merge-base "origin/${CI_COMMIT_TARGET_BRANCH:-main}" HEAD 2>/dev/null || true)
            ;;
        push)
            case "${CI_COMMIT_BRANCH:-}" in
                gh-readonly-queue/*)
                    WP_EVENT=merge_group
                    base=$(git merge-base origin/main HEAD 2>/dev/null || true)
                    ;;
                *)
                    WP_EVENT=push
                    base=${CI_PREV_COMMIT_SHA:-}
                    ;;
            esac
            ;;
        cron) WP_EVENT=schedule ;;
        *) WP_EVENT=workflow_dispatch ;;
    esac
    export WP_EVENT
    if [ -n "${base//0/}" ] && git cat-file -e "$base^{commit}" 2>/dev/null; then
        git diff --name-only "$base" HEAD
    fi
}

# The pull request this pipeline is for, if any: a merge group's queue branch names the one at its
# tip (`gh-readonly-queue/main/pr-123-<sha>`).
wp_pr_number() {
    if [ -n "${CI_COMMIT_PULL_REQUEST:-}" ]; then
        echo "$CI_COMMIT_PULL_REQUEST"
        return
    fi
    case "${CI_COMMIT_BRANCH:-}" in
        gh-readonly-queue/*) echo "${CI_COMMIT_BRANCH}" | sed -n 's|.*/pr-\([0-9]*\)-.*|\1|p' ;;
    esac
}

# The repository's pinned tools (mise.toml), the linker shims, and cargo's settings for a machine
# that is all CI's.
# mise.toml's pinned tools (python, gh, jq, sccache), installed once per version on the agent.
wp_tools() {
    mise trust --quiet --yes mise.toml
    mise install --quiet --yes
    eval "$(mise env --shell bash)"
    export CI=true GITHUB_REPOSITORY=${CI_REPO:-dlapiduz/postio}
}

wp_toolchain() {
    # Self-tests build throwaway crates outside this tree, where rust-toolchain.toml doesn't reach;
    # a hosted runner has a default toolchain, the agent's rustup otherwise has none.
    rustup default "$(sed -n 's/^channel *= *"\(.*\)"/\1/p' rust-toolchain.toml)" >/dev/null
    wp_tools
    scripts/install-shims.sh >/dev/null
    # One sccache server per cache directory: containers can't share the VM's one daemon, and a
    # tree is only ever built by one container at a time.
    if [ -f /.dockerenv ]; then
        export SCCACHE_DIR="$WP_TREE.sccache"
    fi
    CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-$(wp_cpus)}
    export CARGO_BUILD_JOBS CARGO_TERM_COLOR=always CARGO_INCREMENTAL=0 RUST_BACKTRACE=1
    export POSTIO_TEST_PATIENCE=3
    # Mesa's software renderer starts a thread per core in every GTK process and compositor; eight
    # GTK cases at once ran over a hundred. Two each: the postio-gtk suite 163 s -> 155 s, slowest
    # case 16.0 s -> 13.5 s, same load; the pixels don't change.
    export LP_NUM_THREADS=${LP_NUM_THREADS:-2}
    # One token pool for every cargo on the agent (#1104): two workflows share its cores instead of
    # each claiming all of them, which is what runs the box out of memory.
    if [ "$(uname -s)" = Linux ]; then
        export POSTIO_JOBSERVER_TOKENS=${POSTIO_JOBSERVER_TOKENS:-$(wp_cpus)}
        # In the container's own /tmp. A pool on the shared cache mount can't be shared: its holder's
        # pid is in the container that started it, so every other container saw it dead, deleted the
        # fifo under the builds using it and made its own, and two starting at once collided
        # (`mkfifo: ... File exists`).
        export POSTIO_JOBSERVER_DIR=${POSTIO_JOBSERVER_DIR:-/tmp/postio-jobserver}
        eval "$(scripts/jobserver.sh env)"
    fi
}

# `key=value` lines from scripts/ci-changes.sh and scripts/ci-affected.py, read with wp_out.
wp_affected() {
    {
        scripts/ci-changes.sh "$WP_EVENT" < "$WP_CHANGED"
        scripts/ci-affected.py < "$WP_CHANGED"
    } > target/ci-affected
    WP_AFFECTED="$WP_TREE/target/ci-affected"
}

wp_out() { sed -n "s/^$1=//p" "$WP_AFFECTED" | tail -n 1; }

# The GitHub token jobs that call the API need: the `github_token` Woodpecker secret.
wp_need_gh() {
    : "${GITHUB_TOKEN:?this workflow needs the github_token secret}"
    export GH_TOKEN=$GITHUB_TOKEN
}

# Focus's storyboard passes. Each case plays its share of the catalogue on one core, so one process
# for the whole catalogue leaves the agent idle for an hour: build once, then play
# WP_STORYBOARD_SHARDS shards at once, each on its own compositor (POSTIO_STORYBOARD_SHARD=k/n).
# Arguments: the command each shard runs, which reads the shard from the environment.
wp_storyboards() {
    local shards=${WP_STORYBOARD_SHARDS:-$(( $(wp_cpus) / 4 > 2 ? $(wp_cpus) / 4 : 2 ))}
    local k pid pids="" rc=0
    cargo nextest run -p postio-gtk --test focus_suite --profile ci-storyboards --no-run
    # The attachment text helper must be built, or a PDF's words are found nowhere (#2178).
    cargo build -p postio-extract-helper --bin postio-extract-helper
    for k in $(seq 1 "$shards"); do
        # niced: they share the agent with other workflows' merge-path tests, whose 10 s budget
        # is wall-clock, and the shards have no budget of their own.
        # Shards share a container, so each its own database scratch: postio-storage's sweep
        # reclaims by count across one root, and took another shard's template mid-copy.
        POSTIO_STORYBOARD_SHARD="$k/$shards" POSTIO_TEST_DISPLAY="postio-storyboards-$k" \
            POSTIO_TEST_SCRATCH="${TMPDIR:-/tmp}/scratch-shard-$k" \
            nice -n 19 dbus-run-session -- "$@" > "$WP_TREE/target/storyboards-$k.log" 2>&1 &
        pids="$pids $!"
    done
    k=0
    for pid in $pids; do
        k=$((k + 1))
        if wait "$pid"; then
            section "storyboard shard $k/$shards: passed"
            tail -n 5 "$WP_TREE/target/storyboards-$k.log"
        else
            section "storyboard shard $k/$shards: FAILED"
            cat "$WP_TREE/target/storyboards-$k.log"
            rc=1
        fi
    done
    return "$rc"
}

# Runs a test run whose report a wall-clock budget reads on one of the agent's WP_TIMED_SLOTS timed
# slots (two), each on half the cores. One slot was the rule while every workflow compiled beside
# them (two timed runs and the compiles pushed cases past their budget); with the batch's binaries
# built once before its tests start (wp_handoff), a batch's two GTK partitions share the cores
# between them, and a case pushed over by a neighbour is timed again alone (wp_budget).
wp_timed() {
    local dir=${HOMELAB_CI_CACHE:-/tmp}/postio slots=${WP_TIMED_SLOTS:-2} started slot lock rc
    if ! command -v flock >/dev/null 2>&1; then
        "$@"
        return
    fi
    started=$(date +%s)
    while :; do
        slot=1
        while [ "$slot" -le "$slots" ]; do
            lock=$dir/timed.lock
            [ "$slot" -gt 1 ] && lock=$dir/timed-$slot.lock
            exec 7>"$lock"
            flock -n 7 && break 2
            exec 7>&-
            slot=$((slot + 1))
        done
        sleep 2
    done
    echo "(waited $(( $(date +%s) - started ))s for a timed slot; slot $slot of $slots)"
    rc=0
    (
        # Half the cores: a GTK case brings up its own compositor, and sixteen at once put 34 of
        # them past their budget.
        NEXTEST_TEST_THREADS=$(( $(wp_cpus) / 2 ))
        export NEXTEST_TEST_THREADS
        "$@"
    ) || rc=$?
    exec 7>&-
    return "$rc"
}

# The same, alone: every timed slot held, so no other timed run is beside it. A budget's second look
# (wp_budget) asks this; under one slot of two, a case 34 s in the suite took 21 s "alone".
wp_timed_alone() {
    local dir=${HOMELAB_CI_CACHE:-/tmp}/postio slots=${WP_TIMED_SLOTS:-2} started
    if ! command -v flock >/dev/null 2>&1; then
        "$@"
        return
    fi
    started=$(date +%s)
    (
        # In slot order, as wp_timed tries them: two callers can never each hold what the other
        # waits for.
        slot=1
        while [ "$slot" -le "$slots" ]; do
            lock=$dir/timed.lock
            [ "$slot" -gt 1 ] && lock=$dir/timed-$slot.lock
            eval "exec $((10 + slot))>\"\$lock\""
            flock $((10 + slot))
            slot=$((slot + 1))
        done
        echo "(waited $(( $(date +%s) - started ))s for every timed slot)"
        "$@"
    )
}

# cargo deny, one at a time on the agent: its advisory database in the shared cargo home is a git
# checkout, and a run killed mid-fetch (a cancelled pipeline) left index.lock, failing every run
# after it. Under the lock no other run can be fetching, so a lock file found there is stale.
wp_deny() {
    local lock=${HOMELAB_CI_CACHE:-/tmp}/postio/cargo-deny.lock
    if ! command -v flock >/dev/null 2>&1; then
        cargo deny "$@"
        return
    fi
    (
        flock 9
        find "${CARGO_HOME:-$HOME/.cargo}/advisory-dbs" -maxdepth 3 -name index.lock -delete 2>/dev/null
        cargo deny "$@"
    ) 9>"$lock"
}

# The merge path's wall-clock budget (scripts/ci-test-budget.py on <junit>, <seconds>), with a
# case over it timed again alone (wp_timed_alone), before it fails the run: on a shared agent the
# suite's own parallel cases and other workflows' work slow cases that take seconds alone
# (open_message's hundredth open: 6 s alone, 35 s in the suite). One still over budget alone fails,
# as a failure still failing alone does in scripts/test-with-flake-retry.sh (#886).
wp_budget() {
    local junit=$1 limit=$2 out secs binary name rc=0
    if out=$(scripts/ci-test-budget.py "$junit" "$limit" 2>&1); then
        printf '%s\n' "$out"
        return 0
    fi
    printf '%s\n' "$out"
    while read -r secs binary name; do
        [ -n "$name" ] || continue
        echo "timing again alone: $binary $name (${secs} s in the suite)"
        # shellcheck disable=SC2086
        wp_timed_alone dbus-run-session -- cargo nextest run --profile ci ${POSTIO_NEXTEST_RUN_ARGS:-} \
            $([ -n "${POSTIO_NEXTEST_RUN_ARGS:-}" ] || echo "-p ${binary%%::*}") \
            -E "binary_id($binary) & test(=$name)" >/dev/null 2>&1 || { rc=1; continue; }
        scripts/ci-test-budget.py "$(wp_store)/ci/junit.xml" "$limit" || rc=1
    done < <(printf '%s\n' "$out" | sed -n 's/^ *\([0-9.]*\) s  \([^ ]*\) \(.*\)$/\1 \2 \3/p')
    return "$rc"
}

# Where nextest keeps a run's reports: a consumer of a handed-off build has its own (wp_attach).
wp_store() { echo "${POSTIO_NEXTEST_STORE:-${CARGO_TARGET_DIR:-target}/nextest}"; }

# Build once, test in parallel. The build workflow (jobs/build.sh) compiles every test binary a
# batch's diff reaches in one tree with the whole agent, lists them for nextest, and hands the tree
# to its pipeline; tests, gtk and integration (wp_attach) run those binaries where they were built,
# compiling nothing. In place, not copied: tests read paths compiled into them
# (env!("CARGO_MANIFEST_DIR"), CARGO_BIN_EXE_*), which name this tree. The tree is reserved until
# every consumer (WP_CONSUMERS, the steps of .woodpecker/{tests,gtk,integration}.yaml) has finished,
# or for an hour after the last of them started, if one never says so.
WP_CONSUMERS="tests gtk-1 gtk-2 integration-1 integration-2"

wp_handoff_dir() { echo "${HOMELAB_CI_CACHE:?}/postio/handoff/${CI_PIPELINE_NUMBER:?}"; }

# In the build workflow, after wp_affected: what a consumer reads instead of checking out.
wp_handoff() {
    local dir
    dir=$(wp_handoff_dir)
    # Handoffs older than a day belong to pipelines long finished.
    find "$(dirname "$dir")" -mindepth 1 -maxdepth 1 -mmin +1440 -exec rm -rf {} + 2>/dev/null ||
        true
    rm -rf "$dir"
    mkdir -p "$dir/done"
    cp "$WP_AFFECTED" "$dir/ci-affected"
    cp "$WP_CHANGED" "$dir/ci-changed-files"
    echo "$WP_EVENT" > "$dir/event"
    echo "$WP_TREE" > "$dir/tree"
    WP_HANDOFF=$dir
}

# The reservation, written while the build still holds the tree's lock: no other job takes it in
# between.
wp_reserve() { echo "${CI_PIPELINE_NUMBER:?}" > "$WP_TREE.reserved"; }

# A consumer's checkout: the build's tree, read where it is, with a runtime dir, scratch and nextest
# store of its own. Arguments: the job, and its partition (k/n) if any.
wp_attach() {
    local job=$1 part=${2:-} own
    WP_HANDOFF=$(wp_handoff_dir)
    [ -f "$WP_HANDOFF/tree" ] ||
        die "no build handed pipeline $CI_PIPELINE_NUMBER a tree ($WP_HANDOFF)"
    WP_TREE=$(cat "$WP_HANDOFF/tree")
    WP_CONSUMER=$job${part:+-${part%/*}}
    [ -f "$WP_TREE.reserved" ] && touch "$WP_TREE.reserved"
    trap wp_release EXIT
    cd "$WP_TREE"
    echo "job $WP_CONSUMER runs the binaries built in $WP_TREE"
    own="${HOMELAB_CI_TMP:-${TMPDIR:-/tmp}}/$(basename "$WP_TREE")-$WP_CONSUMER"
    rm -rf "$own"
    mkdir -p "$own/tmp" "$own/nextest"
    export TMPDIR="$own/tmp"
    if [ "$(uname -s)" = Linux ]; then
        export XDG_RUNTIME_DIR="/tmp/postio-run-$WP_CONSUMER"
        rm -rf "$XDG_RUNTIME_DIR"
        mkdir -m 700 "$XDG_RUNTIME_DIR"
    fi
    WP_CHANGED="$WP_HANDOFF/ci-changed-files"
    WP_AFFECTED="$WP_HANDOFF/ci-affected"
    WP_EVENT=$(cat "$WP_HANDOFF/event")
    export WP_EVENT
    # The repository's nextest config, with this consumer's store: two consumers' reports in the
    # tree's target/nextest overwrote each other.
    { cat .config/nextest.toml; printf '\n[store]\ndir = "%s"\n' "$own/nextest/store"; } \
        > "$own/nextest/nextest.toml"
    export POSTIO_NEXTEST_STORE="$own/nextest/store"
    export POSTIO_NEXTEST_RUN_ARGS="--config-file $own/nextest/nextest.toml \
--binaries-metadata $WP_HANDOFF/binaries.json --cargo-metadata $WP_HANDOFF/cargo-metadata.json"
    WP_PARTITION=${part:+--partition hash:$part}
}

# On a consumer's exit: the tree goes back to the pool once every consumer has finished.
wp_release() {
    local name
    touch "$WP_HANDOFF/done/$WP_CONSUMER" 2>/dev/null || return 0
    for name in $WP_CONSUMERS; do
        [ -f "$WP_HANDOFF/done/$name" ] || return 0
    done
    rm -f "$WP_TREE.reserved"
    echo "every consumer of $WP_TREE has finished; it is free"
}
