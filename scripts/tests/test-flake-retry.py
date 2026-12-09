#!/usr/bin/env python3
"""Self-test for scripts/test-with-flake-retry.sh.

#886: two full workspace test runs while cutting v0.2.0 each threw a couple
of failures, never the same targets twice, none touching the release
commit's own diff -- and every one of them passed clean the moment it was
rerun alone. This is that triage, mechanised, against a stubbed `cargo`.

#1504: cutting v0.3.0 found the script itself had drifted -- it still ran
plain `cargo test`, from before this workspace adopted nextest, so it never
saw `.config/nextest.toml`'s `default-filter` and had no timeout backstop
when a measurement-tier test hung. The script now runs `cargo nextest run`
and parses nextest's own `Summary` section instead of cargo's per-target
one; this stub speaks nextest's shape.

Usage: scripts/tests/test-flake-retry.py
Exit status: 0 all cases behaved, 1 otherwise.
"""

from __future__ import annotations

import os
import stat
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
SCRIPT = HERE / "test-with-flake-retry.sh"

sys.path.insert(0, str(HERE / "lib"))
import patience  # noqa: E402  -- enabled by the sys.path line above

FAILURES: list[str] = []

CARGO_STUB = """#!/usr/bin/env bash
printf '%s\\n' "$*" >> "$STUB_DIR/calls"
if [ -n "${STUB_REPORT:-}" ]; then
    mkdir -p "$(dirname "$STUB_REPORT")"
    printf '%s\\n' "$*" > "$STUB_REPORT"
fi

# The first run, whichever scope it asked for: the whole workspace for a
# release, or one crate for the pull-request job that runs the widget
# suite, or the targets a red nightly's failures live in. Only the first
# run asks for --no-fail-fast; the retry below is one test and need not.
if printf '%s' "$*" | grep -q -- "nextest run" \
   && printf '%s' "$*" | grep -q -- "--no-fail-fast"; then
    if [ -f "$STUB_DIR/workspace-passes" ]; then
        echo "Summary [   0.010s] 400 tests run: 400 passed, 0 skipped"
        exit 0
    fi
    if [ -f "$STUB_DIR/no-summary" ]; then
        echo "error: could not compile \\`postio-core\\`" >&2
        exit 100
    fi
    if [ -f "$STUB_DIR/timeout" ]; then
        echo "     TIMEOUT [ 480.029s] (363/411) fake-crate::fake_suite tests::a_thing"
        echo "     Summary [ 721.819s] 411 tests run: 410 passed, 1 timed out, 30 skipped"
        echo "     TIMEOUT [ 480.029s] (363/411) fake-crate::fake_suite tests::a_thing"
        exit 100
    fi
    if [ -f "$STUB_DIR/padded" ]; then
        # nextest pads the count to the total's width once there are ten or more.
        echo "        FAIL [   6.716s] ( 96/411) fake-crate::fake_suite tests::a_thing"
        echo "     Summary [ 300.036s] 411 tests run: 410 passed, 1 failed, 30 skipped"
        echo "        FAIL [   6.716s] ( 96/411) fake-crate::fake_suite tests::a_thing"
        exit 100
    fi
    if [ -f "$STUB_DIR/coloured" ]; then
        # What a runner prints: Actions forces colour, and nextest paints
        # the status, the binary and each segment of the test's path apart.
        e=$(printf '\033')
        echo "$e[31;1m        FAIL$e[0m [   0.010s] (1/1) $e[35;1mfake-crate::fake_suite$e[0m $e[36mtests$e[0m$e[36m::$e[0m$e[34;1ma_thing$e[0m"
        echo "$e[31;1m     Summary$e[0m [   0.030s] $e[1m400$e[0m tests run: $e[1m399$e[0m passed, $e[1m1$e[0m failed"
        echo "$e[31;1m        FAIL$e[0m [   0.010s] (1/1) $e[35;1mfake-crate::fake_suite$e[0m $e[36mtests$e[0m$e[36m::$e[0m$e[34;1ma_thing$e[0m"
        exit 100
    fi
    echo "test result: FAILED"
    echo "        FAIL [   0.010s] (1/2) fake-crate::fake_suite tests::a_thing"
    echo "        FAIL [   0.020s] (2/2) fake-crate::fake_suite tests::b_thing"
    echo "Summary [   0.030s] 400 tests run: 398 passed, 2 failed, 0 skipped"
    echo "        FAIL [   0.010s] (1/2) fake-crate::fake_suite tests::a_thing"
    echo "        FAIL [   0.020s] (2/2) fake-crate::fake_suite tests::b_thing"
    exit 100
fi

if printf '%s' "$*" | grep -q -- "test(=tests::a_thing)"; then
    [ ! -f "$STUB_DIR/a-thing-fails-again" ] && exit 0
    echo "Summary [   0.010s] 1 test run: 0 passed, 1 failed, 0 skipped"
    echo "        FAIL [   0.010s] (1/1) fake-crate::fake_suite tests::a_thing"
    exit 100
fi

if printf '%s' "$*" | grep -q -- "test(=tests::b_thing)"; then
    [ ! -f "$STUB_DIR/b-thing-fails-again" ] && exit 0
    echo "Summary [   0.010s] 1 test run: 0 passed, 1 failed, 0 skipped"
    echo "        FAIL [   0.010s] (1/1) fake-crate::fake_suite tests::b_thing"
    exit 100
fi

echo "unexpected invocation: cargo $*" >&2
exit 1
"""


def run(
    stub_dir: Path,
    *args: str,
    actions: bool = False,
    env: dict[str, str] | None = None,
) -> subprocess.CompletedProcess[str]:
    environment = dict(os.environ)
    environment.pop("GITHUB_ACTIONS", None)
    environment.pop("POSTIO_NEXTEST_FILTER", None)
    environment.pop("POSTIO_FAILED_TESTS_FILE", None)
    environment.update(env or {})
    if actions:
        environment["GITHUB_ACTIONS"] = "true"
    environment["PATH"] = f"{stub_dir / 'bin'}:{environment['PATH']}"
    environment["STUB_DIR"] = str(stub_dir)
    return patience.run(
        ["bash", str(SCRIPT), *args],
        env=environment,
        capture_output=True,
        text=True,
        timeout=30,
    )


def stub(base: Path, *, flags: tuple[str, ...] = ()) -> Path:
    stub_dir = base / "stub"
    (stub_dir / "bin").mkdir(parents=True)
    cargo = stub_dir / "bin" / "cargo"
    cargo.write_text(CARGO_STUB, encoding="utf-8")
    cargo.chmod(cargo.stat().st_mode | stat.S_IEXEC)
    (stub_dir / "calls").write_text("", encoding="utf-8")
    for flag in flags:
        (stub_dir / flag).write_text("", encoding="utf-8")
    return stub_dir


def case(name: str, condition: bool, detail: str) -> None:
    if condition:
        print(f"ok    {name}")
    else:
        FAILURES.append(f"{name}: {detail}")


def main() -> int:
    with tempfile.TemporaryDirectory() as directory:
        stub_dir = stub(Path(directory), flags=("workspace-passes",))
        result = run(stub_dir)
        calls = (stub_dir / "calls").read_text(encoding="utf-8")
        case(
            "a green suite exits 0",
            result.returncode == 0,
            f"exit {result.returncode}; output:\n{result.stdout}{result.stderr}",
        )
        case(
            "a green suite never retries anything",
            calls.strip().count("\n") == 0,
            f"expected exactly one cargo invocation, got:\n{calls}",
        )

    with tempfile.TemporaryDirectory() as directory:
        stub_dir = stub(Path(directory), flags=("workspace-passes",))
        result = run(stub_dir, "ci", "postio-widgets")
        calls = (stub_dir / "calls").read_text(encoding="utf-8")
        case(
            "a package scopes the first run to that crate",
            "-p postio-widgets" in calls,
            f"expected `-p postio-widgets` in the invocation:\n{calls}",
        )
        case(
            "a package run does not also ask for the whole workspace",
            "--workspace" not in calls,
            f"both scopes were passed:\n{calls}",
        )
        case(
            "a package run still exits 0 on a green suite",
            result.returncode == 0,
            f"exit {result.returncode}; output:\n{result.stdout}{result.stderr}",
        )

    with tempfile.TemporaryDirectory() as directory:
        stub_dir = stub(Path(directory), flags=("workspace-passes",))
        run(stub_dir)
        calls = (stub_dir / "calls").read_text(encoding="utf-8")
        case(
            "no package means the whole workspace, which is what a release wants",
            "--workspace" in calls,
            f"the default scope was not the workspace:\n{calls}",
        )

    with tempfile.TemporaryDirectory() as directory:
        # Binaries built elsewhere (the agent's handed-off build): nothing is built, so the package
        # narrows by filter, every call carries the run arguments, and the report is in the store.
        stub_dir = stub(Path(directory))
        store = Path(directory) / "store"
        report = store / "ci" / "junit.xml"
        run_args = "--binaries-metadata /handoff/binaries.json --cargo-metadata /handoff/meta.json"
        run(stub_dir, "ci", "postio-widgets", env={
            "POSTIO_NEXTEST_RUN_ARGS": run_args,
            "POSTIO_NEXTEST_STORE": str(store),
            "POSTIO_NEXTEST_FILTER": "rdeps(=postio-ui)",
            "STUB_REPORT": str(report),
        })
        calls = (stub_dir / "calls").read_text(encoding="utf-8")
        lines = [line for line in calls.splitlines() if line.strip()]
        case(
            "built elsewhere, no call asks cargo for a package",
            lines and all("-p postio-widgets" not in line for line in lines),
            f"a call named the package:\n{calls}",
        )
        case(
            "built elsewhere, every call carries the run arguments",
            lines and all(run_args in line for line in lines),
            f"a call lacked them:\n{calls}",
        )
        case(
            "built elsewhere, the package narrows the first run by filter",
            "(rdeps(=postio-ui)) & package(postio-widgets)" in lines[0] if lines else False,
            f"first call:\n{lines[0] if lines else calls}",
        )
        kept = report.with_name("junit-run.xml")
        case(
            "built elsewhere, the whole run's report is kept in the store",
            kept.exists(),
            f"{kept} missing",
        )

    with tempfile.TemporaryDirectory() as directory:
        stub_dir = stub(Path(directory))
        target = Path(directory) / "target"
        report = target / "nextest" / "ci" / "junit.xml"
        run(stub_dir, env={"CARGO_TARGET_DIR": str(target), "STUB_REPORT": str(report)})
        kept = report.with_name("junit-run.xml")
        case(
            "the whole run's report survives the retries that rewrite it",
            kept.exists() and "--no-fail-fast" in kept.read_text(),
            f"{kept}: {kept.read_text() if kept.exists() else 'missing'}",
        )

    with tempfile.TemporaryDirectory() as directory:
        stub_dir = stub(Path(directory))
        result = run(stub_dir)
        out = result.stdout + result.stderr
        calls = (stub_dir / "calls").read_text(encoding="utf-8")
        case(
            "when every failing test passes alone, the release gate passes",
            result.returncode == 0,
            f"exit {result.returncode}; output:\n{out}",
        )
        case(
            "both failing tests were retried in isolation, by nextest filter expression",
            "test(=tests::a_thing)" in calls and "test(=tests::b_thing)" in calls,
            f"not every failing test was retried:\n{calls}",
        )
        case(
            "the retry names the test's own binary_id, not a bare crate name",
            "binary_id(fake-crate::fake_suite)" in calls,
            f"expected a binary_id() filter naming the test binary:\n{calls}",
        )
        case(
            "the output says which tests were confirmed flakes",
            "a_thing" in out and "b_thing" in out and "flake" in out,
            f"no flake confirmation in output:\n{out}",
        )

    with tempfile.TemporaryDirectory() as directory:
        stub_dir = stub(Path(directory))
        run(stub_dir, "ci-full")
        retries = (stub_dir / "calls").read_text(encoding="utf-8").splitlines()[1:]
        case(
            "a workspace run's retry asks for the whole workspace too",
            len(retries) == 2 and all("--workspace" in call for call in retries),
            f"retries were:\n{retries}",
        )
    with tempfile.TemporaryDirectory() as directory:
        stub_dir = stub(Path(directory))
        run(stub_dir, "ci", "postio-widgets")
        retries = (stub_dir / "calls").read_text(encoding="utf-8").splitlines()[1:]
        case(
            "a package run's retry keeps the package",
            len(retries) == 2 and all("-p postio-widgets" in call for call in retries),
            f"retries were:\n{retries}",
        )

    with tempfile.TemporaryDirectory() as directory:
        stub_dir = stub(Path(directory))
        result = run(stub_dir, actions=True)
        out = result.stdout + result.stderr
        case(
            "under GitHub Actions each confirmed flake is a ::warning:: annotation",
            "::warning" in out and out.count("::warning") >= 2 and "a_thing" in out,
            f"expected one ::warning:: per flake:\n{out}",
        )
    with tempfile.TemporaryDirectory() as directory:
        stub_dir = stub(Path(directory))
        result = run(stub_dir)
        out = result.stdout + result.stderr
        case(
            "off a runner there is no annotation syntax in the output",
            "::warning" not in out,
            f"annotation syntax printed outside Actions:\n{out}",
        )

    with tempfile.TemporaryDirectory() as directory:
        stub_dir = stub(Path(directory), flags=("timeout",))
        result = run(stub_dir)
        out = result.stdout + result.stderr
        calls = (stub_dir / "calls").read_text(encoding="utf-8")
        case(
            "a case that timed out is retried alone, as a failure is",
            "binary_id(fake-crate::fake_suite) & test(=tests::a_thing)" in calls,
            f"the timed-out case was not retried:\n{calls}\n{out}",
        )
        case(
            "a timed-out case that passes alone is a flake",
            result.returncode == 0,
            f"exit {result.returncode}; output:\n{out}",
        )

    with tempfile.TemporaryDirectory() as directory:
        stub_dir = stub(Path(directory), flags=("padded",))
        result = run(stub_dir)
        out = result.stdout + result.stderr
        calls = (stub_dir / "calls").read_text(encoding="utf-8")
        case(
            "a padded count, ( 96/411), is read and its failure retried alone",
            "binary_id(fake-crate::fake_suite) & test(=tests::a_thing)" in calls,
            f"the padded failure was not retried:\n{calls}\n{out}",
        )

    with tempfile.TemporaryDirectory() as directory:
        stub_dir = stub(Path(directory), flags=("b-thing-fails-again",))
        result = run(stub_dir)
        out = result.stdout + result.stderr
        case(
            "a test that fails twice is not a flake and blocks the release",
            result.returncode != 0,
            f"expected a non-zero exit, got {result.returncode}; output:\n{out}",
        )
        case(
            "a_thing, which only failed once, is still named as a flake",
            "a_thing" in out,
            f"a_thing should still be mentioned as confirmed:\n{out}",
        )
        case(
            "b_thing is named as the real failure",
            "b_thing" in out,
            f"b_thing should be named as the blocker:\n{out}",
        )

    with tempfile.TemporaryDirectory() as directory:
        stub_dir = stub(Path(directory), flags=("coloured",))
        result = run(stub_dir, actions=True)
        out = result.stdout + result.stderr
        calls = (stub_dir / "calls").read_text(encoding="utf-8")
        case(
            "a summary in colour is read, and its failure retried alone",
            "binary_id(fake-crate::fake_suite) & test(=tests::a_thing)" in calls,
            f"the coloured failure was not retried:\n{calls}\n{out}",
        )
        case(
            "a coloured failure that passes alone is a flake",
            result.returncode == 0,
            f"exit {result.returncode}; output:\n{out}",
        )

    with tempfile.TemporaryDirectory() as directory:
        stub_dir = stub(Path(directory), flags=("b-thing-fails-again",))
        result = run(
            stub_dir,
            "ci-full",
            "",
            "-p",
            "fake-crate",
            "--test=fake_suite",
            env={
                "POSTIO_NEXTEST_FILTER": "binary_id(fake-crate::fake_suite) & test(=tests::a_thing)"
            },
        )
        calls = (stub_dir / "calls").read_text(encoding="utf-8").splitlines()
        first = calls[0] if calls else ""
        retries = calls[1:]
        case(
            "target selection replaces --workspace on the first run",
            "-p fake-crate --test=fake_suite" in first and "--workspace" not in first,
            f"first run was:\n{first}",
        )
        case(
            "the filter narrows the first run, and a test gone from the branch is no error",
            "-E binary_id(fake-crate::fake_suite) & test(=tests::a_thing)" in first
            and "--no-tests=warn" in first,
            f"first run was:\n{first}",
        )
        case(
            "each isolated retry keeps the target selection",
            len(retries) == 2
            and all("-p fake-crate --test=fake_suite" in call for call in retries),
            f"retries were:\n{retries}",
        )
        case(
            "a narrowed run that still fails, fails",
            result.returncode != 0,
            f"exit {result.returncode}",
        )

    with tempfile.TemporaryDirectory() as directory:
        stub_dir = stub(Path(directory), flags=("b-thing-fails-again",))
        failed = Path(directory) / "failed.txt"
        run(stub_dir, env={"POSTIO_FAILED_TESTS_FILE": str(failed)})
        written = failed.read_text(encoding="utf-8") if failed.exists() else "<absent>"
        case(
            "only the test that failed twice is written, as `<binary_id> <test>`",
            written == "fake-crate::fake_suite tests::b_thing\n",
            f"the file held:\n{written!r}",
        )

    with tempfile.TemporaryDirectory() as directory:
        stub_dir = stub(Path(directory), flags=("no-summary",))
        result = run(stub_dir)
        calls = (stub_dir / "calls").read_text(encoding="utf-8")
        case(
            "a failure with no Summary section is not retried, and fails",
            result.returncode != 0,
            f"expected a non-zero exit, got {result.returncode}",
        )
        case(
            "nothing naming a_thing or b_thing was invoked -- there was nothing to retry",
            "a_thing" not in calls and "b_thing" not in calls,
            f"a retry was attempted with nothing to retry:\n{calls}",
        )

    for failure in FAILURES:
        print(f"FAIL  {failure}")
    if FAILURES:
        print(f"\n{len(FAILURES)} case(s) failed.")
        return 1
    print("test-with-flake-retry self-test passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
