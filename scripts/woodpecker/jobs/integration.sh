# The integration suites the diff reaches (ADR 0051), GTK crates excepted. No budget reads them, so
# they run niced on half the cores, beside the tests and gtk workflows' timed runs.
if [ "$(wp_out rust)" = no ]; then
    echo "nothing in this diff reaches a Rust compile"
    return 0
fi
test_args=$(wp_out test_args)
if [ -z "$test_args" ]; then
    echo "no crate outside the GTK pair is reached"
    return 0
fi
scripts/install-nextest.sh
export NEXTEST_TEST_THREADS=${NEXTEST_TEST_THREADS:-$(( $(wp_cpus) / 2 ))}
filter=$(wp_out filter)

section "integration suites of the affected crates"
# The -p list is split on purpose.
# shellcheck disable=SC2086
nice -n 19 dbus-run-session -- cargo nextest run --profile ci --no-tests=pass $test_args \
    -E "($filter) & not kind(lib)"
