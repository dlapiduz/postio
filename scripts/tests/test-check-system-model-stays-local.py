#!/usr/bin/env python3
"""Self-test for scripts/checks/check-system-model-stays-local.py.

Throwaway repositories in a temp dir, one per way the rule holds or breaks.
The real repository is never touched.

Usage: scripts/tests/test-check-system-model-stays-local.py
Exit status: 0 all cases behaved, 1 otherwise.
"""

from __future__ import annotations

import subprocess
import sys
import tempfile
from pathlib import Path

CHECK = Path(__file__).resolve().parent.parent / "checks" / "check-system-model-stays-local.py"
FAILURES: list[str] = []
SOURCES = "macos/Sources/PostioKit/"


def expect(name: str, files: dict[str, str], code: int, *seen: str) -> None:
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        for rel, text in files.items():
            path = root / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text)
        result = subprocess.run(
            [sys.executable, str(CHECK), "--root", str(root)], capture_output=True, text=True
        )
    output = result.stdout + result.stderr
    if result.returncode != code:
        FAILURES.append(f"{name}: exit {result.returncode}, wanted {code}\n{output}")
    for text in seen:
        if text not in output:
            FAILURES.append(f"{name}: output lacks {text!r}\n{output}")


def main() -> int:
    expect(
        "the on-device model with no tools passes",
        {SOURCES + "SystemModel.swift": "let session = LanguageModelSession(model: .default, tools: [])\n"},
        0,
    )
    expect(
        "Private Cloud Compute fails",
        {SOURCES + "Cloud.swift": "let model = PrivateCloudComputeLanguageModel()\n"},
        1,
        "Cloud.swift:1: names `PrivateCloudComputeLanguageModel`",
    )
    expect(
        "a tool the model could call fails",
        {SOURCES + "Tools.swift": "struct Archive: Tool {\n    let name = \"archive\"\n}\n"},
        1,
        "Tools.swift:1: declares a `Tool`",
    )
    expect(
        "a tool added by an extension fails",
        {SOURCES + "Tools.swift": "extension Mailbox.Archive: Tool {}\n"},
        1,
        "Tools.swift:1: declares a `Tool`",
    )
    expect(
        "a tool handed to a session fails",
        {SOURCES + "Ask.swift": "LanguageModelSession(model: .default, tools: [archive])\n"},
        1,
        "Ask.swift:1: hands the model tools",
    )
    expect(
        "a word in a comment is not code",
        {SOURCES + "Notes.swift": "// Never PrivateCloudComputeLanguageModel.\nlet x = 1\n"},
        0,
    )
    expect(
        "a generated binding is not the app's code",
        {"macos/Sources/PostioFFI/postio_ffi.swift": "struct Tool: Tool {}\n"},
        0,
    )
    expect("no macOS sources cannot be checked", {"README.md": "x\n"}, 2)
    for failure in FAILURES:
        print(f"FAIL {failure}", file=sys.stderr)
    if FAILURES:
        return 1
    print("check-system-model-stays-local self-test passed.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
