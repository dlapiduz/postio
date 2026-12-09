# The two GTK crates' merge-path suites for a diff that reaches them (ADR 0051), from the build
# workflow's binaries; WP_PARTITION is this step's share of each.
if [ "$(wp_out gtk)" != yes ]; then
    echo "nothing in this diff reaches the GTK crates"
    return 0
fi
scripts/install-nextest.sh

# Through the flake retry (#886): GTK cases race on a loaded agent, and a failure counts only if
# the case fails again alone. The budget reads the whole run's report, kept before the retries.
for package in $(wp_out gtk_packages); do
    section "GTK suites: $package ${WP_PARTITION#--partition hash:}"
    # shellcheck disable=SC2086
    POSTIO_NEXTEST_FILTER="$(wp_out filter)" \
        wp_timed dbus-run-session -- scripts/test-with-flake-retry.sh ci "$package" ${WP_PARTITION:-}
    wp_budget "$(wp_store)/ci/junit-run.xml" 20
done
# Once per pipeline: in the first partition, or the only run.
case "${WP_PARTITION:-}" in *:1/* | "") first=yes ;; *) first=no ;; esac
case "$first $(wp_out gtk_packages) " in
    "yes "*"postio-gtk "*)
        section "registry parity"
        # shellcheck disable=SC2086
        dbus-run-session -- cargo nextest run --profile ci-full $POSTIO_NEXTEST_RUN_ARGS \
            -E 'package(postio-gtk) & binary(focus_suite) & test(/^registry_parity::/)'
        ;;
esac
