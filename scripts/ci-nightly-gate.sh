#!/usr/bin/env bash
# `Nightly is green`: fails a pull request while main's latest full run is red, unless the pull
# request is labelled fixes-nightly. Env: GREEN and URL (from the job's ask step), EVENT, PR,
# MERGE_GROUP_REF, GITHUB_REPOSITORY, GH_TOKEN. Tested by `scripts/tests/test-ci-nightly-gate.py`.
set -euo pipefail

echo "latest full run on main green: ${GREEN}"
if [ "${GREEN}" = "true" ]; then
    echo "main's full suite is green."
    exit 0
fi
# A merge group carries no pull request number; its queue ref names the one at its tip (ADR 0051).
if [ "${EVENT}" = "merge_group" ]; then
    PR=$(printf '%s' "${MERGE_GROUP_REF:-}" | sed -n 's|.*/pr-\([0-9][0-9]*\)-[^/]*$|\1|p')
    if [ -z "$PR" ]; then
        echo "::error::main is red and no pull request could be read from ${MERGE_GROUP_REF:-an empty ref}."
        exit 1
    fi
elif [ "${EVENT}" != "pull_request" ]; then
    echo "main is red, and this is main's own run: the lock is for pull requests."
    exit 0
fi

# Asked now, not read from the event: a label added after the push is not in its payload, and a
# re-run replays that payload.
if ! labels=$(gh api "repos/${GITHUB_REPOSITORY}/pulls/${PR}" --jq '.labels[].name'); then
    echo "::error::could not read #${PR}'s labels, so it cannot be let through a red main."
    echo "Re-run this job once the API answers."
    exit 1
fi
if printf '%s\n' "$labels" | grep -qx 'fixes-nightly'; then
    echo "main is red and this pull request says it fixes it (fixes-nightly)."
    echo "It may merge; its merge runs the suite on main, and green unlocks the rest."
    exit 0
fi

echo "::error::main's full suite is red, so nothing merges until it is fixed."
echo
echo "The run:"
echo "  ${URL}"
echo
echo "A pull request runs the merge-path tier, budgeted to finish in minutes;"
echo "the integration suites, storyboards and coverage floors run on main after"
echo "every merge and every night. While that run is red nothing is checking"
echo "them, so nothing merges. The way through is the one pull request that"
echo "fixes it, labelled fixes-nightly:"
echo "  gh pr edit ${PR} --add-label fixes-nightly, then re-run this job"
echo "(scripts/issue-land.sh --fixes-nightly labels it as the PR opens)."
echo "If this change is that fix, label it. If not, wait for the one that is,"
echo "or be it."
exit 1
