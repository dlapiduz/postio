# Focus's storyboard passes for a diff that reaches them (ADR 0051): one warm build, then the
# catalogue's shards played at once (wp_storyboards).
if [ "$(wp_out storyboards)" != yes ]; then
    echo "nothing in this diff reaches the storyboard passes"
    return 0
fi
scripts/install-nextest.sh
section "storyboard passes"
wp_storyboards cargo nextest run -p postio-gtk --test focus_suite --profile ci-storyboards
