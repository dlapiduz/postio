# Spec 012's three questions about the test suite (specs/012-test-suite-value), on manual request.
# Manual-run variables: MODE (inventory, coverage or removal), CRATES, FILES, CASES, SCOPE, PACKAGE,
# RE and TEST_PACKAGES, as the scripts below take them.
mode=${MODE:-inventory}
scripts/install-nextest.sh
reports="${HOMELAB_CI_CACHE:?}/postio/test-audit-results/$mode"

case "$mode" in
    inventory)
        section "inventory, with durations from a run of the suite"
        dbus-run-session -- cargo nextest run --workspace --profile ci --no-fail-fast || true
        scripts/test-inventory.py --junit target/nextest/ci/junit.xml
        ;;
    coverage)
        rustup component add llvm-tools-preview
        cargo llvm-cov --version 2>/dev/null | grep -qw 0.9.0 \
            || cargo install cargo-llvm-cov --locked --version 0.9.0 --force
        packages=()
        for crate in ${CRATES:-postio-config}; do packages+=(-p "$crate"); done
        section "coverage sets"
        scripts/test-inventory.py "${packages[@]}"
        dbus-run-session -- scripts/test-coverage-sets.py "${packages[@]}"
        ;;
    removal)
        cargo mutants --version 2>/dev/null | grep -qw 27.1.0 \
            || cargo install cargo-mutants --locked --version 27.1.0 --force
        read -r -a files <<< "${FILES:-}"
        cases=()
        while IFS= read -r line; do
            [ -n "$line" ] && cases+=("$line")
        done <<< "${CASES:-}"
        narrow=()
        [ -n "${SCOPE:-}" ] && narrow+=(--scope "$SCOPE")
        [ -n "${PACKAGE:-}" ] && narrow+=(--package "$PACKAGE")
        while IFS= read -r line; do
            [ -n "$line" ] && narrow+=(--re "$line")
        done <<< "${RE:-}"
        for package in ${TEST_PACKAGES:-}; do narrow+=(--test-package "$package"); done
        section "removal check"
        dbus-run-session -- scripts/test-removal-check.sh ${narrow[@]+"${narrow[@]}"} \
            "${files[@]}" -- "${cases[@]}"
        ;;
    *) die "MODE must be inventory, coverage or removal, not $mode" ;;
esac

rm -rf "$reports" && mkdir -p "$reports"
cp target/test-audit/*.csv target/test-audit/*.json target/nextest/ci/junit.xml "$reports/" \
    2>/dev/null || true
echo "reports kept on the agent in $reports"
