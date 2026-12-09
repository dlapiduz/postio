# The macOS build and the bindings self-test (ADR 0019 Q7): `postio-ffi` proves the seam on Linux; macOS
# adds the Swift, the bindings output and the link. Gated on `macos`, not `rust` (ci-changes.sh).
if [ "$(wp_out macos)" != yes ]; then
    echo "nothing in this diff reaches the macOS build"
    return 0
fi

section "Swift toolchain"
# A `swift` that is not the one `xcode-select` points at links against a different SDK.
xcode-select --print-path
swift --version

section "build the macOS application"
POSTIO_FFI_FEATURES=demo scripts/macos-build.sh --with-tests

section "Swift tests"
# The agent runs as a user with no Aqua session, where CI=true makes WindowServerRequiredTests
# fail rather than skip; without CI they skip and say so in the log.
if launchctl print "gui/$(id -u)" >/dev/null 2>&1; then
    scripts/macos-test.sh
else
    echo "no window server for $(id -un): the window-server tests skip (not required to merge)"
    env -u CI scripts/macos-test.sh
fi

section "assemble Postio.app"
scripts/macos-bundle.sh

section "bindings generator self-test"
CI=true POSTIO_TEST_PATIENCE=2 python3 scripts/tests/test-ffi-bindgen.py
