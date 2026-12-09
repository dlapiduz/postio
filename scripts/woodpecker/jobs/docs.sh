# mdbook fails on a broken link or a missing SUMMARY.md entry (ADR 0011 Q6). Keep the version in
# step with the Pages build: they must build the same book.
if [ "$(wp_out docs)" != yes ]; then
    echo "no change reaches the docs site"
    return 0
fi
if ! mdbook --version 2>/dev/null | grep -qw "v0.5.4"; then
    cargo install mdbook --locked --version 0.5.4 --force
fi
section "mdbook build"
mdbook build docs/book
