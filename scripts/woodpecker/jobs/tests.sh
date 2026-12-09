# The unit and integration suites and doctests the diff reaches (ADR 0051), GTK crates excepted.
if [ "$(wp_out rust)" = no ]; then
    echo "nothing in this diff reaches a Rust compile"
    return 0
fi
scripts/install-nextest.sh
# Half the cores: the gtk workflow runs beside this one, and the 10 s budget is wall-clock.
export NEXTEST_TEST_THREADS=${NEXTEST_TEST_THREADS:-$(( $(wp_cpus) / 2 ))}
filter=$(wp_out filter)

# The -p lists are split on purpose.
test_args=$(wp_out test_args)
if [ -n "$test_args" ]; then
    # Built first and niced, so compiling never competes with the timed run that follows, here or
    # in another workflow.
    section "build the affected crates' tests"
    # shellcheck disable=SC2086
    nice -n 10 cargo nextest run --profile ci --no-run --no-tests=pass $test_args

    section "unit tests of the affected crates"
    # shellcheck disable=SC2086
    wp_timed dbus-run-session -- cargo nextest run --profile ci --no-tests=pass --lib $test_args \
        -E "$filter"
    scripts/ci-test-budget.py target/nextest/ci/junit.xml 10

    section "integration suites of the affected crates"
    # shellcheck disable=SC2086
    # Unbudgeted: niced, so the agent's timed runs come first.
    nice -n 10 dbus-run-session -- cargo nextest run --profile ci --no-tests=pass $test_args \
        -E "($filter) & not kind(lib)"
fi

doc_args=$(wp_out doc_args)
if [ -n "$doc_args" ]; then
    # nextest does not run doctests, and does not say so.
    section "doctests"
    # shellcheck disable=SC2086
    nice -n 10 dbus-run-session -- cargo test --doc $doc_args
fi

section "review bundle self-test"
python3 scripts/tests/test-review-bundle-paths.py
