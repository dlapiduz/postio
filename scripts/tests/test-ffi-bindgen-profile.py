#!/usr/bin/env python3
"""Self-test: `ffi-bindgen.sh --release` reads the release library.

`macos-build.sh --release` builds `postio-ffi` in release and then generates
the Swift from it. The generator used to build and read a *debug* library
whatever its caller had built, so every release of the Mac app compiled the
workspace a second time in debug, for twenty minutes, to read metadata the
release library already carried.

`cargo` is stubbed: it records what it was asked and leaves a library where
a build of that profile would, so this costs nothing to run.
`test-ffi-bindgen.py` runs the real generator.

Usage: scripts/tests/test-ffi-bindgen-profile.py [script]
Exit status: 0 all cases behaved, 1 otherwise.
"""

from __future__ import annotations

import os
import shutil
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "lib"))

import patience  # noqa: E402  -- enabled by the sys.path line above

SCRIPTS = Path(__file__).resolve().parent.parent
BINDGEN = Path(sys.argv[1]) if len(sys.argv) > 1 else SCRIPTS / "ffi-bindgen.sh"

FAILURES: list[str] = []

CARGO_STUB = """#!/usr/bin/env bash
printf '%s\\n' "$*" >> "$STUB_DIR/cargo-args"
profile=debug
for arg in "$@"; do [ "$arg" = --release ] && profile=release; done
if [ "$1" = rustc ] && [[ " $* " == *cdylib* ]]; then
    mkdir -p "$CARGO_TARGET_DIR/$profile"
    touch "$CARGO_TARGET_DIR/$profile/libpostio_ffi.so"
fi
exit 0
"""


def case(name: str, condition: bool, detail: str) -> None:
    if condition:
        print(f"ok    {name}")
    else:
        FAILURES.append(f"{name}: {detail}")


def generate(*args: str) -> tuple[int, list[str], str]:
    with tempfile.TemporaryDirectory() as tmp:
        stub = Path(tmp)
        (stub / "bin").mkdir()
        cargo = stub / "bin" / "cargo"
        cargo.write_text(CARGO_STUB, encoding="utf-8")
        cargo.chmod(0o755)
        env = {
            **os.environ,
            "PATH": f"{stub / 'bin'}:{os.environ['PATH']}",
            "STUB_DIR": str(stub),
            "CARGO_TARGET_DIR": str(stub / "target"),
        }
        env.pop("POSTIO_FFI_FEATURES", None)
        done = patience.run(
            ["bash", str(BINDGEN), *args, str(stub / "out")],
            env=env, capture_output=True, text=True, timeout=60,
        )
        log = stub / "cargo-args"
        calls = log.read_text().splitlines() if log.exists() else []
        return done.returncode, calls, done.stderr


def mac_build(script: str, *args: str) -> list[str]:
    with tempfile.TemporaryDirectory() as tmp:
        repo = Path(tmp).resolve()
        patience.run(["git", "init", "-q", str(repo)], check=True, timeout=30)
        tools = repo / "scripts"
        tools.mkdir()
        for name in ("macos-build.sh", "macos-test.sh"):
            shutil.copy(SCRIPTS / name, tools / name)
        for name, body in {
            "install-shims.sh": "exit 0",
            "ffi-bindgen.sh": 'touch "${!#}"/postio_ffi{FFI.h,FFI.modulemap,.swift}',
            "cargo": 'echo "cargo $*" >> "$CALLS"; if [[ "$*" == *postio-tokens* ]]; then touch "${!#}"; fi',
            "xcrun": "echo 26.0",
            "swift": 'echo "swift $*" >> "$CALLS"',
        }.items():
            (tools / name).write_text("#!/usr/bin/env bash\n" + body + "\n")
            (tools / name).chmod(0o755)
        style = repo / "styles.css"
        parser = repo / "crates/postio-ui/src/tokens.rs"
        emitter = parser.with_name("bin") / "postio-tokens.rs"
        palette = repo / "crates/postio-ui/data/reader-tokens.css"
        emitter.parent.mkdir(parents=True)
        palette.parent.mkdir(parents=True)
        for source in (style, parser, emitter, palette):
            source.touch()
        target = repo / "artifacts"
        (target / "debug").mkdir(parents=True)
        log = repo / "calls"
        env = dict(os.environ, PATH=f"{tools}:{os.environ['PATH']}", CALLS=str(log),
                   CARGO_TARGET_DIR=str(target), POSTIO_DESIGN_SYSTEM=str(style))
        app = repo / "macos/Sources/PostioFFI/postio_ffi.swift"
        app.parent.mkdir(parents=True)
        app.write_text("app bindings")
        result = patience.run(["bash", str(tools / script), *args], env=env, text=True,
                              capture_output=True, timeout=30)
        calls = log.read_text().replace(str(target), "$TARGET").splitlines() if log.exists() else []
        case(f"{script} {' '.join(args)} succeeds", result.returncode == 0, result.stderr)
        if script == "macos-test.sh":
            test = repo / "macos/.build/tests/bindings/PostioFFI/postio_ffi.swift"
            case("testing leaves the app's bindings and Swift build intact",
                 test.is_file() and app.read_text() == "app bindings"
                 and any("--scratch-path .build/tests/swift" in c for c in calls), str(calls))
        else:
            output = repo / "macos/Sources/PostioKit/Generated/Tokens.swift"
            for changed in (None, style, parser, emitter, palette, output):
                if changed:
                    changed.write_text("revised")
                log.write_text("")
                result = patience.run(["bash", str(tools / script), "--lib-only"], env=env,
                                      capture_output=True, text=True, timeout=30)
                action = f"regenerates on a change to {changed.name}" if changed else "reuses unchanged output"
                case(f"the token generator {action}", result.returncode == 0
                     and ("postio-tokens" in log.read_text()) == bool(changed), result.stderr)
        return calls


def main() -> int:
    status, calls, err = generate("--release")
    builds = [c for c in calls if c.startswith("rustc")]
    runs = [c for c in calls if c.startswith("run")]
    case("--release generates", status == 0, f"exit {status}: {err}")
    case("--release builds the library in release, and nothing in debug",
         bool(builds) and all("--release" in c.split() for c in builds),
         f"cargo was asked: {calls}")
    case("a release keeps both forms of the library",
         any("staticlib,cdylib" in c.split() for c in builds),
         f"cargo was asked: {calls}")
    case("--release runs the generator in release, on the release library",
         bool(runs) and all("--release" in c.split() and "/release/libpostio_ffi" in c for c in runs),
         f"cargo was asked: {calls}")

    status, calls, err = generate()
    case("with no flag it is the debug library, as before",
         status == 0 and calls and not any("--release" in c.split() for c in calls)
         and any("/debug/libpostio_ffi" in c for c in calls),
         f"exit {status}, cargo was asked: {calls}, {err}")

    case("a debug build emits only the library the Mac loads",
         any("--crate-type cdylib" in c and "staticlib" not in c for c in calls),
         f"cargo was asked: {calls}")
    case("the build leaves generated Swift out of the formatter",
         any("generate" in c.split() and "--no-format" in c.split() for c in calls),
         f"cargo was asked: {calls}")

    calls = mac_build("macos-build.sh")
    case("the app builds both helpers and links the selected target",
         all(any(name in c for c in calls) for name in ("postio-extract-helper", "postio-mcp"))
         and any("swift build" in c and "-L$TARGET/debug" in c for c in calls), str(calls))
    for args in ((), ("--fast", "--filter", "DraftTests")):
        calls = mac_build("macos-test.sh", *args)
        case("tests generate tokens without building the app's companion binaries",
             any("postio-tokens" in c for c in calls) and not any(c.startswith("cargo build ") for c in calls),
             str(calls))
        swift = next((c for c in calls if c.startswith("swift test ")), "")
        case("only fast tests skip measurements, and keep the requested filter",
             "-L$TARGET/debug" in swift and "--fast" not in swift
             and ("--skip SystemModelMeasurements" in swift) == bool(args)
             and (not args or "--filter DraftTests" in swift), swift)

    if FAILURES:
        print("\nFAILED:", *FAILURES, sep="\n  ")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
