#!/usr/bin/env bash
# Build the macOS application: cargo builds the dylib, `uniffi-bindgen` reads its metadata, the
# generated Swift and module map land where
# SwiftPM expects them, `swift build` links, and `macos-bundle.sh` assembles a `.app`. The order
# matters.
#
# Usage:
#   scripts/macos-build.sh              # library, bindings, swift build
#   scripts/macos-build.sh --lib-only   # library, bindings and tokens
#   scripts/macos-build.sh --release
set -euo pipefail

REPO_ROOT=$(git -C "$(dirname "${BASH_SOURCE[0]}")/.." rev-parse --show-toplevel)
cd "$REPO_ROOT"

PROFILE=debug
LIB_ONLY=0
WITH_TESTS=0
# A plain string, not an array: macOS ships bash 3.2, where expanding an empty array under `set -u`
# is an error.
CARGO_PROFILE_ARGS=""
for arg in "$@"; do
    case "$arg" in
        --release)   PROFILE=release; CARGO_PROFILE_ARGS="--release" ;;
        --lib-only)  LIB_ONLY=1 ;;
        --with-tests) WITH_TESTS=1 ;;
        *) echo "unknown argument: $arg" >&2; exit 2 ;;
    esac
done

if ! command -v swift >/dev/null 2>&1; then
    echo "no swift on PATH: this builds the macOS application and needs Xcode." >&2
    exit 2
fi

TARGET_DIR="${CARGO_TARGET_DIR:-target}"

# `.cargo/config.toml` names `postio-cc` and `postio-linker` as bare programs (#1101); a session
# that only runs this script never meets the scripts that install them.
scripts/install-shims.sh

# Bindings are generated every time, so generator and `uniffi` runtime match (#571); two targets
# because SwiftPM cannot have a module map and Swift sources in one.
echo "--- cargo: postio-ffi and Swift bindings ---"
GENERATED=$(mktemp -d)
trap 'rm -rf "$GENERATED"' EXIT
# shellcheck disable=SC2086  # deliberate: see CARGO_PROFILE_ARGS above
scripts/ffi-bindgen.sh $CARGO_PROFILE_ARGS "$GENERATED" >/dev/null

BINDINGS=macos/Sources
if [ "${POSTIO_SWIFT_TESTS:-}" = 1 ]; then
    BINDINGS=macos/.build/tests/bindings
fi
C_TARGET=$BINDINGS/postio_ffiFFI
SWIFT_TARGET=$BINDINGS/PostioFFI
mkdir -p "$C_TARGET" "$SWIFT_TARGET"
# Only a file whose bytes changed is written: a rewrite bumps the mtime and SwiftPM rebuilds
# everything downstream.
place() { # <generated> <destination>
    if ! cmp -s "$1" "$2"; then
        cp "$1" "$2"
    fi
}
find "$C_TARGET" "$SWIFT_TARGET" -type f \
    ! \( -name postio_ffiFFI.h -o -name module.modulemap -o -name postio_ffi.swift \) -delete
place "$GENERATED/postio_ffiFFI.h" "$C_TARGET/postio_ffiFFI.h"
# SwiftPM requires the file to be named `module.modulemap`; uniffi names it after the module.
place "$GENERATED/postio_ffiFFI.modulemap" "$C_TARGET/module.modulemap"
place "$GENERATED/postio_ffi.swift" "$SWIFT_TARGET/postio_ffi.swift"
echo "  -> $C_TARGET, $SWIFT_TARGET"

# The design tokens, generated from the parsed source the GTK frontend uses (#661).
echo "--- tokens ---"
DESIGN=${POSTIO_DESIGN_SYSTEM:-$(ls -d Design/_ds/industry-*/styles.css 2>/dev/null | head -1)}
if [ -n "$DESIGN" ] && [ -f "$DESIGN" ]; then
    # The std-only generator is a separate cargo build with a different feature set.
    TOKENS=macos/Sources/PostioKit/Generated/Tokens.swift
    STAMP=macos/.build/tokens.sha256
    mkdir -p "$(dirname "$TOKENS")" macos/.build
    digest() {
        if command -v sha256sum >/dev/null; then sha256sum "$@"; else shasum -a 256 "$@"; fi
    }
    digest "$DESIGN" crates/postio-ui/src/{tokens,bin/postio-tokens}.rs \
        crates/postio-ui/data/reader-tokens.css > "$GENERATED/inputs"
    stamped() { cat "$GENERATED/inputs"; digest "$TOKENS"; }
    if [ ! -f "$TOKENS" ] || [ ! -f "$STAMP" ] || ! stamped | cmp -s - "$STAMP"; then
        cargo run -q -p postio-ui --bin postio-tokens -- \
            "$DESIGN" "$GENERATED/Tokens.swift"
        place "$GENERATED/Tokens.swift" "$TOKENS"
        stamped > "$STAMP"
    fi
else
    echo "  no design system found; skipping (the application will not build)" >&2
fi

if [ "$LIB_ONLY" = 1 ]; then
    # After the tokens: they are an input to `swift build` like the bindings, and `macos-test.sh`
    # could not build the Swift tests in a fresh worktree without them.
    echo "library, bindings and tokens only, as asked."
    exit 0
fi

# The app ships both executables. A Swift test links only the library.
echo "--- cargo: attachment helper and MCP ---"
# shellcheck disable=SC2086
cargo build -p postio-extract-helper -p postio-mcp --bins $CARGO_PROFILE_ARGS

echo "--- swift build ---"
# The library search path is here, not in Package.swift: the manifest would need `.unsafeFlags`,
# which bars the package from being a dependency.
LIB_DIR=$(cd "$TARGET_DIR/$PROFILE" && pwd)
SWIFT_CONFIG=$([ "$PROFILE" = release ] && echo release || echo debug)
# `--with-tests` builds the test bundle in the same pass so `scripts/macos-test.sh` only runs it.
BUILD_TESTS=()
if [ "$WITH_TESTS" = 1 ]; then
    BUILD_TESTS=(--build-tests)
fi
# `swift build` alone stamps the linked SDK version as the deployment target (14.0, Package.swift's
# `.v14`), not the SDK actually used, which crash reports and some AppKit behaviour key off.
SDK_VERSION=$(xcrun --show-sdk-version)
(cd macos && swift build -c "$SWIFT_CONFIG" ${BUILD_TESTS[@]+"${BUILD_TESTS[@]}"} \
    -Xlinker -L"$LIB_DIR" \
    -Xlinker -lpostio_ffi \
    -Xlinker -platform_version -Xlinker macos -Xlinker 14.0 -Xlinker "$SDK_VERSION")

echo
echo "built. Next:"
echo "  scripts/macos-bundle.sh${CARGO_PROFILE_ARGS:+ --release}   # assemble Postio.app"
