#!/usr/bin/env bash
# The command registry's parity checks, before a push, for a diff that touches the registry or a
# gap list (ADR 0051). Called by `issue-land.sh`; changed paths on stdin.
#
#     git diff --name-only origin/main...HEAD | scripts/registry-gate.sh [--decide]
#
# `--decide` prints `yes` or `no` and runs nothing. UNBUILDABLE names the crates this host cannot
# build; `registry_parity` is left to the PR's GTK job there. `every_command` is not here: it plays
# ~270 windows (~7 min), past landing's budget, so the PR's storyboard shards run it.
set -euo pipefail

TRIGGERS='^(crates/postio-core/src/(registry|command)\.rs$|storyboards/gaps/|crates/postio-gtk/tests/focus_suite/registry_parity\.rs$|crates/postio-ffi/tests/ffi_suite/command_coverage\.rs$)'

files=$(cat)
if printf '%s\n' "$files" | grep -qE "$TRIGGERS"; then
    reached=yes
else
    reached=no
fi
if [ "${1:-}" = "--decide" ]; then
    echo "$reached"
    exit 0
fi
[ "$reached" = yes ] || exit 0

echo "--- registry gate: the gap list names commands the registry offers ---"
cargo nextest run -p postio-storyboard --lib \
    -E 'test(=coverage::tests::every_listed_gap_is_a_command_offered_in_its_context)'

echo "--- registry gate: every command reaches a handler on the Mac (command_coverage) ---"
cargo nextest run -p postio-ffi --test ffi_suite -E 'test(/^command_coverage::/)'

case " ${UNBUILDABLE:-} " in
    *" postio-gtk "*)
        echo "--- registry gate: registry_parity skipped: this host cannot build postio-gtk;"
        echo "    the PR's GTK suites job runs it ---"
        ;;
    *)
        echo "--- registry gate: every Focus command has a key, a bar row and a control ---"
        cargo nextest run --profile ci-full -p postio-gtk --test focus_suite \
            -E 'test(/^registry_parity::/)'
        ;;
esac
