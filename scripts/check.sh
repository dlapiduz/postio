#!/usr/bin/env bash
# Run every repository invariant: the gate `issue-land.sh` runs before committing and CI runs. Each
# check in scripts/checks/ runs standalone.
# `check-no-personal-data.py` redacts by default (CI logs are public); run it with --reveal while
# fixing.
# Only add a check here for security, privacy, or architecture invariants that rustc/clippy cannot enforce.
set -uo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

# Run in parallel across available cores (capped at 12); each script's output is kept and printed
# in order so failures read deterministically.
if [ -z "${POSTIO_CHECK_JOBS:-}" ]; then
    CPUS=$(nproc 2>/dev/null || sysctl -n hw.ncpu 2>/dev/null || echo 4)
    JOBS=$(( CPUS > 12 ? 12 : CPUS ))
else
    JOBS="$POSTIO_CHECK_JOBS"
fi
OUT="$(mktemp -d)"
trap 'rm -rf "$OUT"' EXIT

ls scripts/checks/check-*.py | xargs -P "$JOBS" -I{} sh -c '
    log="$2/$(basename "$1")"
    python3 "$1" > "$log.out" 2> "$log.err" || : > "$log.failed"' _ {} "$OUT"

FAILED=0
for check in scripts/checks/check-*.py; do
    log="$OUT/$(basename "$check")"
    cat "$log.out" 2>/dev/null
    cat "$log.err" >&2 2>/dev/null
    if [ -e "$log.failed" ] || [ ! -e "$log.out" ]; then
        echo "FAILED: $check" >&2
        FAILED=1
    fi
done

if [ "$FAILED" = 1 ]; then
    echo >&2
    echo "One or more invariants failed — see above. Each names its own fix." >&2
    exit 1
fi
echo "repository invariants: all clean"
