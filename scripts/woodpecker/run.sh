#!/usr/bin/env bash
# One Woodpecker CI job (`.woodpecker/`): checks out the pipeline's commit in a persistent tree,
# sets up the pinned tools, and runs scripts/woodpecker/jobs/<job>.sh from that tree. Light jobs
# that build nothing run in Woodpecker's own checkout.
#
# Usage: scripts/woodpecker/run.sh <job> [--light | <k>/<n>]
#
# tests, gtk and integration run the binaries the pipeline's build workflow made, in its tree
# (wp_attach in lib.sh); a <k>/<n> runs the k-th of n partitions of the job's tests.
set -euo pipefail

job=${1:?usage: scripts/woodpecker/run.sh <job> [--light | <k>/<n>]}
: "${CI_COMMIT_SHA:?not under Woodpecker}" "${CI_REPO_CLONE_URL:?}"
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
. "$here/lib.sh"
[ -f "$here/jobs/$job.sh" ] || die "unknown job: $job"

# A pull request's storyboards: Woodpecker lists its files (CI_PIPELINE_FILES; unset past its cap,
# `[]` when unknown). None under storyboards/ means nothing to play, settled without holding a
# build tree a compiling job is waiting for.
if [ "$job" = storyboards ] && case "${CI_PIPELINE_EVENT:-}" in pull_request*) true ;; *) false ;; esac &&
    [ -n "${CI_PIPELINE_FILES:-}" ] && [ "$CI_PIPELINE_FILES" != "[]" ] &&
    ! printf '%s' "$CI_PIPELINE_FILES" | grep -qE '"storyboards/[^"]*\.toml"'; then
    echo "this pull request changes no storyboard; the whole catalogue runs in the nightly"
    exit 0
fi

if [ "${2:-}" = --light ]; then
    WP_TREE=$(cd "$here/../.." && pwd)
    cd "$WP_TREE"
    # Not in the checkout: Woodpecker's clone writes it as another user than the steps run as.
    WP_CHANGED=$(mktemp "${TMPDIR:-/tmp}/ci-changed-files.XXXXXX")
    wp_changed_files > "$WP_CHANGED"
    wp_tools
else
    case "$job" in
        checks | docs | supply-chain | flatpak) wp_checkout "$job" aux ;;
        tests | gtk | integration) wp_attach "$job" "${2:-}" ;;
        *) wp_checkout "$job" ;;
    esac
    # The library this tree's job scripts were written against: the checkout can be newer than the
    # pull request branch this script was loaded from (a merge ref carries main's job scripts).
    . scripts/woodpecker/lib.sh
    wp_toolchain
    case "$job" in
        tests | gtk | integration) ;; # the build's, in the handoff
        *) wp_affected ;;
    esac
fi
. "scripts/woodpecker/jobs/$job.sh"
