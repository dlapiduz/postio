# Proves the bench targets compile; times nothing, since perf budgets are asserted by the bench code.
# Clippy's --all-targets already checks benches on every pull request.
. scripts/woodpecker/scheduled.sh

if ! wp_anything_new bench; then
    return 0
fi
if ! cargo metadata --format-version 1 --no-deps \
    | jq -e '[.packages[].targets[] | select(.kind[] == "bench")] | length > 0' >/dev/null; then
    echo "No bench targets yet: nothing to compile."
    wp_record_run bench success
    return 0
fi
wp_part "compile benches" cargo bench --workspace --no-run
wp_finish bench
