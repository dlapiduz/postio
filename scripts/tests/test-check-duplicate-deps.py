#!/usr/bin/env python3
"""Self-test for scripts/checks/check-duplicate-deps.py."""

import subprocess
import sys
import tempfile
from pathlib import Path

CHECK = Path(__file__).resolve().parents[1] / "checks/check-duplicate-deps.py"


def run(root: Path, *extra: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, str(CHECK), "--root", str(root), *extra],
        capture_output=True,
        text=True,
        check=False,
    )


def write(path: Path, body: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(body, encoding="utf-8")


def main() -> int:
    with tempfile.TemporaryDirectory() as raw:
        root = Path(raw)
        write(
            root / "Cargo.lock",
            '[[package]]\nname = "foo"\nversion = "1.0.0"\n'
            '[[package]]\nname = "foo"\nversion = "2.0.0"\n'
            '[[package]]\nname = "bar"\nversion = "1.0.0"\n',
        )
        res = run(root, "--update")
        assert res.returncode == 0, res.stderr
        assert run(root).returncode == 0

        # Adding a new duplicate fails.
        write(
            root / "Cargo.lock",
            '[[package]]\nname = "foo"\nversion = "1.0.0"\n'
            '[[package]]\nname = "foo"\nversion = "2.0.0"\n'
            '[[package]]\nname = "bar"\nversion = "1.0.0"\n'
            '[[package]]\nname = "bar"\nversion = "2.0.0"\n',
        )
        res = run(root)
        assert res.returncode == 1 and "bar: 2 versions" in res.stdout, res.stdout

        # Removing a duplicate demands shrinking the baseline.
        write(
            root / "Cargo.lock",
            '[[package]]\nname = "foo"\nversion = "2.0.0"\n'
            '[[package]]\nname = "bar"\nversion = "1.0.0"\n',
        )
        res = run(root)
        assert res.returncode == 1 and "baseline says 2" in res.stdout, res.stdout

    print("test-check-duplicate-deps: passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
