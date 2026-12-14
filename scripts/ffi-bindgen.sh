#!/usr/bin/env bash
# Regenerate the Swift bindings for `postio-ffi`. They are a build product, not tracked: the
# generator and the `uniffi` runtime must be the same version, so both are built from this
# workspace.
#
# Usage:
#   scripts/ffi-bindgen.sh [--release] [out-dir]   # default: target/ffi-bindings
#
# `--release` reads the release library, so a release Mac build does not compile the workspace again
# in debug.
set -euo pipefail

REPO_ROOT=$(git -C "$(dirname "${BASH_SOURCE[0]}")/.." rev-parse --show-toplevel)
cd "$REPO_ROOT"
PROFILE=debug
CRATE_TYPES=cdylib
PROFILE_ARGS=()
OUT=target/ffi-bindings
for arg in "$@"; do
    case "$arg" in
        --release) PROFILE=release; CRATE_TYPES=staticlib,cdylib; PROFILE_ARGS=(--release) ;;
        -*) echo "unknown argument: $arg" >&2; exit 2 ;;
        *) OUT="$arg" ;;
    esac
done

# Swift and UniFFI both load the dylib. Reserve the extra archive for release builds.
FEATURE_ARGS=()
if [ -n "${POSTIO_FFI_FEATURES:-}" ]; then
    FEATURE_ARGS=(--features "$POSTIO_FFI_FEATURES")
fi
cargo rustc -p postio-ffi --lib --crate-type "$CRATE_TYPES" ${PROFILE_ARGS[@]+"${PROFILE_ARGS[@]}"} \
    ${FEATURE_ARGS[@]+"${FEATURE_ARGS[@]}"}

LIB=""
for candidate in \
    "${CARGO_TARGET_DIR:-target}/${PROFILE}/libpostio_ffi.dylib" \
    "${CARGO_TARGET_DIR:-target}/${PROFILE}/libpostio_ffi.so"; do
    [ -f "$candidate" ] && LIB="$candidate" && break
done
if [ -z "$LIB" ]; then
    echo "no postio-ffi cdylib under ${CARGO_TARGET_DIR:-target}/${PROFILE}: the cargo rustc" >&2
    echo "call above must ask for \`cdylib\` -- library-mode generation reads its metadata." >&2
    exit 1
fi

mkdir -p "$OUT"
cargo run -q -p postio-uniffi-bindgen ${PROFILE_ARGS[@]+"${PROFILE_ARGS[@]}"} --bin uniffi-bindgen -- \
    generate --no-format --library "$LIB" --language swift --out-dir "$OUT"

echo "swift bindings -> $OUT"
ls -1 "$OUT"
