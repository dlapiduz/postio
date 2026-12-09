# The two GTK crates' merge-path suites for a diff that reaches them (ADR 0051).
if [ "$(wp_out gtk)" != yes ]; then
    echo "nothing in this diff reaches the GTK crates"
    return 0
fi
scripts/install-nextest.sh

# Built first and niced, so compiling never competes with the timed run that follows. One package at
# a time, as the runs below: `-p a -p b` unifies features differently, and the timed run then
# rebuilt for three minutes holding the agent's timed lock.
section "build the GTK suites"
for package in $(wp_out gtk_packages); do
    nice -n 10 cargo nextest run --profile ci --no-run -p "$package"
done

# Through the flake retry (#886): GTK cases race on a loaded agent, and a failure counts only if
# the case fails again alone. The budget reads the whole run's report, kept before the retries.
for package in $(wp_out gtk_packages); do
    section "GTK suites: $package"
    POSTIO_NEXTEST_FILTER="$(wp_out filter)" \
        wp_timed dbus-run-session -- scripts/test-with-flake-retry.sh ci "$package"
    scripts/ci-test-budget.py target/nextest/ci/junit-run.xml 20
done
case " $(wp_out gtk_packages) " in
    *" postio-gtk "*)
        section "registry parity"
        dbus-run-session -- cargo nextest run --profile ci-full -p postio-gtk \
            --test focus_suite -E 'test(/^registry_parity::/)'
        ;;
esac
