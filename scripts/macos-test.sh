#!/usr/bin/env bash
# With --fast, skip the on-device model measurements. Other arguments go to swift test.
set -euo pipefail

REPO_ROOT=$(git -C "$(dirname "${BASH_SOURCE[0]}")/.." rev-parse --show-toplevel)
cd "$REPO_ROOT"

# The tests that drive the real controller open a demo store, which needs the demo feature; this
# library is the tests' alone.
export POSTIO_FFI_FEATURES="${POSTIO_FFI_FEATURES:-demo}"
export POSTIO_SWIFT_TESTS=1
scripts/macos-build.sh --lib-only

if [ "${1:-}" = --fast ]; then
    shift
    set -- --skip SystemModelMeasurements "$@"
fi

LIB_DIR=$(cd "${CARGO_TARGET_DIR:-target}/debug" && pwd)
# Same fix as `macos-build.sh`: without it the test binary is stamped as linked against the 14.0
# deployment target rather than the real SDK, same as every other plain `swift build`/`swift test`.
SDK_VERSION=$(xcrun --show-sdk-version)
cd macos
exec swift test --scratch-path .build/tests/swift \
    -Xlinker -L"$LIB_DIR" \
    -Xlinker -lpostio_ffi \
    -Xlinker -platform_version -Xlinker macos -Xlinker 14.0 -Xlinker "$SDK_VERSION" "$@"
