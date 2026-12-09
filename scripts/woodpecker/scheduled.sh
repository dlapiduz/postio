# Sourced by the scheduled jobs (nightly, bench, mutants): scripts/ci-anything-new.sh's question,
# answered from a record on the agent instead of the Actions API. The record is one line,
# `<sha> <status>`, under $HOMELAB_CI_CACHE/postio/<name>-results/last.

wp_results_dir() {
    local dir="${HOMELAB_CI_CACHE:?}/postio/$1-results"
    mkdir -p "$dir"
    echo "$dir"
}

# Succeeds when the run should go ahead. Only a timer is ever skipped: anything else is someone
# asking. `--rerun-failed` runs a red record again over an unchanged tree, so it keeps being said.
wp_anything_new() {
    local name=$1 rerun_failed=${2:-} last sha status
    if [ "${CI_PIPELINE_EVENT:-}" != cron ]; then
        echo "triggered by ${CI_PIPELINE_EVENT:-nothing named}, not the timer: running"
        return 0
    fi
    last="$(wp_results_dir "$name")/last"
    if [ ! -s "$last" ]; then
        echo "no earlier $name run recorded: running"
        return 0
    fi
    read -r sha status < "$last"
    echo "previous $name run: $status at $sha; this run: $(git rev-parse HEAD)"
    if [ "$rerun_failed" = --rerun-failed ] && [ "$status" != success ]; then
        echo "the last run was $status: running"
        return 0
    fi
    if [ "$sha" = "$(git rev-parse HEAD)" ]; then
        echo "nothing has landed since: skipping"
        return 1
    fi
    echo "new commits since the last run: running"
}

# What a later timer compares against: runs over main only, never a pull request's.
wp_record_run() {
    local name=$1 status=$2
    case "${CI_PIPELINE_EVENT:-}:${CI_COMMIT_BRANCH:-}" in
        cron:*|push:main|manual:main) ;;
        *) return 0 ;;
    esac
    echo "$(git rev-parse HEAD) $status" > "$(wp_results_dir "$name")/last"
}

# Runs one part of a job and carries on: each part answers its own question, as the separate jobs
# did. `set -e` holds inside the subshell because it is not in a condition. WP_FAILED names the
# parts that failed.
WP_FAILED=""
wp_part() {
    local name=$1 rc
    shift
    section "$name"
    set +e
    ( set -e; "$@" )
    rc=$?
    set -e
    [ "$rc" = 0 ] || WP_FAILED="$WP_FAILED $name"
}

wp_finish() {
    local name=$1
    if [ -n "$WP_FAILED" ]; then
        wp_record_run "$name" failure
        die "failed:$WP_FAILED"
    fi
    wp_record_run "$name" success
}

# Succeeds when this run's commit is one main has moved past and the newer commit's own run (every
# push to main starts a nightly) tests all of it: the run then has nothing to add, and waiting its
# turn and running anyway held an agent slot for hours behind each merge. Never for a release's
# (its green stands in for the release's suite) or a pipeline whose files are unknown, and never
# while the last recorded run is red: that verdict stands until a later run replaces it.
wp_superseded() {
    local name=$1 tip head last sha status
    case "${CI_PIPELINE_EVENT:-}" in push | cron) ;; *) return 1 ;; esac
    if [ "${CI_PIPELINE_EVENT}" = push ]; then
        case "${CI_PIPELINE_FILES:-}" in
            "" | "[]") echo "this push's files are unknown: running"; return 1 ;;
            *'"Cargo.toml"'* | *'"docs/releases/'*) echo "a release's $name: running"; return 1 ;;
        esac
    fi
    git fetch --quiet --no-tags origin "+refs/heads/main:refs/remotes/origin/main" || return 1
    tip=$(git rev-parse origin/main)
    head=$(git rev-parse HEAD)
    [ "$tip" != "$head" ] || return 1
    git merge-base --is-ancestor "$head" "$tip" || return 1
    last="$(wp_results_dir "$name")/last"
    [ -s "$last" ] || return 1
    read -r sha status < "$last"
    if [ "$status" != success ]; then
        echo "the last $name run was $status at $sha: running"
        return 1
    fi
    echo "superseded: main is at $tip, whose own $name run tests this; skipping"
}
