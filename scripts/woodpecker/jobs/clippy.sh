# Clippy over the workspace and each crate's features alone, and rustdoc of the changed crates.
if [ "$(wp_out rust)" = no ]; then
    echo "nothing in this diff reaches a Rust compile"
    return 0
fi

# niced, like every compile on the agent: other workflows' timed tests share its cores.
section "clippy"
nice -n 10 cargo clippy --workspace --all-targets -- -D warnings
nice -n 10 scripts/clippy-alone.sh

for c in $(sed -n 's|^crates/\([^/]*\)/.*|\1|p' "$WP_CHANGED" | sort -u); do
    [ -d "crates/$c" ] || continue
    section "rustdoc: $c"
    RUSTDOCFLAGS="-D warnings -A rustdoc::private_intra_doc_links" \
        nice -n 10 cargo doc --no-deps --document-private-items -p "$c"
done
