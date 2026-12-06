#!/usr/bin/env python3
"""Hold the Mac's model to the Mac, with nothing to act with (spec 018 FR-052, FR-053).

`endpoint = "system"` asks Apple's on-device model. Apple also offers a model
in its Private Cloud Compute, which takes the text off the Mac; a model run
anywhere but this machine is never allowed (spec 018 Q2). And the model reads
mail an attacker wrote, so it is given no tool to call. Nothing in the app's
Swift may name the cloud model, declare a `Tool`, or hand a session tools.

Exit status: 0 clean, 1 a forbidden use is found, 2 the check could not run.

Usage:
    python3 scripts/checks/check-system-model-stays-local.py
    python3 scripts/checks/check-system-model-stays-local.py --root DIR   # a fixture
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

SOURCES = "macos/Sources"
GENERATED = ("macos/Sources/PostioFFI/", "macos/Sources/postio_ffiFFI/")

RULES = [
    (
        re.compile(r"\bPrivateCloudComputeLanguageModel\b"),
        "names `PrivateCloudComputeLanguageModel`; the model runs on this Mac only",
    ),
    (
        re.compile(r"^\s*(?:\w+\s+)*(?:struct|class|actor|enum|extension)\s+[\w.]+\s*:[^{]*\bTool\b"),
        "declares a `Tool`; the model reads mail an attacker wrote and is given nothing to call",
    ),
    (
        re.compile(r"\btools:\s*\[\s*[^\]\s]"),
        "hands the model tools; a session is opened with `tools: []`",
    ),
]


def main(argv: list[str]) -> int:
    root = Path(__file__).resolve().parents[2]
    args = argv[1:]
    if args[:1] == ["--root"] and len(args) > 1:
        root = Path(args[1])
    elif args:
        print(f"system model check could not run: unknown argument {args[0]}", file=sys.stderr)
        return 2
    sources = root / SOURCES
    if not sources.is_dir():
        print(f"system model check could not run: no {sources}", file=sys.stderr)
        return 2
    problems: list[str] = []
    for path in sorted(sources.rglob("*.swift")):
        rel = path.relative_to(root).as_posix()
        if rel.startswith(GENERATED):
            continue
        for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), start=1):
            code = line.split("//", 1)[0]
            for pattern, why in RULES:
                if pattern.search(code):
                    problems.append(f"{rel}:{number}: {why}")
    if problems:
        print("system model check FAILED", file=sys.stderr)
        for problem in problems:
            print(f"  {problem}", file=sys.stderr)
        return 1
    print("system model check passed (on this Mac only, with no tools).")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
