# The unit tests and doctests the diff reaches (ADR 0051), GTK crates excepted; the integration
# suites are the integration workflow's, beside this one. Run from the build workflow's binaries.
if [ "$(wp_out rust)" = no ]; then
    echo "nothing in this diff reaches a Rust compile"
    return 0
fi
scripts/install-nextest.sh
filter=$(wp_out filter)

if [ -n "$(wp_out test_args)" ]; then
    section "unit tests of the affected crates"
    # shellcheck disable=SC2086
    wp_timed dbus-run-session -- cargo nextest run --profile ci --no-tests=pass \
        $POSTIO_NEXTEST_RUN_ARGS \
        -E "($filter) & kind(lib) & not (package(postio-gtk) | package(postio-widgets))"
    wp_budget "$(wp_store)/ci/junit.xml" 10
fi

doc_args=$(wp_out doc_args)
if [ -n "$doc_args" ]; then
    # nextest does not run doctests, and does not say so. They compile here, against the libraries
    # the build left in this tree.
    section "doctests"
    # shellcheck disable=SC2086
    nice -n 19 dbus-run-session -- cargo test --doc $doc_args
fi

section "review bundle self-test"
python3 scripts/tests/test-review-bundle-paths.py
