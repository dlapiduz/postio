#!/usr/bin/env python3
"""Self-test: every path a reviewer's prompt names is a file in the review bundle.

The prompt says its paths are relative to the bundle directory. The bundler
used to put `runs/` and `base/` there as symlinks, and a reviewer's file
search does not follow them: every reviewer of one round reported a bundle
holding only `acceptance.md` and `manifest.json`. This builds the real
`postio-storyboard`, bundles a one-step run, renders the prompt, and looks
for each named path by walking the bundle without following links.

No network, no display; everything is written under a temporary directory.

Usage: scripts/tests/test-review-bundle-paths.py
Exit status: 0 the bundle holds what the prompt names, 1 otherwise.
"""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent

OBSERVATION = {
    "window": "open", "view": "list", "scope": "Inbox",
    "keyboard": {"region": "list", "field": None, "typing": False, "reachable": True,
                 "widget": "GtkListView"},
    "cursor": {"index": 0, "id": "1", "subject": "A subject"},
    "rows": {"first_visible": None, "count": 1}, "selection": {"count": 0},
    "overlay": {"kind": "none", "mode": None},
    "notice": {"text": None, "tone": None, "undo": False}, "banner": {"title": None},
    "reading": {"id": None, "focused": None, "scroll": None},
    "composer": {"open": False, "detached": False}, "back_depth": None, "app": {},
}


def run_json() -> dict:
    return {
        "storyboard": {"name": "sample", "hash": "h"}, "app": "focus", "variant": {},
        "ignored_axes": [], "tree_key": "k", "commit": "c", "delivery": "chain",
        "renderer": "cairo", "stride": 2, "seed": "small", "preset": None,
        "status": {"status": "passed"},
        "steps": [{
            "step": 0, "id": None, "input": None, "expect": None,
            "outcome": {"outcome": "delivered"}, "observation": OBSERVATION, "checks": [],
            "settle": {"settle": "settled", "ms": 1},
            "frame": {"path": "00.png", "hash": "x"}, "second_window": None,
            "outlined": "00.outlined.png",
        }],
    }


def tool() -> Path:
    subprocess.run(["cargo", "build", "-q", "-p", "postio-storyboard"], cwd=ROOT, check=True)
    meta = subprocess.run(["cargo", "metadata", "--format-version", "1", "--no-deps"],
                          cwd=ROOT, check=True, capture_output=True, text=True).stdout
    return Path(json.loads(meta)["target_directory"]) / "debug" / "postio-storyboard"


def files_without_following_links(root: Path) -> set[str]:
    found = set()
    for here, _, names in os.walk(root, followlinks=False):
        for name in names:
            path = Path(here) / name
            if path.is_file() and not path.is_symlink():
                found.add(path.relative_to(root).as_posix())
    return found


def main() -> int:
    bin_ = tool()
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        strip = tmp / "runs" / "focus" / "sample" / "default"
        strip.mkdir(parents=True)
        (strip / "run.json").write_text(json.dumps(run_json()))
        for frame in ("00.png", "00.outlined.png"):
            (strip / frame).write_bytes(b"png")
        (tmp / "catalogue" / "list").mkdir(parents=True)
        (tmp / "catalogue" / "list" / "sample.toml").write_text(
            'source = { kind = "flow", ref = "x" }\n[[step]]\ncommand = "back"\n')
        (tmp / "design").mkdir()
        (tmp / "acceptance.md").write_text("# acceptance\n")
        bundle = tmp / "bundle"
        subprocess.run([bin_, "bundle", "--runs", tmp / "runs", "--acceptance",
                        tmp / "acceptance.md", "--catalogue", tmp / "catalogue",
                        "--design-dir", tmp / "design", "--out", bundle], check=True)
        prompt = subprocess.run([bin_, "prompt", bundle, "--batch", "1"], check=True,
                                capture_output=True, text=True).stdout

        if "relative to the\nbundle directory" not in prompt:
            print("FAIL: the prompt no longer says its paths are relative to the bundle;"
                  " update this test with it")
            return 1
        named = set(re.findall(r"`((?:runs|base)/[^`]+)`", prompt))
        if not named:
            print("FAIL: the prompt names no run or frame paths; this test checks nothing")
            return 1
        present = files_without_following_links(bundle)
        missing = sorted(named - present)
        for path in sorted(named):
            print(f"  {'ok  ' if path in present else 'FAIL'} {path}")
        if missing:
            print("FAIL: the prompt names paths a file search of the bundle cannot find"
                  " (a symlinked directory is not searched): " + ", ".join(missing))
            return 1
    print("ok: every path the prompt names is a file in the bundle")
    return 0


if __name__ == "__main__":
    sys.exit(main())
