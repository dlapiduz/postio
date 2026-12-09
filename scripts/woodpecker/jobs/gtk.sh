# The two GTK crates' merge-path suites for a diff that reaches them (ADR 0051).
if [ "$(wp_out gtk)" != yes ]; then
    echo "nothing in this diff reaches the GTK crates"
    return 0
fi
scripts/install-nextest.sh
# Half the cores: the tests workflow runs beside this one, and the 20 s budget is wall-clock.
export NEXTEST_TEST_THREADS=${NEXTEST_TEST_THREADS:-$(( $(wp_cpus) / 2 ))}

# Built first and niced, so compiling never competes with the timed run that follows.
section "build the GTK suites"
# shellcheck disable=SC2086
nice -n 10 cargo nextest run --profile ci --no-run $(wp_out gtk_args)

section "GTK suites"
# The -p list is split on purpose.
# shellcheck disable=SC2086
dbus-run-session -- cargo nextest run --profile ci $(wp_out gtk_args) -E "$(wp_out filter)"
scripts/ci-test-budget.py target/nextest/ci/junit.xml 20
case " $(wp_out gtk_packages) " in
    *" postio-gtk "*)
        section "registry parity"
        dbus-run-session -- cargo nextest run --profile ci-full -p postio-gtk \
            --test focus_suite -E 'test(/^registry_parity::/)'
        ;;
esac
