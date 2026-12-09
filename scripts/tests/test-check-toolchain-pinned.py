#!/usr/bin/env python3
"""Self-test for scripts/checks/check-toolchain-pinned.py.

The guard passes on the real tree once the pin is in place, and would pass
just as cheerfully if it had stopped looking at anything. So: throwaway trees
in a temp dir, one per way the rule can be met or broken, and an assertion for
each. The real repository is never touched and nothing here reaches the
network.

Usage: scripts/tests/test-check-toolchain-pinned.py
Exit status: 0 all cases behaved, 1 otherwise.
"""

from __future__ import annotations

import os
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
CHECK = HERE / "checks" / "check-toolchain-pinned.py"

FAILURES: list[str] = []

PIPELINE_PINNED = """\
when:
  - event: pull_request
steps:
  - name: rust
    image: bash
    commands:
      - scripts/woodpecker/run.sh rust
"""

PIPELINE_FLOATING_INLINE = """\
steps:
  - name: rust
    image: bash
    commands:
      - rustup default stable
      - scripts/woodpecker/run.sh rust
"""

PIPELINE_PYTHON_DIRECT = """\
steps:
  - name: title
    image: bash
    commands:
      - python3 scripts/commit-msg.py --title "$T"
"""

PIPELINE_SCRIPT_BARE = """\
steps:
  - name: checks
    image: bash
    commands: [scripts/check.sh]
"""

PIPELINE_PATH_FILTER = """\
when:
  - event: pull_request
    path:
      - "scripts/woodpecker/jobs/hooks.sh"
      - ".claude/hooks/**"
steps:
  - name: hooks
    image: bash
    commands:
      # python3 scripts/old.py ran here once
      - scripts/woodpecker/run.sh hooks
"""

LIB = """\
wp_toolchain() {
    rustup default "$(sed -n 's/^channel *= *"\\(.*\\)"/\\1/p' rust-toolchain.toml)" >/dev/null
    mise install --quiet --yes
}
"""

LIB_WITHOUT_MISE = """\
wp_toolchain() {
    # mise install used to run here
    scripts/install-shims.sh
}
"""

JOB_FLOATING = """\
rustup toolchain install stable --profile minimal
rustup default stable
"""

JOB_DATED_NIGHTLY = """\
toolchain=nightly-2026-08-24
rustup toolchain install nightly-2026-08-24 --profile minimal
cargo +nightly-2026-08-24 fuzz run parse
"""

JOB_BARE_NIGHTLY = "rustup toolchain install nightly --profile minimal\n"
JOB_LITERAL_VERSION = "rustup default 1.98.0\n"
JOB_CARGO_STABLE = "cargo +stable build --workspace\n"
JOB_COMMENTED = "# never `rustup default stable` here: the file decides\ncargo build\n"


def build_tree(
    root: Path, *, toolchain: str | None, pipeline: str, manifest: str | None = None,
    mise: str | None = None, lib: str | None = LIB, job: str | None = None,
) -> None:
    """A git repository with an optional rust-toolchain.toml, one pipeline, its library and job.

    `manifest` is the workspace `Cargo.toml`. Omitted for the cases that
    predate the MSRV rule, which is correct: with no manifest there is no
    `rust-version` to disagree with the pin, and the rule stays silent."""
    subprocess.run(["git", "init", "-q"], cwd=root, check=True)
    if toolchain is not None:
        (root / "rust-toolchain.toml").write_text(toolchain, encoding="utf-8")
    if manifest is not None:
        (root / "Cargo.toml").write_text(manifest, encoding="utf-8")
    if mise is not None:
        (root / "mise.toml").write_text(mise, encoding="utf-8")
    pipelines = root / ".woodpecker"
    pipelines.mkdir(parents=True)
    (pipelines / "ci.yaml").write_text(pipeline, encoding="utf-8")
    jobs = root / "scripts" / "woodpecker" / "jobs"
    jobs.mkdir(parents=True)
    if lib is not None:
        (root / "scripts" / "woodpecker" / "lib.sh").write_text(lib, encoding="utf-8")
    if job is not None:
        (jobs / "rust.sh").write_text(job, encoding="utf-8")


def case(
    name: str,
    *,
    toolchain: str | None,
    pipeline: str = PIPELINE_PINNED,
    expected: int,
    env_toolchain: str | None = None,
    strict: bool = False,
    manifest: str | None = None,
    mise: str | None = None,
    lib: str | None = LIB,
    job: str | None = None,
) -> None:
    """Assert the check's verdict on one tree."""
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        build_tree(root, toolchain=toolchain, pipeline=pipeline, manifest=manifest, mise=mise,
                   lib=lib, job=job)
        scripts = root / "scripts"
        (scripts / CHECK.name).write_bytes(CHECK.read_bytes())
        argv = [sys.executable, str(scripts / CHECK.name)] + (
            ["--strict"] if strict else []
        )
        environment = dict(os.environ)
        environment.pop("RUSTUP_TOOLCHAIN", None)
        if env_toolchain is not None:
            environment["RUSTUP_TOOLCHAIN"] = env_toolchain
        status = subprocess.run(
            argv, cwd=root, capture_output=True, text=True, env=environment
        ).returncode
    if status != expected:
        FAILURES.append(f"{name}: expected exit {expected}, got {status}")


def main() -> int:
    exact = '[toolchain]\nchannel = "1.98.0"\n'

    case(
        "an exact pin with a pipeline that honours it passes",
        toolchain=exact,
        expected=0,
    )

    case(
        "no rust-toolchain.toml at all fails",
        toolchain=None,
        expected=1,
    )
    for label, job, expected in (
        ("a job that installs `stable` fails even with a pin present", JOB_FLOATING, 1),
        ("a dated nightly is a pin, not a float", JOB_DATED_NIGHTLY, 0),
        ("a bare nightly is still refused", JOB_BARE_NIGHTLY, 1),
        ("a literal version in a job is a second pin and fails", JOB_LITERAL_VERSION, 1),
        ("`cargo +stable` floats and fails", JOB_CARGO_STABLE, 1),
        ("a selection named only in a comment passes", JOB_COMMENTED, 0),
    ):
        case(label, toolchain=exact, job=job, expected=expected)
    case(
        "a step command `rustup default stable` fails too",
        toolchain=exact,
        pipeline=PIPELINE_FLOATING_INLINE,
        expected=1,
    )

    def manifest_with(version: str | None) -> str:
        head = "[workspace]\nresolver = \"3\"\nmembers = []\n\n[workspace.package]\n"
        return head if version is None else head + f'rust-version = "{version}"\n'

    case(
        "an MSRV older than the pin fails",
        toolchain=exact,
        manifest=manifest_with("1.90"),
        expected=1,
    )
    case(
        "an MSRV matching the pin passes",
        toolchain=exact,
        manifest=manifest_with("1.98"),
        expected=0,
    )
    case(
        "no rust-version at all passes",
        toolchain=exact,
        manifest=manifest_with(None),
        expected=0,
    )
    case(
        "an MSRV of 1.9 against a 1.10 pin fails",
        toolchain='[toolchain]\nchannel = "1.100.0"\n',
        manifest=manifest_with("1.9"),
        expected=1,
    )

    # `channel = "stable"` floats like `rustup default stable` did, and mise's RUSTUP_TOOLCHAIN beats
    # rust-toolchain.toml (`rust = "latest"` outlived the 1.99 bump).
    for label, mise_toml, expected in (
        ("mise.toml naming rust is a second pin and fails", '[tools]\npython = "3.14.7"\nrust = "latest"\n', 1),
        ("mise.toml naming an exact rust fails too", '[tools]\nrust = "1.99.0"\n', 1),
        ("mise.toml without rust passes", '[tools]\npython = "3.14.7"\n', 0),
        ("rust named only in a comment passes", '# Rust: rust-toolchain.toml owns it\n[tools]\njq = "1.8.1"\n', 0),
    ):
        case(label, toolchain=exact, expected=expected, mise=mise_toml)

    for floating in ("stable", "beta", "nightly", "1.98"):
        expected = 0 if floating == "1.98" else 1
        case(
            f'channel = "{floating}" is {"accepted" if expected == 0 else "refused"}',
            toolchain=f'[toolchain]\nchannel = "{floating}"\n',
                expected=expected,
        )

    case(
        "a mismatched RUSTUP_TOOLCHAIN warns but passes",
        toolchain=exact,
        env_toolchain="1.97.1",
        expected=0,
    )
    case(
        "a mismatched RUSTUP_TOOLCHAIN fails under --strict",
        toolchain=exact,
        env_toolchain="1.97.1",
        strict=True,
        expected=1,
    )
    case(
        "a RUSTUP_TOOLCHAIN that agrees with the pin is not a skew",
        toolchain=exact,
        env_toolchain="1.98.0-x86_64-unknown-linux-gnu",
        strict=True,
        expected=0,
    )

    mise_py = '[tools]\npython = "3.14.7"\n'
    for label, pipeline, lib, expected in (
        ("a step running python3 directly fails", PIPELINE_PYTHON_DIRECT, LIB, 1),
        ("a step running scripts/ outside run.sh fails", PIPELINE_SCRIPT_BARE, LIB, 1),
        ("a step through run.sh passes", PIPELINE_PINNED, LIB, 0),
        ("scripts/ in a path filter or a comment needs nothing", PIPELINE_PATH_FILTER, LIB, 0),
        ("a library that no longer runs mise install fails", PIPELINE_PINNED, LIB_WITHOUT_MISE, 1),
        ("pipelines without the library fail", PIPELINE_PINNED, None, 1),
    ):
        case(label, toolchain=exact, pipeline=pipeline, lib=lib, expected=expected, mise=mise_py)

    for failure in FAILURES:
        print(f"FAIL {failure}", file=sys.stderr)
    if FAILURES:
        print(f"\n{len(FAILURES)} case(s) failed.", file=sys.stderr)
        return 1
    print("check-toolchain-pinned self-test passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
