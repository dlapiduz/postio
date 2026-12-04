#!/usr/bin/env python3
"""Every time of day Postio shows is written by `postio_ui::times`.

A person whose desktop runs a 12-hour clock saw "21:41" where every other app
said "9:41 PM", because about fifteen surfaces each wrote `%H:%M` (#2421). The
module takes the hour cycle the platform reports; a pattern written anywhere
else ignores it.

This fails on an hour or AM/PM directive (`%H`, `%I`, `%p`, `%R`, `%T`, ...) or
a hand-rolled `{:02}:{:02}` clock in a string literal, in the crates that draw
for a person, outside the module. The item a `#[cfg(test)]` marks may pin a
pattern to assert against; code after it is checked.

Fix: call `postio_ui::times::time` or one of its shapes (`weekday_time`,
`day_time`, `span`, ...). A time a person types, or one written into mail sent
to someone else, is not shown on their clock: keep that out of these crates or
use `times::typed_hh_mm`.
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OWNER = "crates/postio-ui/src/times.rs"
CRATES = ("postio-ui", "postio-focus", "postio-gtk", "postio-widgets", "postio-tui", "postio-ffi")

LITERAL = re.compile(r'"(?:[^"\\\n]|\\.)*"')
HOUR = re.compile(r"%[-_0^#]?[HIklpPrRTX]|\{:02\}:\{:02\}")


def offences(path: Path, rel: str) -> list[str]:
    found = []
    # Inside a `#[cfg(test)]` item: None outside, else the brace depth so far (0 before its `{`).
    testing = None
    for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        if line.strip().startswith("#[cfg(test)]"):
            testing = 0
            continue
        if line.lstrip().startswith("//"):
            continue
        if testing is not None:
            code = LITERAL.sub('""', line)
            opened = testing > 0 or "{" in code
            testing += code.count("{") - code.count("}")
            if opened and testing <= 0:
                testing = None
            continue
        for literal in LITERAL.findall(line):
            if HOUR.search(literal):
                found.append(f"  {rel}:{number}: {literal}")
    return found


def main(argv: list[str]) -> int:
    root = Path(argv[2]) if len(argv) == 3 and argv[1] == "--root" else ROOT
    if not (root / OWNER).exists():
        print(f"{OWNER} is missing: times of day have no home (#2421).")
        return 1
    found: list[str] = []
    for crate in CRATES:
        base = root / "crates" / crate / "src"
        for path in sorted(base.rglob("*.rs")) if base.is_dir() else []:
            rel = path.relative_to(root).as_posix()
            if rel != OWNER:
                found.extend(offences(path, rel))
    if found:
        print("A time of day is formatted outside postio_ui::times (#2421):")
        print("\n".join(found))
        print()
        print("Fix: call postio_ui::times::time or one of its shapes, so the")
        print("time follows the person's 12- or 24-hour clock.")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
