#!/usr/bin/env bash
# Run the tooling self-tests and show the output of the ones that failed.
#
# This lived inline in `ci.yml`, and it decided which logs to print by
# grepping their *content*:
#
#     if ! grep -qE "passed|ok\b" "$log"; then ... tail -n 40 "$log"
#
# Every self-test prints `ok  <case>` per passing case before reporting its
# failures, so that filter skipped the log of any test that failed after
# getting one case right -- which is nearly all of them. The job announced
#
#     ::error::a tooling self-test failed; its output follows
#
# and then followed with nothing. It happened twice in one day (#1243, #1254),
# and both times the only route to the cause was reproducing it locally; the
# second was a real race in a fixture, not a flake. A step that says "here is
# why" and then does not is worse than one that says nothing, because it is
# the one you believe.
#
# Which tests failed is known from their exit status. Nothing needs guessing
# from their text.
#
# A script and not fifteen lines of YAML for the reason `ci-tooling-needed.sh`
# is one: an inline workflow step cannot be tested, which is a poor property
# for the step that keeps the tooling honest.
# `scripts/tests/test-run-self-tests.py` is what tests it.
#
# Usage:
#   scripts/run-self-tests.sh [--jobs N] [--dir DIR] [--logs DIR] [--skip FILE]...
#
# Exit status: 0 every self-test that applies here passed, 1 one or more
# failed, and a test that stood down for this platform (exit 77) is counted
# and named rather than folded into either.
set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DIR="$HERE/tests"
# Default to available cores capped at 8; several self-tests build a cargo sandbox.
CPUS=$(nproc 2>/dev/null || sysctl -n hw.ncpu 2>/dev/null || echo 4)
JOBS=$(( CPUS > 8 ? 8 : CPUS ))
LOGS=""
SKIP=()

while [ $# -gt 0 ]; do
    case "$1" in
        --jobs) JOBS="$2"; shift 2 ;;
        --dir)  DIR="$2"; shift 2 ;;
        --logs) LOGS="$2"; shift 2 ;;
        --skip) SKIP+=("$2"); shift 2 ;;
        -h|--help) sed -n '2,30p' "$0"; exit 0 ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
done

[ -d "$DIR" ] || { echo "no such directory: $DIR" >&2; exit 2; }
if [ -z "$LOGS" ]; then
    LOGS="$(mktemp -d)"
    trap 'rm -rf "$LOGS"' EXIT
fi
mkdir -p "$LOGS"

LIST="$LOGS/.self-tests"
find "$DIR" -maxdepth 1 -name 'test-*.py' | sort > "$LIST"

# `--skip <file>`: a test that runs somewhere better (test-ffi-bindgen.py builds postio-ffi, 900 of
# a 919 s run, so the macOS job runs it).
# Named in the output: a test that quietly stopped running is what this runner refuses.
for name in ${SKIP[@]+"${SKIP[@]}"}; do
    if grep -q "/$name\$" "$LIST"; then
        grep -v "/$name\$" "$LIST" > "$LIST.kept" || true
        mv "$LIST.kept" "$LIST"
        echo "skipped $name, as asked"
    else
        echo "--skip $name names no self-test under $DIR" >&2
        exit 2
    fi
done
COUNT="$(wc -l < "$LIST" | tr -d ' ')"
[ "$COUNT" -gt 0 ] || { echo "no self-tests under $DIR" >&2; exit 2; }

echo "running $COUNT self-tests, $JOBS at a time"

# One log per test, failures recorded by exit status, not by what they printed. `< "$LIST"`, not
# `-a`: BSD xargs rejects `-a`, and with stderr discarded this printed "every self-test passed" on
# every Mac (#1151). A child's exit status says which of three things happened: 0 passed, 77 stood
# down (`scripts/lib/prereq.py`'s `only_on`), anything else failed. 77 is counted and named, not
# folded into the passes.
NOT_APPLICABLE_EXIT=77
FAILED="$LOGS/.failed"
STOOD_DOWN="$LOGS/.not-applicable"
: > "$FAILED"
: > "$STOOD_DOWN"
: > "$LOGS/.times"
# shellcheck disable=SC2016
xargs -P "$JOBS" -I{} sh -c '
    log="$2/$(basename "$1").log"
    start=$(date +%s)
    python3 "$1" > "$log" 2>&1
    status=$?
    printf "%s %s\n" "$(( $(date +%s) - start ))" "$(basename "$1")" >> "$2/.times"
    [ "$status" -eq 0 ] && exit 0
    if [ "$status" -eq '"$NOT_APPLICABLE_EXIT"' ]; then
        printf "%s\n" "$1" >> "$2/.not-applicable"
        exit 0
    fi
    printf "%s\n" "$1" >> "$2/.failed"
    exit 1
' _ {} "$LOGS" < "$LIST" >/dev/null 2>&1

# Success is a positive fact, not the absence of a failure: `[ ! -s "$FAILED" ]` is also true when
# nothing ran.
RAN="$(find "$LOGS" -maxdepth 1 -name '*.py.log' | wc -l | tr -d ' ')"
if [ "$RAN" -ne "$COUNT" ]; then
    echo
    echo "::error::ran $RAN of $COUNT self-tests; the runner could not start them" >&2
    echo "This is not a test failure -- no test reported one. Nothing ran." >&2
    exit 1
fi

STOOD="$(wc -l < "$STOOD_DOWN" | tr -d ' ')"
if [ "$STOOD" -gt 0 ]; then
    echo
    echo "$STOOD not applicable on this platform, and said so:"
    sed 's|.*/|  |' "$STOOD_DOWN"
fi

# Where the time went: whole seconds, wall clock, each test alone (several run at once).
echo
echo "slowest self-tests:"
sort -rn "$LOGS/.times" | head -n 10 | while read -r seconds name; do
    printf '  %4ss %s\n' "$seconds" "$name"
done

if [ ! -s "$FAILED" ]; then
    echo "every self-test that applies here passed"
    exit 0
fi

echo
echo "::error::a tooling self-test failed; its output follows"
while read -r path; do
    [ -n "$path" ] || continue
    name="$(basename "$path")"
    echo
    echo "--- $name ---"
    tail -n 60 "$LOGS/$name.log" 2>/dev/null || echo "(no log was written)"
done < "$FAILED"

echo
echo "failed: $(tr '\n' ' ' < "$FAILED")"
exit 1
