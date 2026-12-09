# Mutation-tests the pure/logic crates weekly against docs/mutants-baseline.txt; never gates a pull
# request (#99). One part per crate, so one crate's survivors do not hide another's. CRATES (a
# manual-run variable) narrows the list.
. scripts/woodpecker/scheduled.sh

if ! wp_anything_new mutants; then
    return 0
fi
if ! cargo mutants --version 2>/dev/null | grep -qw 27.1.0; then
    cargo install cargo-mutants --locked --version 27.1.0 --force
fi
for crate in ${CRATES:-postio-model postio-search postio-config postio-sync}; do
    wp_part "mutation testing: $crate" scripts/mutants.sh "$crate"
done
wp_finish mutants
