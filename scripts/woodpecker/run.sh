#!/usr/bin/env bash
# One Woodpecker CI job (`.woodpecker/`): checks out the pipeline's commit in a persistent tree,
# sets up the pinned tools, and runs scripts/woodpecker/jobs/<job>.sh from that tree. Light jobs
# that build nothing run in Woodpecker's own checkout.
#
# Usage: scripts/woodpecker/run.sh <job> [--light]
set -euo pipefail

job=${1:?usage: scripts/woodpecker/run.sh <job> [--light]}
: "${CI_COMMIT_SHA:?not under Woodpecker}" "${CI_REPO_CLONE_URL:?}"
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
. "$here/lib.sh"
[ -f "$here/jobs/$job.sh" ] || die "unknown job: $job"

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
        *) wp_checkout "$job" ;;
    esac
    wp_toolchain
    wp_affected
fi
. "scripts/woodpecker/jobs/$job.sh"
