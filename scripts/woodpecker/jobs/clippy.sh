# Clippy and rustdoc over the crates the diff reaches and every crate that depends on them (ADR
# 0051's affected set, `doc_args`: the whole workspace when the diff reaches everything). A crate
# outside that set lints as it did on main; the nightly lints the whole workspace.
if [ "$(wp_out rust)" = no ]; then
    echo "nothing in this diff reaches a Rust compile"
    return 0
fi
crates=$(wp_out doc_args)

# niced, like every compile on the agent: other workflows' timed tests share its cores.
section "clippy"
# The -p list is split on purpose.
# shellcheck disable=SC2086
nice -n 19 cargo clippy $crates --all-targets -- -D warnings
case "$crates" in
    --workspace*) nice -n 19 scripts/clippy-alone.sh ;;
    # shellcheck disable=SC2046,SC2086
    *) nice -n 19 scripts/clippy-alone.sh $(printf '%s\n' $crates | grep -v '^-p$') ;;
esac

section "rustdoc"
# One call: rustdoc's intra-doc links reach across crates, so a crate above a changed one is read
# again too.
# shellcheck disable=SC2086
RUSTDOCFLAGS="-D warnings -A rustdoc::private_intra_doc_links" \
    nice -n 19 cargo doc --no-deps --document-private-items $crates
