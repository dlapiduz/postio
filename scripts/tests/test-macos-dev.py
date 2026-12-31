#!/usr/bin/env python3
from __future__ import annotations

import os
import shutil
import sys
import tempfile
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent.parent
SANDBOXES = SCRIPTS.parent / "target" / "tmp"
sys.path.insert(0, str(SCRIPTS / "lib"))
import patience  # noqa: E402


def run(*args: str, fail: str = "") -> tuple[int, list[str]]:
    SANDBOXES.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=SANDBOXES) as tmp:
        root = Path(tmp).resolve()
        patience.run(["git", "init", "-q", str(root)], check=True, timeout=30)
        for source in ("postio-ui/src/lib.rs", "postio-extract-helper/src/main.rs"):
            path = root / "crates" / source
            path.parent.mkdir(parents=True)
            path.touch()
        patience.run(["git", "add", "crates"], cwd=root, check=True, timeout=30)
        tools = root / "scripts"
        tools.mkdir()
        for name in ("macos-dev.sh", "test-fast.sh"):
            shutil.copy(SCRIPTS / name, tools)
        stub = tools / "record"
        stub.write_text("""#!/usr/bin/env bash
name=${0##*/}
echo "$name $*" >> "$CALLS"
if [ "$name" = "$FAIL" ]; then exit 42; fi
case "$name" in
    test-home.sh) echo 'export POSTIO_STORE=isolated' ;;
    cargo|macos-test.sh) test "$POSTIO_STORE" = isolated ;;
    macos-build.sh) test -z "$POSTIO_SWIFT_TESTS$POSTIO_FFI_FEATURES$POSTIO_DEMO" ;;
    macos-bundle.sh) test "$POSTIO_CODESIGN_IDENTITY" = signer ;;
    swift) test "$POSTIO_STORE" != isolated ;;
esac
""")
        stub.chmod(0o755)
        shim = root / "Library/Application Support/mbx/bin/cargo"
        shim.parent.mkdir(parents=True)
        shim.symlink_to(stub)
        (tools / "cargo").write_text("#!/bin/sh\nexit 1\n")
        (tools / "cargo").chmod(0o755)
        for name in ("test-home.sh", "macos-test.sh", "macos-build.sh",
                     "macos-bundle.sh", "swift"):
            (tools / name).symlink_to(stub)
        calls = root / "calls"
        calls.touch()
        result = patience.run(
            ["bash", "scripts/macos-dev.sh", *args], cwd=root, timeout=30,
            env=dict(os.environ, PATH=f"{tools}:{os.environ['PATH']}", HOME=str(root),
                     CALLS=str(calls), FAIL=fail, POSTIO_SWIFT_TESTS="1",
                     POSTIO_DEMO="small", POSTIO_FFI_FEATURES="demo",
                     POSTIO_CODESIGN_IDENTITY="signer"),
            capture_output=True, text=True,
        )
        return result.returncode, [line.rstrip() for line in calls.read_text().splitlines()]


if __name__ == "__main__":
    build = ["test-home.sh --export", "cargo test -p postio-ui --lib",
             "test-home.sh --export", "macos-test.sh --fast",
             "macos-build.sh", "macos-bundle.sh --local"]
    status, steps = run("--accounts")
    assert status == 0 and steps == [*build, "swift - macos/build/local/Postio Local.app"], (status, steps)
    assert run() == (0, build)
    assert run("--release") == (2, [])
    assert run("--accounts", "--release") == (2, [])
    for index, step in enumerate(build):
        if step in build[:index]:
            continue
        status, steps = run("--accounts", fail=step.split()[0])
        assert status and steps == build[:index + 1], (step, status, steps)
    assert run("--accounts", fail="swift")[0] != 0
    print("ok    only a tested, bundled app can restart Postio with existing accounts")
