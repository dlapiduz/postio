#!/usr/bin/env python3
"""Name the checks a set of changed paths will schedule on a pull request.

`issue-land.sh` used to ask `gh pr checks` whether anything was going to run
and merge if the answer was "no checks reported". That answer means two
different things -- "this branch schedules no workflow" and "GitHub has not
registered one yet" -- and the script could not tell them apart. Lost one
way it cost a re-run; lost the other it merged a five-crate change before CI
started (#135, #139, #131).

The branch's own diff is what knows, so this decides from the diff. The
workflow files are the authority: their `on.pull_request` filters say
exactly which changes schedule them, and reading those is not a guess.
Woodpecker pipelines (`.woodpecker/*.yaml`) are read the same way, from
their `when:` constraints, and named by the commit status they report
(`ci/woodpecker/<file>`).

    scripts/checks/ci-expected-workflows.py crates/postio-core/src/lib.rs
    git diff --name-only origin/main...HEAD | scripts/checks/ci-expected-workflows.py

Prints one name per line: Actions workflows, then Woodpecker statuses, each
in filename order. With neither --workflows nor --woodpecker, both of this
repository's directories are read; naming one reads only that one.

`--best-effort` prints instead the expected checks that run on a Mac agent,
which a caller may stop waiting for while they are pending.

Exit status:
  0  at least one workflow will run -- the caller must wait for a check
  1  nothing will run
  2  the workflows could not be read; the caller should assume the worst

No network, no `gh`, no git. Given the same paths it answers the same way
every time, which is the whole point: the old heuristic did not.
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

# A very small YAML reader: PyYAML is not on the CI image. It must handle anchors and aliases,
# because ci.yml defines its prose ignore list once as `&prose`; skipping the alias would claim
# every prose PR runs CI.


class YamlError(Exception):
    """The subset reader met something it will not guess about."""


def _strip_comment(text: str) -> str:
    """Drop a trailing `# comment`, respecting quotes."""
    out: list[str] = []
    quote: str | None = None
    for i, ch in enumerate(text):
        if quote:
            if ch == quote:
                quote = None
        elif ch in "'\"":
            quote = ch
        elif ch == "#" and (i == 0 or text[i - 1] in " \t"):
            break
        out.append(ch)
    return "".join(out).strip()


def _scalar(text: str) -> str:
    text = text.strip()
    if len(text) >= 2 and text[0] == text[-1] and text[0] in "'\"":
        return text[1:-1]
    return text


def _flow_sequence(text: str) -> list[str]:
    """`[main, release]` -> ['main', 'release']."""
    inner = text.strip()[1:-1].strip()
    if not inner:
        return []
    return [_scalar(part) for part in inner.split(",")]


_KEY = re.compile(r"^([^\s:][^:]*):(?:\s+(.*))?$")


class _Reader:
    def __init__(self, text: str) -> None:
        self.lines: list[tuple[int, str]] = []
        for raw in text.splitlines():
            stripped = _strip_comment(raw)
            if not stripped:
                continue
            self.lines.append((len(raw) - len(raw.lstrip(" ")), stripped))
        self.pos = 0
        self.anchors: dict[str, object] = {}

    def _peek(self) -> tuple[int, str] | None:
        return self.lines[self.pos] if self.pos < len(self.lines) else None

    def parse(self, indent: int) -> object:
        """Read the block at `indent` or deeper. Mapping, list, or None."""
        head = self._peek()
        if head is None or head[0] < indent:
            return None
        if head[1].startswith("- "):
            return self._sequence(head[0])
        return self._mapping(head[0])

    def _sequence(self, indent: int) -> list[object]:
        items: list[object] = []
        while True:
            head = self._peek()
            if head is None or head[0] != indent or not head[1].startswith("- "):
                break
            item = head[1][2:].strip()
            if item[:1] not in "'\"" and _KEY.match(item):
                # `- key: value` opens a mapping whose other keys sit two columns in.
                self.lines[self.pos] = (indent + 2, item)
                items.append(self._mapping(indent + 2))
                continue
            self.pos += 1
            items.append(_scalar(item))
        return items

    def _mapping(self, indent: int) -> dict[str, object]:
        node: dict[str, object] = {}
        while True:
            head = self._peek()
            if head is None or head[0] < indent:
                break
            if head[0] > indent:
                raise YamlError(f"unexpected indent at {head[1]!r}")
            match = _KEY.match(head[1])
            if match is None:
                break
            self.pos += 1
            key = _scalar(match.group(1))
            rest = (match.group(2) or "").strip()
            node[key] = self._value(rest, indent)
        return node

    def _value(self, rest: str, indent: int) -> object:
        anchor: str | None = None
        if rest.startswith("&"):
            name, _, remainder = rest[1:].partition(" ")
            anchor, rest = name, remainder.strip()
        if rest.startswith("*"):
            name = rest[1:].strip()
            if name not in self.anchors:
                raise YamlError(f"alias *{name} has no anchor")
            value: object = self.anchors[name]
        elif rest.startswith("["):
            value = _flow_sequence(rest)
        elif rest:
            value = _scalar(rest)
        else:
            value = self.parse(indent + 1)
        if anchor is not None:
            self.anchors[anchor] = value
        return value


    def document(self, wanted: set[str]) -> dict[str, object]:
        """Top-level keys, descending into `wanted` and stepping over the rest.

        `jobs:` is most of a workflow file and none of this script's business:
        it holds block scalars, sequences of mappings and expression syntax,
        all of which a reader this size would have to either implement or
        choke on. Skipping it wholesale is not a shortcut -- it is the reason
        the reader can stay small enough to be worth trusting.
        """
        node: dict[str, object] = {}
        while True:
            head = self._peek()
            if head is None:
                break
            if head[0] != 0:
                self.pos += 1
                continue
            match = _KEY.match(head[1])
            if match is None:
                self.pos += 1
                continue
            self.pos += 1
            key = _scalar(match.group(1))
            if key in wanted:
                node[key] = self._value((match.group(2) or "").strip(), 0)
            else:
                self._skip_block()
        return node

    def _skip_block(self) -> None:
        while True:
            head = self._peek()
            if head is None or head[0] == 0:
                break
            self.pos += 1


def load_workflow(path: Path) -> dict[str, object]:
    reader = _Reader(path.read_text(encoding="utf-8"))
    return reader.document({"name", "on", "true", "True"})


def load_pipeline(path: Path) -> dict[str, object]:
    return _Reader(path.read_text(encoding="utf-8")).document({"when", "labels"})


def runs_on_a_mac(document: dict[str, object]) -> bool:
    """Pinned to a macOS agent: a laptop that may be asleep, so its check may never report."""
    labels = document.get("labels")
    return isinstance(labels, dict) and str(labels.get("platform", "")).startswith("darwin/")


# GitHub filter patterns, not shell globs or gitignore: `*` and `?` stop at a slash, `**` crosses,
# patterns match the whole path, and a leading `!` reverses an earlier match.


def _pattern_to_regex(pattern: str) -> re.Pattern[str]:
    out: list[str] = []
    i = 0
    while i < len(pattern):
        ch = pattern[i]
        if ch == "*":
            if pattern.startswith("**", i):
                if pattern.startswith("**/", i):
                    out.append("(?:.*/)?")
                    i += 3
                    continue
                out.append(".*")
                i += 2
                continue
            out.append("[^/]*")
        elif ch == "?":
            out.append("[^/]")
        else:
            out.append(re.escape(ch))
        i += 1
    return re.compile("".join(out) + r"\Z")


def path_matches(path: str, patterns: list[str]) -> bool:
    """GitHub's ordered evaluation: a later `!` pattern undoes an earlier hit."""
    matched = False
    for pattern in patterns:
        if pattern.startswith("!"):
            if _pattern_to_regex(pattern[1:]).match(path):
                matched = False
        elif _pattern_to_regex(pattern).match(path):
            matched = True
    return matched



def _as_list(value: object) -> list[str] | None:
    if value is None:
        return None
    if isinstance(value, list):
        return [str(item) for item in value]
    return [str(value)]


def workflow_runs(
    document: dict[str, object], changed: list[str], base: str
) -> bool:
    """Would this workflow be scheduled by a pull request touching `changed`?"""
    triggers = document.get("on", document.get("true", document.get("True")))
    if not isinstance(triggers, dict) or "pull_request" not in triggers:
        return False
    if not changed:
        return False

    config = triggers["pull_request"]
    if not isinstance(config, dict):
        return True  # `pull_request:` with nothing under it: no filters.

    # `branches` on a pull_request filters the *base* branch, not the head.
    branches = _as_list(config.get("branches"))
    if branches is not None and not path_matches(base, branches):
        return False
    ignore_branches = _as_list(config.get("branches-ignore"))
    if ignore_branches is not None and path_matches(base, ignore_branches):
        return False

    paths = _as_list(config.get("paths"))
    if paths is not None:
        return any(path_matches(p, paths) for p in changed)
    paths_ignore = _as_list(config.get("paths-ignore"))
    if paths_ignore is not None:
        return any(not path_matches(p, paths_ignore) for p in changed)
    return True


def _woodpecker_list(value: object) -> tuple[list[str], list[str]]:
    """A branch or path condition: a string, a list, or include/exclude."""
    if isinstance(value, dict):
        return _as_list(value.get("include")) or [], _as_list(value.get("exclude")) or []
    return _as_list(value) or [], []


def _constraint_runs(constraint: dict[str, object], changed: list[str], base: str) -> bool:
    """Woodpecker's Constraint.match for a pull_request event (its doublestar globs are
    `path_matches`'s, without `!`)."""
    events = _as_list(constraint.get("event"))
    if events is not None and "pull_request" not in events:
        return False
    # A manual run selected by name never comes from a pull request.
    evaluate = constraint.get("evaluate")
    if isinstance(evaluate, str) and "WORKFLOW" in evaluate:
        return False
    include, exclude = _woodpecker_list(constraint.get("branch"))
    if any(path_matches(base, [p]) for p in exclude):
        return False
    if include and not any(path_matches(base, [p]) for p in include):
        return False
    include, exclude = _woodpecker_list(constraint.get("path"))
    # Woodpecker runs a path-gated pipeline on an empty change set (`on_empty` defaults to true).
    if not changed:
        return True
    if exclude and all(any(path_matches(f, [p]) for p in exclude) for f in changed):
        return False
    if include and not any(path_matches(f, include) for f in changed):
        return False
    # Any other `evaluate` reads run-time values: assume it matches, the side that waits.
    return True


def pipeline_runs(document: dict[str, object], changed: list[str], base: str) -> bool:
    """Would this Woodpecker pipeline report on a pull request touching `changed`?"""
    when = document.get("when")
    if when is None:
        return True
    constraints = when if isinstance(when, list) else [when]
    return any(isinstance(c, dict) and _constraint_runs(c, changed, base) for c in constraints)


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("paths", nargs="*", help="changed paths; else stdin")
    parser.add_argument("--workflows", help="directory of GitHub Actions workflow files")
    parser.add_argument("--woodpecker", help="directory of Woodpecker pipeline files")
    parser.add_argument("--base", default="main", help="the PR's base branch")
    parser.add_argument(
        "--best-effort",
        action="store_true",
        help="print only the expected checks that run on a Mac agent; exit 0",
    )
    args = parser.parse_args(argv)
    if args.workflows is None and args.woodpecker is None:
        root = Path(__file__).resolve().parents[2]
        args.workflows = str(root / ".github" / "workflows")
        args.woodpecker = str(root / ".woodpecker")

    changed = args.paths
    if not changed and not sys.stdin.isatty():
        changed = [line.strip() for line in sys.stdin if line.strip()]

    actions = Path(args.workflows) if args.workflows else None
    woodpecker = Path(args.woodpecker) if args.woodpecker else None
    if not any(d is not None and d.is_dir() for d in (actions, woodpecker)):
        print(f"no workflow directory at {actions or woodpecker}", file=sys.stderr)
        return 2

    expected: list[str] = []
    best_effort: list[str] = []
    if actions is not None and actions.is_dir():
        for path in sorted(actions.glob("*.y*ml")):
            try:
                document = load_workflow(path)
            except (OSError, YamlError) as exc:
                print(f"cannot read {path.name}: {exc}", file=sys.stderr)
                return 2
            if workflow_runs(document, changed, args.base):
                name = document.get("name")
                expected.append(str(name) if isinstance(name, str) else path.stem)
    if woodpecker is not None and woodpecker.is_dir():
        for path in sorted(woodpecker.glob("*.y*ml")):
            try:
                document = load_pipeline(path)
            except (OSError, YamlError) as exc:
                print(f"cannot read {path.name}: {exc}", file=sys.stderr)
                return 2
            if pipeline_runs(document, changed, args.base):
                expected.append(f"ci/woodpecker/{path.stem}")
                if runs_on_a_mac(document):
                    best_effort.append(f"ci/woodpecker/{path.stem}")

    if args.best_effort:
        for name in best_effort:
            print(name)
        return 0

    for name in expected:
        print(name)
    return 0 if expected else 1


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
