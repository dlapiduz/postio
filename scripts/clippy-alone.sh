#!/usr/bin/env bash
# Lints each workspace crate that has optional features on its own, as a landing's `clippy -p`
# builds it: `--workspace` turns on every feature any member asks for, so code used only under one
# passed CI while every landing that reached the crate failed (postio-extract `ooxml`, 2026-12-04).
# One cargo call per crate: a call naming several unifies their features again.
#
# Usage: scripts/clippy-alone.sh [crate...]   # from the workspace root, as CI runs it
# With crates named, only those of them that have features are linted: a pull request's clippy job
# names the crates its diff reaches; the nightly names none, and every crate is linted.
set -euo pipefail

crates=$(cargo metadata --no-deps --format-version 1 | python3 -c '
import json, sys
for package in json.load(sys.stdin)["packages"]:
    if set(package["features"]) - {"default"}:
        print(package["name"])
')

if [ "$#" -gt 0 ]; then
    named=" $* "
    kept=""
    for crate in $crates; do
        case "$named" in *" $crate "*) kept="$kept $crate" ;; esac
    done
    crates=$kept
fi
failed=""
for crate in $crates; do
    echo "--- clippy -p $crate ---"
    cargo clippy -p "$crate" --lib --bins -- -D warnings || failed="$failed $crate"
done
if [ -n "$failed" ]; then
    echo "linted alone, these fail:$failed" >&2
    exit 1
fi
