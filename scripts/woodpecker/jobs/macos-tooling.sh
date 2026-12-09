# The tooling self-tests on macOS (#1151): `scripts/` is mostly shell, where BSD portability breaks.
if [ "$(scripts/ci-tooling-needed.sh "$WP_EVENT" < "$WP_CHANGED")" != yes ]; then
    echo "nothing in this diff reaches the tooling self-tests"
    return 0
fi
scripts/install-nextest.sh
scripts/install-cargo-deny.sh
scripts/install-hakari.sh
section "tooling self-tests on macOS"
CI=true POSTIO_TEST_PATIENCE=2 scripts/run-self-tests.sh --logs "$WP_TREE/target/self-test-logs" \
    --skip test-ffi-bindgen.py --skip test-review-bundle-paths.py
