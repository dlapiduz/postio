#!/usr/bin/env bash
# scripts/macos-dev.sh               Test and bundle a local debug build.
# scripts/macos-dev.sh --accounts    Also restart Postio with your existing accounts.
set -euo pipefail

case "$#:${1:-}" in
    0:|1:--accounts) ;;
    1:--help|1:-h) sed -n '2,3s/^# //p' "$0"; exit 0 ;;
    *) echo "usage: scripts/macos-dev.sh [--accounts]" >&2; exit 2 ;;
esac
cd "$(git -C "$(dirname "$0")/.." rev-parse --show-toplevel)"
unset MAKEFLAGS RUSTUP_TOOLCHAIN POSTIO_FFI_FEATURES POSTIO_SWIFT_TESTS POSTIO_DEMO
# A toolchain manager can put its own cargo ahead of the shared cache.
shim="$HOME/Library/Application Support/mbx/bin"
if [ -x "$shim/cargo" ]; then export PATH="$shim:$PATH"; fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
started=$SECONDS
step() {
    local label=$1 start=$SECONDS
    shift
    printf '%s ... ' "$label"
    if ! "$@" >"$work/log" 2>&1; then
        echo "failed" >&2
        cat "$work/log" >&2
        exit 1
    fi
    echo "$((SECONDS - start))s"
}

step "Rust units for changed crates" scripts/test-fast.sh
(
    export MISE_CONFIG_DIR="${MISE_CONFIG_DIR:-${XDG_CONFIG_HOME:-$HOME/.config}/mise}"
    export MISE_STATE_DIR="${MISE_STATE_DIR:-${XDG_STATE_HOME:-$HOME/.local/state}/mise}"
    export MISE_DATA_DIR="${MISE_DATA_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/mise}"
    export MISE_CACHE_DIR="${MISE_CACHE_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/mise}"
    isolated=$(scripts/test-home.sh --export)
    eval "$isolated"
    step "Swift tests except on-device measurements" scripts/macos-test.sh --fast
)
# Tests build a demo library at the same cargo path. Bundle only after the normal build.
step "Mac app and helpers" scripts/macos-build.sh
if [ -z "${POSTIO_CODESIGN_IDENTITY:-}" ] && [ -d /Applications/Postio.app ]; then
    if codesign -d --extract-certificates="$work/cert" /Applications/Postio.app 2>/dev/null \
        && [ -f "$work/cert0" ]; then
        signer=$(shasum -a 1 "$work/cert0" | awk '{print toupper($1)}')
        if security find-identity -v -p codesigning | grep -Fq "$signer"; then
            export POSTIO_CODESIGN_IDENTITY="$signer"
            echo "Using the installed Postio signing identity."
        fi
    fi
fi
if [ "${POSTIO_CODESIGN_IDENTITY:--}" = - ]; then
    echo "Signing ad hoc. Keychain may ask again after a rebuild."
fi
step "Bundle and verify signature" scripts/macos-bundle.sh --local
app="macos/build/local/Postio Local.app"
if [ "$#" = 0 ]; then
    echo "Built $app in $((SECONDS - started))s. Use --accounts to switch to it."
    exit 0
fi

echo "Restarting Postio with your existing accounts."
swift - "$app" <<'SWIFT'
import AppKit

func stop(_ message: String) -> Never {
    FileHandle.standardError.write(Data("\(message)\n".utf8))
    exit(1)
}

func waitFor(_ ready: () -> Bool) {
    let deadline = ContinuousClock.now + .seconds(20)
    // NSRunningApplication refreshes when the main run loop spins.
    while !ready(), ContinuousClock.now < deadline {
        RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.1))
    }
}

let id = "dev.postio.Postio"
let files = FileManager.default
let source = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
let folder = files.homeDirectoryForCurrentUser.appendingPathComponent("Library/Developer/Postio")
let local = folder.appendingPathComponent(source.lastPathComponent, isDirectory: true)
guard let bundle = Bundle(url: source), bundle.bundleIdentifier == id else {
    stop("Invalid Postio build.")
}
let revision = bundle.object(forInfoDictionaryKey: "PostioRevision") as? String ?? "unknown"
do {
    try files.createDirectory(at: folder, withIntermediateDirectories: true)
    let lock = open(folder.path, O_RDONLY)
    guard lock >= 0, flock(lock, LOCK_EX | LOCK_NB) == 0 else {
        stop("Another local build may be starting. Try again shortly.")
    }
    defer { close(lock) }
    if files.fileExists(atPath: local.path), Bundle(url: local)?.bundleIdentifier != id {
        stop("Refusing to replace an unrecognized app at \(local.path).")
    }
    let running = NSRunningApplication.runningApplications(withBundleIdentifier: id)
    guard running.count <= 1 else { stop("Multiple copies of Postio are open. Quit them first.") }
    if let old = running.first {
        guard old.terminate() else { stop("Postio declined to quit.") }
        waitFor { old.isTerminated }
        guard old.isTerminated else { stop("Postio is still running. Quit it and try again.") }
    }
    if files.fileExists(atPath: local.path) {
        _ = try files.replaceItemAt(local, withItemAt: source)
    } else {
        try files.moveItem(at: source, to: local)
    }
    NSWorkspace.shared.openApplication(at: local, configuration: .init()) { _, error in
        if let error { stop(error.localizedDescription) }
    }
    func launched() -> NSRunningApplication? {
        NSRunningApplication.runningApplications(withBundleIdentifier: id).first {
            $0.bundleURL?.resolvingSymlinksInPath() == local.resolvingSymlinksInPath()
                && $0.isFinishedLaunching && !$0.isTerminated
        }
    }
    waitFor { launched() != nil }
    guard let app = launched() else {
        stop("Could not confirm that Postio Local started. Check the app before retrying.")
    }
    print("Running \(local.path) (\(revision), PID \(app.processIdentifier))")
} catch {
    stop("Could not switch to Postio Local. \(error.localizedDescription)")
}
SWIFT
echo "Tests, build and launch took $((SECONDS - started))s."
