# The storyboards this diff adds or changes, played on the merge path. The whole catalogue and
# every_command take tens of minutes even sharded (their POSTIO-MEASUREMENT notes), so the nightly
# plays them after every merge, and the nightly lock holds main.
if ! grep -qE '^storyboards/.*\.toml$' "$WP_CHANGED"; then
    echo "this diff changes no storyboard; the whole catalogue runs in the nightly"
    return 0
fi
section "changed storyboards"
grep -E '^storyboards/.*\.toml$' "$WP_CHANGED"
dbus-run-session -- scripts/storyboards.sh run --changed
