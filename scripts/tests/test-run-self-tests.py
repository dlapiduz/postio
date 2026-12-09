#!/usr/bin/env python3
"""Self-test for scripts/run-self-tests.sh (#1257).

The runner used to be inline in `ci.yml`, and it decided which failing logs to
print by grepping their *content*:

    if ! grep -qE "passed|ok\\b" "$log"; then ... tail -n 40 "$log"

Every self-test here prints `ok  <case>` per passing case before reporting
failures, so that filter skipped the log of any test that failed after getting
one case right -- which is nearly all of them. The job announced "a tooling
self-test failed; its output follows" and then followed with nothing, twice in
one day, and both times the only way to the cause was reproducing it locally.
The second was a real race, not a flake.

Which tests failed is known from their exit status, so nothing has to be
guessed from their text. That is what this covers.

It also covers the thing that made the bug invisible: a fixture that prints
`ok` and *then* fails is the exact shape the old filter dropped.

Usage: scripts/tests/test-run-self-tests.py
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

HERE = Path(__file__).resolve().parent.parent
RUNNER = HERE / "run-self-tests.sh"

FAILURES: list[str] = []

PRINTS_OK_THEN_FAILS = """#!/usr/bin/env python3
import sys
print("ok    the first case behaved")
print("FAIL  the-telltale-line: it did not", file=sys.stderr)
sys.exit(1)
"""

PASSES = """#!/usr/bin/env python3
print("ok    everything behaved")
print("all cases behaved")
"""

CRASHES_IMMEDIATELY = """#!/usr/bin/env python3
raise SystemExit("the-crash-line: nothing ran at all")
"""


def case(name: str, condition: bool, detail: str) -> None:
    if condition:
        print(f"ok    {name}")
    else:
        FAILURES.append(f"{name}: {detail}")


NOT_APPLICABLE = (
    "#!/usr/bin/env python3\n"
    "import sys\n"
    "print('not applicable on this platform: no mutter here')\n"
    "sys.exit(77)\n"
)


def run(directory: Path, logs: Path):
    return patience.run(
        ["bash", str(RUNNER), "--dir", str(directory), "--logs", str(logs), "--jobs", "2"],
        capture_output=True,
        text=True,
        timeout=120,
    )


def write(directory: Path, name: str, body: str) -> None:
    path = directory / name
    path.write_text(body, encoding="utf-8")
    path.chmod(0o755)


def main() -> int:
    with tempfile.TemporaryDirectory() as raw:
        base = Path(raw)

        good = base / "good"
        good.mkdir()
        write(good, "test-a.py", PASSES)
        write(good, "test-b.py", PASSES)
        result = run(good, base / "logs-good")
        case(
            "a clean run succeeds",
            result.returncode == 0,
            f"exit {result.returncode}: {result.stdout!r} {result.stderr!r}",
        )
        case(
            "and says how many it ran",
            "2" in result.stdout,
            f"the count is missing: {result.stdout!r}",
        )

        timed = base / "timed"
        timed.mkdir()
        fake_clock = base / "clock"
        fake_clock.write_text("1700000000\n", encoding="utf-8")
        date_stub_dir = base / "date-stub"
        date_stub_dir.mkdir()
        real_date = shutil.which("date")
        assert real_date, "date must be on PATH"
        (date_stub_dir / "date").write_text(
            f"#!/bin/sh\nif [ \"$1\" = \"+%s\" ]; then cat \"$FAKE_CLOCK\"; exit 0; fi\nexec {real_date} \"$@\"\n",
            encoding="utf-8",
        )
        (date_stub_dir / "date").chmod(0o755)
        write(timed, "test-quick.py", PASSES)
        write(
            timed,
            "test-slow.py",
            "import os\nfrom pathlib import Path\n"
            "p = Path(os.environ['FAKE_CLOCK'])\n"
            "p.write_text(f'{int(p.read_text().strip()) + 5}\\n')\n"
            "print('ok')\n",
        )
        result = patience.run(
            ["bash", str(RUNNER), "--dir", str(timed), "--logs", str(base / "logs-timed"), "--jobs", "1"],
            capture_output=True,
            text=True,
            timeout=120,
            env={**os.environ, "PATH": f"{date_stub_dir}:{os.environ.get('PATH', '')}", "FAKE_CLOCK": str(fake_clock)},
        )
        out = result.stdout
        case(
            "it names the slowest self-tests with their seconds",
            "slowest" in out and "test-slow.py" in out and "s " in out.split("slowest", 1)[-1],
            f"no timing report: {out!r}",
        )
        case(
            "slowest first",
            "slowest" in out
            and out.split("slowest", 1)[-1].find("test-slow.py")
            < max(out.split("slowest", 1)[-1].find("test-quick.py"), 10**9 if "test-quick.py" not in out.split("slowest", 1)[-1] else 0),
            f"order wrong: {out!r}",
        )

        skipping = base / "skipping"
        skipping.mkdir()
        write(skipping, "test-kept.py", PASSES)
        write(skipping, "test-heavy.py", "import sys\nprint('should not run')\nsys.exit(1)\n")
        result = patience.run(
            ["bash", str(RUNNER), "--dir", str(skipping), "--logs", str(base / "logs-skip"),
             "--jobs", "2", "--skip", "test-heavy.py"],
            capture_output=True, text=True, timeout=120,
        )
        out = result.stdout + result.stderr
        case("a skipped self-test does not run", result.returncode == 0, out)
        case("the run says which it skipped", "skipped" in out and "test-heavy.py" in out, out)
        case("the rest still run", "running 1 self-test" in out, out)

        mixed = base / "mixed"
        mixed.mkdir()
        write(mixed, "test-passes.py", PASSES)
        write(mixed, "test-ok-then-fails.py", PRINTS_OK_THEN_FAILS)
        result = run(mixed, base / "logs-mixed")
        combined = result.stdout + result.stderr

        case(
            "a failing self-test fails the run",
            result.returncode != 0,
            f"exit {result.returncode}: {combined}",
        )
        case(
            "and it names which one failed",
            "test-ok-then-fails" in combined,
            f"the failing test is not named:\n{combined}",
        )
        case(
            "and shows its output even though it printed `ok` first",
            "the-telltale-line" in combined,
            "the failing test's own output was not surfaced -- this is exactly "
            f"#1257, where the job announced a failure and printed nothing:\n{combined}",
        )
        case(
            "and does not bury it under the passing test's output",
            "everything behaved" not in combined,
            f"a passing test's log was printed too:\n{combined}",
        )

        crashing = base / "crashing"
        crashing.mkdir()
        write(crashing, "test-crashes.py", CRASHES_IMMEDIATELY)
        result = run(crashing, base / "logs-crash")
        combined = result.stdout + result.stderr
        case(
            "a test that fails before printing anything is still surfaced",
            result.returncode != 0 and "the-crash-line" in combined,
            f"exit {result.returncode}:\n{combined}",
        )

        # A runner that starts nothing must not report success (#1151): `xargs -a` is GNU, and a
        # stub xargs that refuses reproduces what BSD did on every Mac.
        stub = base / "stub-bin"
        stub.mkdir()
        (stub / "xargs").write_text(
            "#!/bin/sh\necho 'xargs: invalid option -- a' >&2\nexit 1\n"
        )
        (stub / "xargs").chmod(0o755)

        starved = base / "starved"
        starved.mkdir()
        write(starved, "test-a.py", PASSES)
        broken = patience.run(
            [
                "bash",
                str(RUNNER),
                "--dir",
                str(starved),
                "--logs",
                str(base / "logs-starved"),
                "--jobs",
                "2",
            ],
            capture_output=True,
            text=True,
            timeout=120,
            env={**os.environ, "PATH": f"{stub}:{os.environ.get('PATH', '')}"},
        )
        combined = broken.stdout + broken.stderr
        case(
            "a runner that could not start its children says so, not 'passed'",
            broken.returncode != 0 and "every self-test passed" not in combined,
            f"exit {broken.returncode}:\n{combined}",
        )
        case(
            "and says how many of them actually ran",
            "ran 0 of 1" in combined,
            f"it did not say what it managed:\n{combined}",
        )

        elsewhere = base / "elsewhere"
        elsewhere.mkdir()
        write(elsewhere, "test-a.py", PASSES)
        write(elsewhere, "test-elsewhere.py", NOT_APPLICABLE)
        result = run(elsewhere, base / "logs-elsewhere")
        combined = result.stdout + result.stderr
        case(
            "a test that declares itself not applicable does not fail the run",
            result.returncode == 0,
            f"exit {result.returncode}:\n{combined}",
        )
        case(
            "and the run says one stood down, rather than counting it as passed",
            "1 not applicable" in combined,
            f"the run did not account for it:\n{combined}",
        )
        case(
            "and names which one, so it can be checked rather than trusted",
            "test-elsewhere.py" in combined,
            f"it did not name the test that stood down:\n{combined}",
        )

    for failure in FAILURES:
        print(f"FAIL  {failure}", file=sys.stderr)
    if FAILURES:
        print(f"\n{len(FAILURES)} case(s) failed", file=sys.stderr)
        return 1
    print("\nrun-self-tests: all cases behaved")
    return 0


if __name__ == "__main__":
    sys.exit(main())
