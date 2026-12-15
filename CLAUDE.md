# Project instructions for AI agents

Claim an issue, work it test-first in your own worktree, land it, take the
next. Hooks and `scripts/check.sh` enforce most rules and print the remedy;
this file holds what they cannot check. Traps by area: `docs/gotchas.md`.
Largest crates carry their own `crates/<name>/CLAUDE.md` map.

## The loop

```bash
scripts/issue-claim.sh                  # next ready issue -> its own worktree
cd ~/src/postio-worktrees/issue-<n>     # work there, never in ~/src/postio
scripts/verify.sh                       # checks + affected tests
scripts/issue-land.sh --detach          # gates, commit, push, PR, queue
scripts/issue-land.sh --status          # what the landing did
```

`/issue` has claim flags, batches, feature branches and releases.

- **Keep going.** Stop only when nothing is ready, a decision is the
  maintainer's (`needs-maintainer` + comment), or context is nearly gone.
  Commit as you go.
- **Spec-driven work** (`specs/<nnn>-<name>/`) runs on `feature/<name>`: one
  commit per task ending `Refs: specs/<nnn>-<name>` and the task id, landed
  with `issue-land.sh --detach --title '…'`. No issue per task.
- A change too small for an issue: branch `fix/`, `docs/` or `chore/<slug>`.

## Tests

Red, then green. A test never seen red gets a tighter assertion, never a
re-broken fix. An issue is done when its acceptance is covered by tests.

| Tier | Command | When |
|---|---|---|
| fast | `scripts/test-fast.sh` | between edits (`--lib` only) |
| verify | `scripts/verify.sh` | checks + affected suites |
| suite | `cargo nextest run -p <crate> --test <suite> [case]` | targeted suite |
| main | full suite and frontends | after merge, unattended |

- **Each layer asserts its own question (ADR 0049).** Test each behaviour once
  at the lowest layer that can see it (a rule crate or `postio-focus`); each
  frontend has one case per reachable surface plus a key-binding table check.
  Prefer compact table-driven unit tests over multi-layer integration copies.
  Put logic in `postio-core`, `postio-ui` or `postio-body`.
- **No network, no clock.** Fake clocks (`start_paused = true`); slow cases
  go to nightly with `POSTIO-MEASUREMENT:`. `#[ignore]` means host-capability
  missing only.
- **Storyboards** (`storyboards/`) are opt-in for major new user flows, not
  required for ordinary keyboard or behaviour changes.
- Display tests live in `tests/`; protocol code tests against `MailBackend`
  mock and `.eml` fixtures (`/add-fixture`).
- Logs: `POSTIO_LOG` (`EnvFilter`), never `RUST_LOG`.

**Landing costs at most five minutes.** `issue-land.sh` runs cheap gates,
pushes and queues the PR; `batch-land.sh` lands the queue together. Report
the PR number; never wait on CI. Fix red PR checks with
`issue-claim.sh --resume <n>`; on red `main`, land only the fix
(`--fixes-nightly`).

## What the code must do

Full principles live in `.specify/memory/constitution.md`; every diff obeys:

- **Instant:** startup < 500 ms, interaction < 16 ms, local search < 100 ms,
  transitions ≤ 100 ms. Never load a whole mailbox.
- **Local-first:** store write, enqueue, emit, repaint. UI never awaits the
  network.
- **Architecture:** providers are data (preset table); no backwards
  compatibility (write the clean version and append a migration without
  snapshotting intermediate dev schemas); Pimalaya first for protocol code;
  crate boundaries in `docs/ARCHITECTURE.md`.
- **Keep it small:** prefer deleting, parameterizing, or macro-generating
  boilerplate over adding new files, crates, 1:1 mirror types, or
  `scripts/checks/` scripts. Redundant tests may be deleted directly.
- **Privacy:** nothing leaves the machine unasked; credentials only in the
  keyring; logs carry ids, counts and outcomes, never content; public repo
  uses reserved domains (`ada@example.com`) and no real names.

## Comments

1. State a why the code cannot show (constraint, ordering, race, safety,
   privacy, workaround, or prevented bug): ≤ 3 lines, on the line it protects.
2. Never restate a name, signature or code; rename instead.
3. No docs on private items/fields/variants; public docs only for caller
   contracts (units, errors, panics, ordering, `None`).
4. No history, narrative or FR/task ids; bare reference after a why only:
   `(ADR 0049)`, `(#751)`.
5. Module `//!` ≤ 3 lines; test files get none. Keep `POSTIO-*` markers. No
   dividers or commented-out code.
6. Prefer a type, test name or assert message over a comment.

## Commits and git

- Body says **why**; format/trailers in `.gitmessage` (enforced by hook).
  PRs merge squashed; PR title is the subject.
- Fetch before reasoning about the tree; never force-push. On a conflicted
  PR, merge `origin/main` and push. Ask before pushing `main`, adding remotes
  or rewriting shared history.

## One machine, many sessions

Work only in your own worktree. Never pass `-j` (machine-wide jobserver).
Cargo runs through mbx (`mbx doctor`); never copy a `target/`. Never put a
worktree path where rustc sees it. Mac loops: `macos/CLAUDE.md`.

## Say it where it persists

| What | Where |
|---|---|
| Why the change is shaped this way | commit body |
| What you found along the way | issue comment |
| Related / tangential work | fix now in own commit / `scripts/issue-file.sh` |
| Agent vs maintainer design call | `needs-architecture` / `needs-maintainer` |
| Area trap / standing rule | `docs/gotchas/<area>.md` / `docs/decisions/` |

## Sources of truth

Skills: `/issue`, `/steward`, `/lanes`, `/preflight`, `/add-fixture`,
`/ux-architect`, `/gtk-design`, `/ux-review`, `/speckit-*`. Product:
`docs/PRODUCT.md` ("Flagged", never "Starred"). Keys: `docs/keybindings.md`
(generated). Decisions: `docs/decisions/`, then `specs/`. Visual truth: spec
007 `screens.md`. v1: Linux, IMAP/SMTP + OAuth, one preset table, AI only
from a model run on this machine. Release PR: `scripts/release-prepare.sh X.Y.Z`.
