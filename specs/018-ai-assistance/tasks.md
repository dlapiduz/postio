---
description: "Task list for spec 018, AI assistance"
---

# Tasks: AI assistance

**Input**: `specs/018-ai-assistance/`: [spec.md](spec.md), [plan.md](plan.md)
(research R1 to R11).

**This file is the tracker.** These tasks get no issues (CLAUDE.md,
spec-driven work). Tick a box in the commit that finishes it. The branch
lands in slices with `scripts/issue-land.sh --detach --title 'feat(ai): …'`.

**Scheduled**: slice M on 2026-12-05 ("yes, start slice M"). Every other
slice on 2026-12-06: "build it until the use cases are all supported using
the local model and then we can build 0.9". C27 to C29 stay held for the
maintainer's decision (FR-071).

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
- [x] T002 `postio-ai`: a `Model` trait that `Client` implements, the
  features (`Summariser`, `LikeThis`, `NeedsActionModel`) taking
  `Arc<dyn Model>`, and `AiError::Declined` (R9).
- [x] T003 `postio-ai`: `System`, a `Model` over the `SystemModel` the app
  provides. The same instructions, fence and schema check as `Client`; a
  decline starts no back-off, an unavailable model does; every call is an
  egress row with the target `system`; a fake for tests (FR-053, FR-054,
  FR-056).
- [x] T004 `postio-host`: `FocusSetup::with_system_model`. `system` builds a
  `System` only when the app provided one and says it is available;
  otherwise no feature has a model (FR-051, FR-055). Needs-action markers
  keep the built-in detector on the Mac's model until E1's record exists
  (FR-057, SC-009).
- [x] T005 `postio-ffi`: the `SystemModelFfi` foreign trait, and
  `Session.openAt(storePath:systemModel:)` handing it to Focus (R9).
- [x] T006 `macos/`: PostioKit's `AppleSystemModel` over FoundationModels: a
  new session per question with no tools, the flat schema as a
  `DynamicGenerationSchema`, availability and the error map; the app passes
  it at start on macOS 26 and later. Pure-function tests, and one live check
  skipped without Apple Intelligence (FR-052 to FR-056).
- [x] T007 [P] `scripts/checks/check-system-model-stays-local.py`: the build
  fails if `macos/Sources` names Private Cloud Compute or declares a `Tool`
  (FR-052, FR-053).
- [x] T008 Settings: "This Mac's model (Apple Intelligence)" beside the
  person's own runtime, writing `endpoint = "system"`, with US6's notices
  (FR-050, FR-055).

## E1: the evaluation (D10; FR-057)

- [x] T009 [P] The labelled set for needs-action: made-up messages, each
  marked "asks the reader something" or not, with the probe's miss
  (`postio-ai/data/needs-action-set.json`). The labels for filing, sent mail
  and scams come with their slices (T028, T047, T048).
- [x] T010 The measurement: a Mac test skipped without Apple Intelligence,
  running each feature's own questions through the adapter and the non-AI
  path over the set, writing counts with `POSTIO-MEASUREMENT:`.
- [x] T011 The record: a table shipped with the app, per feature and macOS
  version; the host's lookup, so a background feature uses the Mac's model
  only with a passing row.

## Slice A: thread summary (US1; FR-020)

- [x] T012 `postio-ai`: `ThreadSummariser` and R2's schema, on the
  summariser's verified references, with "Asked of you" as byte-exact spans.
- [x] T013 `postio-storage`: `thread_summaries`, by thread, newest message
  and model, deleted with its switch.
- [x] T014 `postio-config`: `thread_summary` (on); per-account overrides
  (FR-005).
- [x] T015 `postio-core`, `postio-focus`: `summarise_thread` (`S`) and
  `show_model_input`, each `requires` its switch; storyboards seen red.
- [x] T016 `postio-ui`: summary rows, references, footers, notices.
- [x] T017 GTK, Mac and terminal: the summary over the thread; a reference
  opens its passage; `Esc` returns.

## Slice C: query suggestion (US4; FR-024)

- [x] T018 `postio-ai`: `QuerySuggester` (R5), parsed by the one parser.
- [x] T019 The command bar: chips labelled "Suggested", after the rule-based
  lowering leaves free words, debounced.

## S1 and slice D: semantic search (US3; FR-022, FR-023)

- [x] T020 S1 spike: the `vector8` scan at 100,000 and 250,000 messages at
  768 dimensions; verdict appended to R3.
- [x] T021 `postio-ai`: the `Embedder` seam; the runtime's `/v1/embeddings`.
- [x] T022 `postio-storage`: `message_embeddings` (`vector8`, model id).
- [x] T023 Host: the embedding backfill job, throttled like body backfill,
  with progress in Settings; deletion with the switch or a new model.
- [x] T024 `postio-index`: the hybrid merge (reciprocal rank fusion),
  keeping every full-text hit, under the counted budget.
- [x] T025 The Mac's embeddings. `PostioKit.SystemEmbedding` over
  `NLEmbedding.sentenceEmbedding` (R3/R9's measurement), model id per
  release and language (`macos27-sentence-en`); `SystemEmbedder` behind the `Embedder` seam and
  `SystemEmbedderFfi`, handed through `Session.openAt` and `FocusSetup` when
  `[focus.model]` names `system`. Stale vectors are judged by the family
  (`macos<major>-sentence-`); a message the system has no model for is
  skipped, not asked again; the merge compares a query only with vectors of
  its own model id.

- [x] T051 Meaning past 50,000 messages, until spec 021's index: the scan
  cap rises to 250,000; full-text results are drawn at once within the
  budget, and the meaning results join the same list when the scan
  answers, off the UI path, with the cursor's row kept and a late answer
  for an older query dropped. Counted reads on both steps. On the Mac the
  page drawn after the last answer carries the ring's new row, which its
  table takes; a controller test holds that.

## Slice E: ask your mail (US5; FR-025)

- [x] T026 `postio-ai`: `Answerer` over hybrid retrieval, R2's schema
  without `asked_of_you`, verified per statement.
- [x] T027 The command bar's "Ask your mail" row for a sentence ending in
  `?`; the answer and its fallback to search results.

## Slice F: filing by the model (US8; C8; FR-063)

- [x] T028 `postio-ai`: the filing question behind `ModelLayer::filter`; a
  filing set (Inbox or Filtered) for E1, measured against the rules, and
  `.contentTagging` against `.general`.
- [x] T029 Filing by the model. Done: the `filing` switch (off); arrivals
  the rules leave queued for the model; a background pass asking only about
  what every guard and rule leaves open, outside the write gate; the reason
  naming the layer; E1's record gating the Mac's model; the person's
  corrections stopping it over 30 days (US8.4); the queue emptied when the
  switch goes off; Settings saying why it stopped, and turning the switch off
  and on starting it again (corrections count only since it last came on),
  in GTK, the terminal and the Mac's Model pane.

## Slice G: meaning (US7; C2, C15)

- [x] T030 "Earlier about this": nearest threads under the open message.
- [x] T031 "Catch me up": the brief over threads changed since the mark,
  each line referenced, and the catch-up mark.

## Slice B: reply suggestion (US2; FR-021; waits on spec 015)

- [x] T032 `postio-ai`: `ReplySuggester` (R4).
- [ ] T033 The composer's suggestion block, `mod+j`, `Tab`, `Esc`, one undo
  step, never saved or synced before `Tab`. Done: the controller, the host,
  the Mac, and GTK's block. Left, both Linux: a GTK display test of the block
  (only the subject's has one), and the terminal's block, which
  `driver-parity-baseline.txt` still lists as owed.

## Slice H: writing help (US10; C18 to C21)

- [ ] T034 Rewrite a draft or a selection (shorter, friendlier, more formal,
  spelling and grammar), beside the draft until `Tab`. Done and left as
  T033: it is the same block.
- [ ] T035 Short replies for a message that asks one simple thing. Done and
  left as T033: the answers are the block's choices.
- [x] T036 A subject from the body.
- [x] T037 Checks before sending (a missing attachment, an unanswered
  question), debounced, never delaying Send (FR-067).

## Slice I: attachments and media (US9, US12; C4 to C6, C16, C17, C22)

- [x] T038 Text in images and scans: `PostioKit.SystemReading` over Vision,
  conforming to `SystemReaderFfi` as `AppleSystemReader`; the
  `SystemReader` seam, the indexer, the `text_recognition` switch and
  source-marked text (FR-065).
- [x] T039 "What's in this attachment": a summary with page references.
  Done: `AttachmentSummariser` (D4), the request, its switch, `W` in the
  terminal's attachment menu, a button in GTK's chooser, and a section in the
  Mac's attachment menu with the statements in a sheet.
- [x] T040 Translation. Done: the Mac's half, `PostioKit.SystemTranslation`
  (a text's language by NaturalLanguage; translation over installed pairs
  only, never a download), conforming to `TranslatorFfi` as
  `AppleTranslator`; `Translator`, `Session.can_translate` and
  `translate_message`. Done: the `translate_message` command (`t`, offered
  where the session reports a translator), the controller asking for it with
  Esc back, and `UiEvent::FocusTranslation`. Done: a reply in the thread's
  language (`translate_reply`, Ctrl+Shift+L in GTK's composer, waiting in the
  suggestion block until Tab). Done: the Mac's drawing
  (`focus_translated_document`, marked "Translated on this Mac", Translate
  relabelled Original), `set_translation_language` with the person's first
  language, and macOS's download sheet only on the answer to the person's
  Translate (FR-058), and the reply's translation in the Mac composer's
  suggestion block (`focus_translate_reply`, Cmd+Shift+L).
- [x] T041 `Transcriber` over Speech: voice messages and audio attachments.
  Done: the Rust half, audio read through the `SystemReader` seam as
  `Transcript` units behind `[focus.model] transcription`; the Mac's reader
  hearing audio by `SpeechTranscriber`, only in a language whose model is
  installed, never a download.
- [x] T042 Image descriptions through the Mac's model, attachments only
  (FR-070). Done: the shared part (`Question` carries an image, `Client` sends it
  to a runtime that takes images, `SystemModelFfi.ask_with_image`, `describe_image`,
  its switch, plain text in GTK and the terminal; the Mac's model takes the
  image on macOS 27; the Mac's Describe section in its attachment menu, and
  with VoiceOver on a shown message's pictures described unasked and read as
  their chips' values).

## Slice J: from your words (US11; C23 to C26)

- [x] T043 Filter rules from a sentence, read by the one rule loader, saved
  on Return (FR-068).
- [x] T044 Commands from a sentence: a query and a command, shown, run on
  Return with their usual undo. On the Mac the row rides the dropdown the
  bar already draws (the verb strong, the query beside it, "do it" in the
  footer) and Return posts through the shared request path; an FFI test and
  a PostioKit test hold that, with no Mac code of its own.
- [x] T045 An event from prose on the message (spec 017), saved on Return.
- [x] T046 Contact details from a signature, saved on Return (spec 011).

## Slice K: watching (C3, C9, C10)

- [x] T047 Follow-ups: a question sent with no answer comes back; behind
  E1, with a set of sent messages labelled for an unanswered question.
  Done: the `follow_ups` switch (off); `postio_ai::FollowUps` (the sent
  text's asking sentence, byte-exact) and the three days a question waits;
  the labelled set, its measurement beside needs-action, and the host using
  the Mac's model for it only with a passing record; the background scan of
  sent mail (once each, off by default), which sets the "No reply since"
  reminder three days after a question was sent unless someone has answered.
  The Mac's measurement on macOS 27.2 fails (18 right and 2 wrong against the
  rules' 12 and 0), so no row is recorded and the host keeps the Mac's model
  off for it; a runtime the person runs is theirs.
- [x] T048 Scam warnings, warn only, never "safe"; behind E1, with a set
  labelled for scams and judged mostly on false alarms.
  Done: the `scam_warnings` switch (off); `postio_ai::ScamWarnings` (the
  sentence that asks, byte-exact; no way to say "safe"); the labelled set,
  its measurement, and the host using the Mac's model for it only with a
  passing record; the background scan asking it only of inbox mail from
  an address the person never wrote to, keeping the sentence that asks, and
  `dismiss_warning`. The Mac's measurement on macOS 27.2 fails (9 of 24
  scams left unanswered), so no row is recorded and the host keeps the Mac's
  model off for it; a runtime the person runs is theirs; the line on the
  message in each app, and on the Mac the controller answering
  `dismiss_warning` (`Intent::WarningDismissed`).
- [x] T049 The gist line under a long message's subject (background, off).
  Done: the `gist` switch (off); `postio_ai::Gists` (a line of at most 140
  characters for a message over 600, kept only with its passage found
  byte for byte, D4); the host serves it on the Mac's model with no record,
  since it writes rather than marks; the background scan keeping the line
  for inbox mail over 600 characters; the row's snippet reads it in each
  app, through the one row query.

## Slice L: reaching Postio from macOS (C27; FR-071)

- [x] T050 Mac: Writing Tools in the composer. The native composer's text
  view offers macOS's Writing Tools in full; the reader's never does
  (`writingToolsBehavior` none there). A test of each view's setting.
