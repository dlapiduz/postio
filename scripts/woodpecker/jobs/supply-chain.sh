# What is in the dependency graph at all (cargo-deny), on the toolchain rust-toolchain.toml pins.
if [ "$(wp_out rust)" = no ]; then
    echo "nothing in this diff reaches the dependency graph"
    return 0
fi
scripts/install-cargo-deny.sh
section "cargo deny"
cargo deny --all-features check
