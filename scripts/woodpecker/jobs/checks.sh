# rustfmt, every repository invariant, and the tooling self-tests when the diff reaches them.
section "rustfmt"
cargo fmt --all --check

section "repository invariants"
scripts/install-machete.sh
scripts/install-cargo-deny.sh
scripts/install-hakari.sh
scripts/check.sh

if [ "$(scripts/ci-tooling-needed.sh "$WP_EVENT" < "$WP_CHANGED")" = yes ]; then
    section "tooling self-tests"
    # test-ffi-bindgen.py builds postio-ffi, minutes of a job that compiles nothing else; the review
    # bundle's self-test runs in the tests workflow, which has built postio-storyboard.
    # Emptied first: the runner counts the logs to prove every test ran, and a persistent tree
    # kept one from a self-test since deleted (154 of 153).
    rm -rf "$WP_TREE/target/self-test-logs"
    nice -n 19 scripts/run-self-tests.sh --logs "$WP_TREE/target/self-test-logs" \
        --skip test-ffi-bindgen.py --skip test-review-bundle-paths.py
fi

section "no CI runs the live-server tests"
flag="--ign""ored"
if grep -rnE -- "$flag|--run-ign""ored" .woodpecker scripts/woodpecker; then
    die "CI must not run the ignored tests; they talk to a live mail server."
fi
