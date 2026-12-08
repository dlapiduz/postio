# Focus's storyboard passes for a diff that reaches them (ADR 0051): ci.yml's eight shards as one
# run, since one warm build replaces eight cold ones.
if [ "$(wp_out storyboards)" != yes ]; then
    echo "nothing in this diff reaches the storyboard passes"
    return 0
fi
scripts/install-nextest.sh
section "storyboard passes"
cargo build -p postio-extract-helper --bin postio-extract-helper
dbus-run-session -- cargo nextest run -p postio-gtk --test focus_suite --profile ci-storyboards
