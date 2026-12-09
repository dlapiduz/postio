# The nightly's whole run on a pull request labelled `full-suite`; agents never ask, because the full
# suite runs on main after every merge. Passes in seconds without the label, so it can be required.
# A label change arrives as `pull_request_metadata` and reports under the same check name
# (ci/woodpecker/full-suite); other metadata changes don't start this workflow at all.

requested=no
case "${CI_PIPELINE_EVENT:-}" in
    manual) requested=yes ;;
    pull_request|pull_request_metadata)
        case ",${CI_COMMIT_PULL_REQUEST_LABELS:-}," in *,full-suite,*) requested=yes ;; esac
        ;;
esac

if [ "$requested" != yes ]; then
    echo "Not requested. Label the pull request full-suite to run it."
    return 0
fi

echo "Requested (${CI_PIPELINE_EVENT}): running the full suite on this ref."
bash "$WP_TREE/scripts/woodpecker/run.sh" nightly
