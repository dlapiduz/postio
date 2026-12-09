# Woodpecker sees no issue events, so a cron sweeps what GitHub's close event used to: closed issues
# still wearing a claim label (#328). scripts/issue-closed.sh re-reads each one before touching it.
wp_need_gh
export GH_REPO=$GITHUB_REPOSITORY
. scripts/lib/ready-labels.sh
for label in in-progress "${READY_LABELS[@]}"; do
    gh issue list --state closed --label "$label" --limit 200 --json number --jq '.[].number'
done | sort -un | while read -r number; do
    scripts/issue-closed.sh "$number"
done
