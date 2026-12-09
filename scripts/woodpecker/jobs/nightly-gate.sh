# `Nightly is green`: the newest completed Woodpecker nightly on main decides (a pending one is
# still running, so the one before it counts; a cancelled one gave no verdict, as on Actions). No
# run to judge, or no API answer, lets it through as before; scripts/ci-nightly-gate.sh holds the
# rule and the fixes-nightly escape.
wp_need_gh
green=true
url=""
contexts='^ci/woodpecker/((push|cron)/)?nightly$'
for sha in $(gh api "repos/$GITHUB_REPOSITORY/commits?sha=main&per_page=30" --jq '.[].sha' 2>/dev/null || true); do
    state=$(gh api "repos/$GITHUB_REPOSITORY/commits/$sha/status" --jq \
        "[.statuses[] | select(.context | test(\"$contexts\")) | select(.state != \"pending\")
          | select((.description // \"\") | test(\"canceled\") | not)][0] | \"\(.state) \(.target_url)\"" \
        2>/dev/null || true)
    case "$state" in
        ""|null|"null null") continue ;;
        success\ *) url=${state#* } ;;
        *) green=false; url=${state#* } ;;
    esac
    echo "latest completed nightly on main: ${state%% *} at $sha"
    break
done
GREEN=$green URL=$url EVENT=$WP_EVENT PR=$(wp_pr_number) MERGE_GROUP_REF=${CI_COMMIT_BRANCH:-} \
    scripts/ci-nightly-gate.sh
