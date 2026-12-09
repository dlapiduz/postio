# What turns red with nobody touching the repository: advisories against Cargo.lock (#146). Licences,
# bans and sources stay with the push-time supply-chain check. A finding files or updates an issue.
wp_need_gh
scripts/install-cargo-deny.sh
section "cargo deny check advisories"
out="$WP_TREE/target/audit-output.txt"
set +e
cargo deny --all-features check advisories 2>&1 | tee "$out"
rc=${PIPESTATUS[0]}
set -e
if [ "$rc" != 0 ]; then
    scripts/report-advisory-failure.sh "$out" "${CI_PIPELINE_URL:-}"
    die "an advisory applies to Cargo.lock"
fi
