# The unit tests and doctests the diff reaches (ADR 0051), GTK crates excepted; the integration
# suites are the integration workflow's, beside this one.
if [ "$(wp_out rust)" = no ]; then
    echo "nothing in this diff reaches a Rust compile"
    return 0
fi
scripts/install-nextest.sh
filter=$(wp_out filter)

# The -p lists are split on purpose.
test_args=$(wp_out test_args)
if [ -n "$test_args" ]; then
    # Built first and niced, so compiling never competes with the timed run that follows, here or
    # in another workflow.
    section "build the affected crates' tests"
    # shellcheck disable=SC2086
    nice -n 19 cargo nextest run --profile ci --no-run --no-tests=pass --lib $test_args

    section "unit tests of the affected crates"
    # shellcheck disable=SC2086
    wp_timed dbus-run-session -- cargo nextest run --profile ci --no-tests=pass --lib $test_args \
        -E "$filter"
    scripts/ci-test-budget.py target/nextest/ci/junit.xml 10
fi

doc_args=$(wp_out doc_args)
if [ -n "$doc_args" ]; then
    # nextest does not run doctests, and does not say so.
    section "doctests"
    # shellcheck disable=SC2086
    nice -n 19 dbus-run-session -- cargo test --doc $doc_args
fi

section "review bundle self-test"
python3 scripts/tests/test-review-bundle-paths.py
