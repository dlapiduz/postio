#!/usr/bin/env bash
# The files this run's diff changed, one per line, from GITHUB_EVENT_NAME and GITHUB_EVENT_PATH.
# `--range` prints only `base...head`. Prints nothing when there is no range or the API does not
# answer: every reader treats an empty list as "build everything" (#1107).
#
# A merge group's diff is against the queue's base, so it holds every pull request ahead in the
# group plus this one (ADR 0051).
set -euo pipefail

event=${GITHUB_EVENT_NAME:-}
payload=${GITHUB_EVENT_PATH:-/dev/null}
field() { jq -r "$1 // empty" "$payload" 2>/dev/null || true; }

case "$event" in
    pull_request) base=$(field .pull_request.base.sha); head=$(field .pull_request.head.sha) ;;
    merge_group)  base=$(field .merge_group.base_sha);  head=$(field .merge_group.head_sha) ;;
    push)         base=$(field .before);                head=$(field .after) ;;
    *)            base=""; head="" ;;
esac

# A new branch's push has an all-zero `before`: no range to compare.
if [ -z "$base" ] || [ -z "$head" ] || [ -z "${base//0/}" ]; then
    exit 0
fi
if [ "${1:-}" = "--range" ]; then
    echo "$base...$head"
    exit 0
fi
gh api --paginate "repos/${GITHUB_REPOSITORY}/compare/$base...$head" \
    --jq '.files[].filename' 2>/dev/null || true
