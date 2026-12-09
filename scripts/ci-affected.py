#!/usr/bin/env python3
"""Which tests a diff obliges a pull request to run (ADR 0051), as `key=value`
lines for $GITHUB_OUTPUT. Changed paths on stdin, one per line.

    tests=all|some|none
    filter=<nextest filterset over the changed packages: rdeps(=a) | rdeps(=b)>
    packages=<what `Tests` builds: the changed packages and every crate above them, minus GTK>
    gtk=yes|no             the affected set reaches postio-gtk or postio-widgets
    gtk_packages=<which of those two the GTK job builds>
    storyboards=yes|no     the registry, a GTK crate or storyboards/ changed
    changed=<the packages the paths map to>
    test_args, gtk_args, doc_args=<the package arguments for cargo: Tests, the GTK job, doctests>

Fails safe: an empty list, a path in no rule, a crate the workspace lacks or a
manifest it cannot read all answer `tests=all`. The graph is read from the
manifests (as `lib/ffi-closure.py` does), so `What changed` needs no toolchain.

Usage: scripts/ci-affected.py [--root <repo>]
"""

from __future__ import annotations

import re
import sys
import tomllib
from pathlib import Path

GTK = ("postio-gtk", "postio-widgets")
DEP_SECTIONS = ("dependencies", "dev-dependencies", "build-dependencies")
ALL = "*all*"

# First match wins. A path outside a crate maps to the crates whose tests read it, to every crate
# (it changes how all of them build or run), or to none. Repo files a test reads are found by
# `scripts/checks/check-affected-paths.py`, which fails when one is missing here.
PATH_RULES: list[tuple[str, object]] = [
    (r"^crates/postio-workspace-hack/", ALL),
    (r"^(Cargo\.(toml|lock)|rust-toolchain\.toml)$", ALL),
    (r"^\.cargo/", ALL),
    (r"^\.config/", ALL),
    # The jobs that build and run the tests, and the checkout and toolchain setup under them.
    (r"^(\.woodpecker/(build|clippy|tests|integration|gtk|storyboards)\.yaml"
     r"|scripts/woodpecker/(lib|run)\.sh"
     r"|scripts/woodpecker/jobs/(build|clippy|tests|integration|gtk|storyboards)\.sh)$", ALL),
    # packaging.rs asserts what the release's Flatpak stage checks.
    (r"^scripts/woodpecker/jobs/release\.sh$", ["postio-gtk"]),
    # How every test binary is built, linked or set up to run.
    (r"^scripts/(linker|cc-wrapper|rustc-wrapper|install-shims|install-nextest|test-home"
     r")\.(sh|py)$", ALL),
    (r"^scripts/(headless-runner|test-headless)\.sh$", ["postio-gtk", "postio-widgets"]),
    (r"^docs/config\.md$", ["postio-config"]),
    (r"^docs/keybindings\.md$", ["postio-ui"]),
    (r"^storyboards/", ["postio-gtk", "postio-storyboard"]),
    (r"^screens/", ["postio-storyboard"]),
    (r"^scripts/checks/", ["postio-storyboard"]),
    # Nothing here reaches a Rust test: prose, design, the Swift half (the macOS job's), CI that is
    # not this tier, and the tooling, which has its own self-tests.
    (r"^crates/[^/]+/CLAUDE\.md$", []),
    (r"^(docs|Design|specs|\.specify|\.claude|macos|flatpak|fuzz)/", []),
    (r"^\.(github|woodpecker)/", []),
    (r"^scripts/", []),
    (r"^[^/]*\.md$", []),
    (r"^(LICENSE[^/]*|\.gitignore|\.rgignore|\.gitmessage|\.gitattributes|mise\.toml|deny\.toml"
     r"|\.editorconfig|rustfmt\.toml|clippy\.toml)$", []),
]

# What the storyboard passes (`every_command`, `storyboard_catalogue`) read beyond the GTK crates:
# the command registry and the gap list.
STORYBOARD_PATHS = re.compile(
    r"^(crates/postio-core/src/(registry|command)\.rs$"
    r"|crates/postio-(gtk|widgets|storyboard)/"
    r"|storyboards/)"
)


class Unplaceable(Exception):
    pass


def read_graph(root: Path) -> tuple[dict[str, str], dict[str, set[str]]]:
    """Directory name -> package name, and package -> the workspace packages it depends on."""
    dirs: dict[str, str] = {}
    deps: dict[str, set[str]] = {}
    for manifest in sorted((root / "crates").glob("*/Cargo.toml")):
        try:
            parsed = tomllib.loads(manifest.read_text())
        except (OSError, tomllib.TOMLDecodeError) as error:
            raise Unplaceable(f"{manifest}: {error}") from error
        name = parsed.get("package", {}).get("name")
        if not name:
            raise Unplaceable(f"{manifest} has no [package] name")
        dirs[manifest.parent.name] = name
        deps[name] = {
            dep for section in DEP_SECTIONS for dep in parsed.get(section, {})
            if dep.startswith("postio-")
        }
    if not dirs:
        raise Unplaceable(f"no crates under {root}")
    return dirs, deps


def changed_packages(files: list[str], dirs: dict[str, str]) -> set[str] | None:
    """The packages the paths map to; None means the whole workspace."""
    changed: set[str] = set()
    for path in files:
        for pattern, target in PATH_RULES:
            if re.search(pattern, path):
                if target == ALL:
                    return None
                changed.update(target)  # type: ignore[arg-type]
                break
        else:
            crate = re.match(r"^crates/([^/]+)/", path)
            if not crate or crate.group(1) not in dirs:
                print(f"ci-affected: no rule places {path}; running everything", file=sys.stderr)
                return None
            changed.add(dirs[crate.group(1)])
    return changed


def dependents(changed: set[str], deps: dict[str, set[str]]) -> set[str]:
    """`changed` and every package that depends on one of them, as nextest's `rdeps` selects."""
    above = set(changed)
    grew = True
    while grew:
        grew = False
        for name, needs in deps.items():
            if name not in above and needs & above:
                above.add(name)
                grew = True
    return above


def select(packages) -> str:
    return " ".join(f"-p {name}" for name in sorted(packages))


def answer(files: list[str], root: Path) -> dict[str, str]:
    everything = {
        "tests": "all", "filter": "all()", "packages": "", "gtk": "yes",
        "gtk_packages": " ".join(sorted(GTK)), "storyboards": "yes", "changed": "",
        "test_args": "--workspace " + " ".join(f"--exclude {name}" for name in sorted(GTK)),
        "gtk_args": select(GTK), "doc_args": "--workspace",
    }
    if not files:
        return everything
    try:
        dirs, deps = read_graph(root)
    except Unplaceable as error:
        print(f"ci-affected: {error}; running everything", file=sys.stderr)
        return everything
    changed = changed_packages(files, dirs)
    if changed is None:
        return everything
    unknown = changed - deps.keys()
    if unknown:
        print(f"ci-affected: rules name {sorted(unknown)}, not in the workspace", file=sys.stderr)
        return everything

    above = dependents(changed, deps)
    gtk = sorted(above & set(GTK))
    return {
        "tests": "some" if changed else "none",
        "filter": " | ".join(f"rdeps(={name})" for name in sorted(changed)),
        "packages": " ".join(sorted(above - set(GTK))),
        "gtk": "yes" if gtk else "no",
        "gtk_packages": " ".join(gtk),
        "storyboards": "yes" if any(STORYBOARD_PATHS.search(f) for f in files) else "no",
        "changed": " ".join(sorted(changed)),
        "test_args": select(above - set(GTK)),
        "gtk_args": select(gtk),
        "doc_args": select(above),
    }


def main() -> int:
    root = Path(__file__).resolve().parent.parent
    if len(sys.argv) == 3 and sys.argv[1] == "--root":
        root = Path(sys.argv[2])
    elif len(sys.argv) != 1:
        print(__doc__, file=sys.stderr)
        return 2
    files = [line.strip() for line in sys.stdin if line.strip()]
    for key, value in answer(files, root).items():
        print(f"{key}={value}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
