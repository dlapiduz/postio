---
description: "Task list for spec 018, AI assistance"
---

# Tasks: AI assistance

**Input**: `specs/018-ai-assistance/`: [spec.md](spec.md), [plan.md](plan.md)
(research R1 to R11).

**This file is the tracker.** These tasks get no issues (CLAUDE.md,
spec-driven work). Tick a box in the commit that finishes it. The branch
lands in slices with `scripts/issue-land.sh --detach --title 'feat(ai): …'`.

**Scheduled**: slice M, the Mac's model, on 2026-12-05 ("yes, start slice
M"). Every other slice is held until the maintainer schedules it.

## Conventions

- `[P]`: touches different files and depends on no unfinished task.
- **Tests first.** Each task's test is seen red before its code; a test that
  is green on arrival is a guard, and says so.
- **Commits** end with `Refs: specs/018-ai-assistance` and the task ids.
- **Comments** follow CLAUDE.md: a why in at most three lines, no FR, task or
  slice ids. `POSTIO-CONSENT:` lines stay.
- **No test reaches a real model.** The Mac's live check is skipped unless
  Apple Intelligence is on, as a missing host capability.
- **Swift** tasks run on the Mac (`macos/CLAUDE.md`).

---

## Slice M: the Mac's model (US6; FR-050 to FR-058)

- [x] T001 `postio-config`: `endpoint = "system"` names the operating
  system's model, a `ModelSource` beside the runtime's endpoint, and needs no
  `model` name. Validation accepts it (FR-050, FR-051).
- [ ] T002 `postio-ai`: a `Model` trait that `Client` implements, the
  features (`Summariser`, `LikeThis`, `NeedsActionModel`) taking
  `Arc<dyn Model>`, and `AiError::Declined` (R9).
- [ ] T003 `postio-ai`: `System`, a `Model` over the `SystemModel` the app
  provides. The same instructions, fence and schema check as `Client`; a
  decline starts no back-off, an unavailable model does; every call is an
  egress row with the target `system`; a fake for tests (FR-053, FR-054,
  FR-056).
- [ ] T004 `postio-host`: `FocusSetup::with_system_model`. `system` builds a
  `System` only when the app provided one and says it is available;
  otherwise no feature has a model (FR-051, FR-055). Needs-action markers
  keep the built-in detector on the Mac's model until E1's record exists
  (FR-057, SC-009).
- [ ] T005 `postio-ffi`: the `SystemModelFfi` foreign trait, and
  `Session.openAt(storePath:systemModel:)` handing it to Focus (R9).
- [ ] T006 `macos/`: PostioKit's `AppleSystemModel` over FoundationModels: a
  new session per question with no tools, the flat schema as a
  `DynamicGenerationSchema`, availability and the error map; the app passes
  it at start on macOS 26 and later. Pure-function tests, and one live check
  skipped without Apple Intelligence (FR-052 to FR-056).
- [ ] T007 [P] `scripts/checks/check-system-model-stays-local.py`: the build
  fails if `macos/Sources` names Private Cloud Compute or declares a `Tool`
  (FR-052, FR-053).
- [ ] T008 Settings: "This Mac's model (Apple Intelligence)" beside the
  person's own runtime, writing `endpoint = "system"`, with US6's notices
  (FR-050, FR-055).
