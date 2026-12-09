# Every test binary the diff reaches (ADR 0051's affected set, GTK crates included: `doc_args`, the
# whole workspace when the diff reaches everything), built once with the whole agent, then handed to
# this pipeline's tests, gtk and integration workflows, which run them here (wp_handoff in lib.sh).
# Four workflows compiling the same crates in four trees, on a quarter of the cores each, took 5-8
# minutes of a batch's feedback before a test ran.
wp_handoff
if [ "$(wp_out rust)" = no ]; then
    echo "nothing in this diff reaches a Rust compile"
    wp_reserve
    return 0
fi
scripts/install-nextest.sh
packages=$(wp_out doc_args)

section "build every test binary the diff reaches"
# One call, so one feature set: the one the nightly's whole-workspace suite tests. niced less than
# the agent's other compiles, which are no batch's feedback.
# shellcheck disable=SC2086
nice -n 10 cargo nextest run --profile ci --no-run $packages
# What a consumer runs, without asking cargo: the binaries and the workspace they belong to.
# shellcheck disable=SC2086
cargo nextest list --profile ci $packages --list-type binaries-only --message-format json \
    > "$WP_HANDOFF/binaries.json"
cargo metadata --format-version 1 --all-features --no-deps > "$WP_HANDOFF/cargo-metadata.json"
wp_reserve
