#!/usr/bin/env python3
"""Self-test for scripts/linker.sh, the `postio-linker` shim.

An executable links the crate's whole dependency stack, and a third to a
half of it is the symbol table: `ffi_suite` is 124 MB as linked and 85 MB
stripped. Nothing reads those symbols but a `RUST_BACKTRACE` dump, a profiler
or a debugger, and a panic's own message carries its `file:line` as data. So
the linker strips every executable (test, application, example, build
script) and nothing else:

  * a shared library is linked untouched (`-shared`, `-dynamiclib` on
    macOS): rustc finds a proc macro by its symbols, and the bindings
    generator reads the cdylib's;
  * on Linux the linker strips (`-Wl,--strip-all`); on macOS ld64 cannot
    drop global symbols, so `strip` runs on the output after a link that
    succeeded, which is what rustc's own `strip = "symbols"` does there;
  * `POSTIO_KEEP_SYMBOLS=1` keeps them, for a backtrace or a profile with
    names in it;
  * mold is still used when present, exactly as before.

The cases run on a fake `cc`, `strip`, `mold` and `uname`, so both platforms
are exercised wherever this runs.

Usage: scripts/tests/test-linker.py
Exit status: 0 all cases behaved, 1 otherwise.
"""

from __future__ import annotations

import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
LINKER = HERE / "linker.sh"

FAILURES: list[str] = []

LOG = """#!/usr/bin/env bash
printf '%s %s\\n' "$(basename "$0")" "$*" >> "$POSTIO_TEST_LOG"
"""


def case(name: str, condition: bool, detail: str) -> None:
    if condition:
        print(f"ok    {name}")
    else:
        FAILURES.append(f"{name}: {detail}")


def fakes(root: Path, system: str, *, mold: bool = False, cc_status: int = 0) -> Path:
    bin_dir = root / "bin"
    bin_dir.mkdir(parents=True)
    tools = {
        "cc": LOG + f"exit {cc_status}\n",
        "strip": LOG,
        "uname": f"#!/usr/bin/env bash\necho {system}\n",
    }
    if mold:
        tools["mold"] = LOG
    for name, text in tools.items():
        path = bin_dir / name
        path.write_text(text, encoding="utf-8")
        path.chmod(0o755)
    # PATH holds only this directory, so a host's own mold cannot answer `command -v mold`.
    for name in ("bash", "basename"):
        (bin_dir / name).symlink_to(shutil.which(name))
    return bin_dir


def link(root: Path, system: str, args: list[str], *, env: dict[str, str] | None = None,
         mold: bool = False, cc_status: int = 0) -> tuple[int, list[str]]:
    bin_dir = fakes(root, system, mold=mold, cc_status=cc_status)
    log = root / "log"
    log.touch()
    environment = {
        "PATH": str(bin_dir),
        "POSTIO_TEST_LOG": str(log),
        "HOME": str(root),
    }
    environment.update(env or {})
    result = subprocess.run([str(bin_dir / "bash"), str(LINKER), *args], env=environment,
                            capture_output=True, text=True)
    return result.returncode, log.read_text(encoding="utf-8").splitlines()


def main() -> int:
    plain = ["main.o", "-o", "/t/deps/postio-1a2b"]
    shared = ["lib.o", "-shared", "-o", "/t/deps/libpostio_ffi.so"]
    dylib = ["lib.o", "-dynamiclib", "-o", "/t/deps/libpostio_ffi.dylib"]

    with tempfile.TemporaryDirectory() as raw:
        base = Path(raw)

        status, calls = link(base / "l-exe", "Linux", plain)
        case("Linux strips an executable as it links",
             status == 0 and calls == ["cc " + " ".join(plain) + " -Wl,--strip-all"],
             f"exit {status}, calls {calls}")

        status, calls = link(base / "l-lib", "Linux", shared)
        case("Linux leaves a shared library its symbols",
             calls == ["cc " + " ".join(shared)],
             f"calls {calls}")

        status, calls = link(base / "l-mold", "Linux", plain, mold=True)
        case("Linux still links with mold when it is there",
             calls == ["cc " + " ".join(plain) + " -Wl,--strip-all -fuse-ld=mold"],
             f"calls {calls}")

        status, calls = link(base / "d-exe", "Darwin", plain)
        case("macOS strips an executable after the link",
             status == 0 and calls == ["cc " + " ".join(plain), "strip /t/deps/postio-1a2b"],
             f"exit {status}, calls {calls}")

        status, calls = link(base / "d-lib", "Darwin", dylib)
        case("macOS leaves a dynamic library its symbols",
             calls == ["cc " + " ".join(dylib)],
             f"calls {calls}")

        status, calls = link(base / "d-fail", "Darwin", plain, cc_status=3)
        case("a failed link is reported as it failed, and nothing is stripped",
             status == 3 and calls == ["cc " + " ".join(plain)],
             f"exit {status}, calls {calls}")

        keep = {"POSTIO_KEEP_SYMBOLS": "1"}
        status, calls = link(base / "l-keep", "Linux", plain, env=keep)
        case("POSTIO_KEEP_SYMBOLS=1 keeps them on Linux",
             calls == ["cc " + " ".join(plain)],
             f"calls {calls}")
        status, calls = link(base / "d-keep", "Darwin", plain, env=keep)
        case("POSTIO_KEEP_SYMBOLS=1 keeps them on macOS",
             calls == ["cc " + " ".join(plain)],
             f"calls {calls}")

    for failure in FAILURES:
        print(f"FAIL  {failure}", file=sys.stderr)
    if FAILURES:
        print(f"\n{len(FAILURES)} case(s) failed.", file=sys.stderr)
        return 1
    print("linker self-test passed.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
