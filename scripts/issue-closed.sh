#!/usr/bin/env bash
# Strip the claim labels from a closed issue; Woodpecker's `issue-closed` cron runs it for each
# closed issue still claimed (scripts/woodpecker/jobs/issue-closed.sh).
#
# Usage: scripts/issue-closed.sh <issue-number>
#
# On GitHub's close event because no local tool sees every close: auto-merge closes the issue after
# `issue-land.sh` has returned, the reaper drops the claim lock, and `issue-release.sh --stale`
# walks only locks, so `in-progress` and `ready` stayed on merged issues.
set -euo pipefail

source "$(dirname "${BASH_SOURCE[0]}")/lib/ready-labels.sh"

NUM="${1:?usage: issue-closed.sh <issue-number>}"

read -r STATE LABELS < <(gh issue view "$NUM" --json state,labels \
    --jq '"\(.state) \([.labels[].name] | join(","))"')

# Read now, not taken from the event: an issue reopened before this job ran is live work again.
if [ "$STATE" != "CLOSED" ]; then
    echo "#$NUM is $STATE again: leaving its labels."
    exit 0
fi

remove_args=()
for label in in-progress "${READY_LABELS[@]}"; do
    case ",${LABELS:-}," in
        *",$label,"*) remove_args+=(--remove-label "$label") ;;
    esac
done

if [ "${#remove_args[@]}" -eq 0 ]; then
    echo "#$NUM wears no claim label."
    exit 0
fi
gh issue edit "$NUM" "${remove_args[@]}" >/dev/null
echo "#$NUM: removed ${remove_args[*]}"
