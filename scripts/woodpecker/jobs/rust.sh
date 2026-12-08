# Clippy, rustdoc of the changed crates, and the tests the diff reaches (ADR 0051): ci.yml's
# clippy, rustdoc, test and gtk jobs, in one warm build.
if [ "$(wp_out rust)" = no ]; then
    echo "nothing in this diff reaches a Rust compile"
    return 0
fi
scripts/install-nextest.sh
junit=target/nextest/ci/junit.xml
filter=$(wp_out filter)

section "clippy"
cargo clippy --workspace --all-targets -- -D warnings
scripts/clippy-alone.sh

for c in $(sed -n 's|^crates/\([^/]*\)/.*|\1|p' "$WP_CHANGED" | sort -u); do
    [ -d "crates/$c" ] || continue
    section "rustdoc: $c"
    RUSTDOCFLAGS="-D warnings -A rustdoc::private_intra_doc_links" \
        cargo doc --no-deps --document-private-items -p "$c"
done

# The -p lists are split on purpose.
test_args=$(wp_out test_args)
if [ -n "$test_args" ]; then
    section "unit tests of the affected crates"
    # shellcheck disable=SC2086
    dbus-run-session -- cargo nextest run --profile ci --no-tests=pass --lib $test_args -E "$filter"
    scripts/ci-test-budget.py "$junit" 10

    section "integration suites of the affected crates"
    # shellcheck disable=SC2086
    dbus-run-session -- cargo nextest run --profile ci --no-tests=pass $test_args \
        -E "($filter) & not kind(lib)"
fi

doc_args=$(wp_out doc_args)
if [ -n "$doc_args" ]; then
    # nextest does not run doctests, and does not say so.
    section "doctests"
    # shellcheck disable=SC2086
    dbus-run-session -- cargo test --doc $doc_args
fi

section "review bundle self-test"
python3 scripts/tests/test-review-bundle-paths.py

if [ "$(wp_out gtk)" = yes ]; then
    section "GTK suites"
    # shellcheck disable=SC2086
    dbus-run-session -- cargo nextest run --profile ci $(wp_out gtk_args) -E "$filter"
    scripts/ci-test-budget.py "$junit" 20
    case " $(wp_out gtk_packages) " in
        *" postio-gtk "*)
            section "registry parity"
            dbus-run-session -- cargo nextest run --profile ci-full -p postio-gtk \
                --test focus_suite -E 'test(/^registry_parity::/)'
            ;;
    esac
fi
