#!/usr/bin/env python3
"""Self-test for scripts/clippy-alone.sh.

A throwaway workspace reproduces main on 2026-12-04: `lib` has an item used
only under its `extra` feature but not gated by it, and `tool` turns `extra`
on. `cargo clippy --workspace` passes, because every member's features are
unified; `clippy -p app`, which a landing runs, builds `lib` without `extra`
and fails on dead code. The script must fail the same way, and pass once
the item is gated.

Each fixture names its own `build-dir`, so the machine-wide one is untouched.

Usage: scripts/tests/test-clippy-alone.py
Exit status: 0 all cases behaved, 1 otherwise.
"""

from __future__ import annotations

import os
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
SCRIPT = HERE / "clippy-alone.sh"
FAILURES: list[str] = []

UNGATED = "const HELPER: u8 = 1;\n\n/// Only with `extra`.\n#[cfg(feature = \"extra\")]\npub fn extra() -> u8 { HELPER + 1 }\n"
GATED = UNGATED.replace("const", "#[cfg(feature = \"extra\")]\nconst")


def write(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def crate(ws: Path, name: str, deps: str = "", features: str = "") -> None:
    write(ws / name / "Cargo.toml",
          f'[package]\nname = "{name}"\nversion = "0.1.0"\nedition = "2021"\n\n'
          f"[dependencies]\n{deps}\n{features}")


def fixture(root: Path) -> Path:
    ws = root / "ws"
    write(ws / "Cargo.toml", '[workspace]\nresolver = "2"\nmembers = ["lib", "tool", "app"]\n')
    write(ws / ".cargo" / "config.toml", '[build]\nbuild-dir = "{workspace-root}/target"\n')
    write(ws / "rust-toolchain.toml", (HERE.parent / "rust-toolchain.toml").read_text())
    crate(ws, "lib", features="[features]\nextra = []\n")
    write(ws / "lib" / "src" / "lib.rs", "//! Fixture.\n\n" + UNGATED)
    crate(ws, "tool", deps='lib = { path = "../lib", features = ["extra"] }\n')
    write(ws / "tool" / "src" / "lib.rs", "//! Fixture.\n\n/// Uses the feature.\npub fn go() -> u8 { lib::extra() }\n")
    crate(ws, "app", deps='lib = { path = "../lib" }\n')
    write(ws / "app" / "src" / "lib.rs", "//! Fixture.\n\n/// Builds `lib` alone.\npub fn go() {}\n")
    return ws


def run(ws: Path, *cmd: str) -> subprocess.CompletedProcess:
    return subprocess.run(list(cmd), cwd=ws, capture_output=True, text=True)


def expect(case: str, cond: bool, detail: str, proc: subprocess.CompletedProcess | None = None) -> None:
    if cond:
        print(f"  ok   {case}: {detail}")
        return
    print(f"  FAIL {case}: {detail}")
    if proc is not None:
        print(proc.stdout + proc.stderr)
    FAILURES.append(f"{case}: {detail}")


def main() -> int:
    os.environ.pop("RUSTUP_TOOLCHAIN", None)
    if not SCRIPT.exists():
        print(f"FAIL {SCRIPT.name} does not exist", file=sys.stderr)
        return 1
    with tempfile.TemporaryDirectory(prefix="postio-clippy-alone-") as tmp:
        ws = fixture(Path(tmp))
        subprocess.run(["git", "init", "-q"], cwd=ws, check=True)

        print("case: an item used only under a feature, not gated by it")
        whole = run(ws, "cargo", "clippy", "--workspace", "--all-targets", "--", "-D", "warnings")
        expect("setup", whole.returncode == 0, "a --workspace clippy passes", whole)
        alone = run(ws, "bash", str(SCRIPT))
        expect("alone", alone.returncode != 0, f"the script fails (exit {alone.returncode})", alone)
        expect("alone", "HELPER" in alone.stdout + alone.stderr and "-p lib" in alone.stdout,
               "and names the crate and the dead item", alone)

        print("case: only the crates named are linted alone")
        other = run(ws, "bash", str(SCRIPT), "tool", "app")
        expect("named", other.returncode == 0 and "-p lib" not in other.stdout,
               f"naming crates without lib leaves lib out (exit {other.returncode})", other)
        named = run(ws, "bash", str(SCRIPT), "lib")
        expect("named", named.returncode != 0 and "-p lib" in named.stdout,
               f"naming lib lints it (exit {named.returncode})", named)

        print("case: the item gated")
        write(ws / "lib" / "src" / "lib.rs", "//! Fixture.\n\n" + GATED)
        alone = run(ws, "bash", str(SCRIPT))
        expect("gated", alone.returncode == 0, f"the script passes (exit {alone.returncode})", alone)

    if FAILURES:
        print(f"\n{len(FAILURES)} assertion(s) failed", file=sys.stderr)
        return 1
    print("\nclippy-alone self-test passed.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
