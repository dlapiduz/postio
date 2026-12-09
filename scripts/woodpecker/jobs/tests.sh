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
    wp_budget target/nextest/ci/junit.xml 10
fi

doc_args=$(wp_out doc_args)
if [ -n "$doc_args" ]; then
    # Only run rustdoc on crates that actually contain Rust doctest fences (not ```text/ignore).
    doc_pkgs=()
    if [ "$doc_args" = "--workspace" ]; then
        candidates=(crates/*)
    else
        candidates=()
        for tok in $doc_args; do
            [ "$tok" = "-p" ] && continue
            candidates+=("crates/$tok")
        done
    fi
    for dir in "${candidates[@]}"; do
        [ -d "$dir/src" ] || continue
        if grep -rnE '^\s*//[/!]\s*```(\s*$|rust\b)' "$dir/src" >/dev/null 2>&1; then
            doc_pkgs+=(-p "$(basename "$dir")")
        fi
    done
    if [ ${#doc_pkgs[@]} -gt 0 ]; then
        section "doctests (${#doc_pkgs[@]} crate(s))"
        nice -n 19 dbus-run-session -- cargo test --doc "${doc_pkgs[@]}"
    fi
fi

section "review bundle self-test"
python3 scripts/tests/test-review-bundle-paths.py
