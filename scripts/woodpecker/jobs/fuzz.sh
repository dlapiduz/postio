# Hostile input: panics, unbounded memory and sanitizer bypasses the .eml corpus never thought of.
# Not a gate. MINUTES (a manual-run variable) is the time per target; TARGETS narrows the list.
# A crash input is a mutated piece of somebody's mail: it stays on the agent and is never printed.
toolchain=nightly-2026-08-24
minutes=${MINUTES:-5}
rustup toolchain install "$toolchain" --profile minimal
if ! cargo fuzz --version 2>/dev/null | grep -qw 0.13.2; then
    cargo install cargo-fuzz --locked --version 0.13.2 --force
fi

# A property that cannot fail reports "clean" forever, so each checker is fed a violation first.
section "fuzz properties"
(cd fuzz && cargo test)

finds="${HOMELAB_CI_CACHE:?}/postio/fuzz-results"
failed=""
for target in ${TARGETS:-parse_message sanitize_html parse_query verify_signature read_keyring}; do
    section "fuzz $target"
    scripts/fuzz-seed.sh "$target"
    # -rss_limit_mb and -timeout are findings, not guard rails: unbounded memory or a minute-long
    # parse is the denial of service.
    if ! (cd fuzz && cargo fuzz run "$target" -- -max_total_time=$((minutes * 60)) \
        -rss_limit_mb=2048 -timeout=25 -print_final_stats=1); then
        failed="$failed $target"
        mkdir -p "$finds/$target"
        cp -R "fuzz/artifacts/$target/." "$finds/$target/" 2>/dev/null || true
        echo "$target found an input that fails; the reproducer is on the agent at $finds/$target"
        echo "(triage: docs/archive/engineering-notes.md, 'Fuzzing the hostile-input pipeline')."
    fi
done
[ -z "$failed" ] || die "fuzz finds:$failed"
