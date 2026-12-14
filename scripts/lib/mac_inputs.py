"""Which changed path calls for Swift tests in a worktree or a landing batch."""

from __future__ import annotations

import json
import re
import subprocess
import sys
from pathlib import Path

DIRECT = re.compile(
    r"^(macos/(?!.*\.md$)|Design/_ds/industry-[^/]+/styles\.css$|"
    r"scripts/(macos-[\w-]+|ffi-bindgen)\.sh$|scripts/lib/mac_inputs\.py$)"
)
WORKSPACE = re.compile(
    r"^(\.cargo/|Cargo\.(toml|lock)$|rust-toolchain\.toml$|"
    r"scripts/(linker|cc-wrapper|rustc-wrapper|install-shims)\.sh$)"
)


def trigger(tree: Path, paths: list[str], *, fast: bool = False) -> str | None:
    for path in paths:
        if DIRECT.match(path):
            return path
    if fast:
        return None
    crates = [path for path in paths if path.startswith("crates/") and not path.endswith(".md")]
    for path in paths:
        if WORKSPACE.match(path):
            return path
    if not crates:
        return None
    # Cargo knows about renamed and platform-specific dependencies. No resolution or downloads.
    asked = subprocess.run(["cargo", "metadata", "--format-version", "1", "--no-deps"],
                           cwd=tree, capture_output=True, text=True)
    if asked.returncode:
        return "the workspace, which cargo metadata could not read"
    packages = {p["name"]: p for p in json.loads(asked.stdout)["packages"]}
    roots = ["postio-ffi", "postio-extract-helper", "postio-mcp", "postio-uniffi-bindgen", "postio-ui"]
    reached: set[str] = set()
    while roots:
        name = roots.pop()
        if name in reached or name not in packages:
            continue
        reached.add(name)
        package = packages[name]
        directory = Path(package["manifest_path"]).resolve().parent.relative_to(tree.resolve())
        for path in crates:
            if path.startswith(f"{directory.as_posix()}/"):
                return path
        roots.extend(d["name"] for d in package["dependencies"] if d["kind"] != "dev")
    return None


if __name__ == "__main__":
    print(trigger(Path.cwd(), sys.stdin.read().splitlines(), fast="--fast" in sys.argv[1:]) or "")
