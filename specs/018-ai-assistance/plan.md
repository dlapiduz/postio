# Implementation Plan: AI assistance

**Branch**: `feature/ai-assistance` | **Date**: 2026-11-22 | **Spec**: [spec.md](spec.md)

**Input**: `specs/018-ai-assistance/spec.md`; issue #7; ADR 0009; spec 007
FR-165 to FR-175 and R16; `origin/main` at `17fff8da`.

This is a **roadmap plan**. It records the research, the slices and the crate
placement. The Phase 1 artifacts and `tasks.md` are written when the
maintainer schedules it. Q1's amendment is constitution 1.5.0 and ADR 0009
is rewritten for Q2 (the maintainer's answers, 2026-11-29). R9 to R11 and
slices M, E1 and F to K, the Mac's own models and the catalog of their uses
(spec D9 to D11), were added on 2026-12-05, when Q4 was answered A; its
amendment is constitution 1.6.0.

## Summary

Five features on the model the person already runs, each extending what
`postio-ai` does today:

1. **thread summary** on `S`, which is the digest summariser applied to one
   thread;
2. **reply suggestion** on `mod+j`, a proposal beside the draft that becomes
   text only on `Tab`;
3. **semantic search**, which re-ranks full-text results with embeddings the
   person's runtime computes. It is a background feature, so it is off until
   switched on;
4. **query suggestion**, the model as a better lowerer into the one query
   language;
5. **ask your mail**, referenced answers built on 1 and 3.

Each feature has its own switch per account and a non-AI path, and none
needs more than a local model. The guarantees are the ones already built:

- no tools;
- fenced input;
- text-only output;
- statements kept only if their quotes are in the mail;
- no send path in the crate's graph;
- egress rows with no content.

**The first slice (A) is the thread summary.** It reuses the digest
summariser's verified-reference machinery, runs only on demand, and needs no
composer work, no new storage beyond a cache, and no background job.

**On a Mac, every feature can also run on the model macOS provides** (spec
D9, R9). That is a second way to reach the same features, never a feature of
its own: the engine asks a `Model`, and the Mac app answers from Apple's
model through the FFI.

**The catalog (spec C1 to C29) is every use of the Mac's models** the
maintainer asked for: reading, sorting, finding, writing and acting, plus
text in images, speech and translation from the operating system's other
models (R10, R11). Each is held to the same rules as the first five, and is
built in slices F to K after them.

## Technical Context

**Language/Version**: Rust (1.100, edition 2024); Swift for the Mac.

**Primary Dependencies**:

- `postio-ai` as built: `Client`, `Schema`, `Summariser`, `resolve`, `fake`,
  `LocalTransport` over `io-http`;
- no new crate for the model;
- the OpenAI-compatible `/v1/chat/completions` with `response_format:
  json_schema`, and `/v1/embeddings` for slice D. Ollama and llama.cpp's
  server (`--embeddings`) serve both. No runtime is named in code;
- on the Mac only (R9, R10), Apple's `FoundationModels`
  (`SystemLanguageModel`), `NaturalLanguage` (`NLContextualEmbedding`,
  `NLLanguageRecognizer`), `Vision`, `Speech` and `Translation`, linked by
  the Mac app and never by a crate.

**Storage**:

- `thread_summaries`, a cache keyed by thread, newest message and model;
- `message_embeddings` (ADR 0009 Q3): message id, model id, and a
  `vector8` column;
- `egress_log` rows, with `subsystem = 'model'` and the feature named.

**Testing**:

- the `fake` model for every case;
- the corpus's `prompt-injection` category (`untrusted-instructions`);
- request-shape tests for D6;
- counting assertions on hybrid search;
- `focus_suite` and the composer suites for frontends;
- storyboards.

**Performance Goals**:

- the UI budget is unaffected: every model call is off the UI path, and
  cancellable;
- local search stays under 100 ms with the semantic merge, gated as counts.

**Constraints**: the constitution's Scope (local only, optional, never
required, no engine), FR-165 to FR-169, ADR 0009 Q1 and Q4, and logs with no
content.

## Constitution Check

| Principle | Status |
|---|---|
| Scope: the five features (1.5.0, Q1 A) | Met: the amendment names them, each with its switch and its path without the model |
| Scope: no embedded engine, local only, optional | Met as designed. Q2 is A (this machine only). Q3 is open: slice D starts on the person's runtime, and an embedded model or a started runtime would need their own amendment |
| Scope: the Mac's models (spec D9, D11) | Met: Q4 A, constitution 1.6.0 ("a model on this machine, the user's or the operating system's"; "No crate links an inference engine"). Postio bundles and starts nothing, and downloads only through macOS's own sheet on the person's gesture (spec FR-058) |
| I. Local-first | No mutation comes from the model. Accepting a suggestion is a composer edit, which is local. Embedding work is background and throttled |
| II. Keyboard is a system | `summarise_thread`, `suggest_reply`, `use_suggestion`, `dismiss_suggestion`, `show_model_input` and `ask_mail` are registry commands, each `requires` its switch, so each is absent when it cannot run |
| III. One query language | Semantic search is a retrieval strategy, not an operator. A query suggestion is parsed by the one parser and shown as chips |
| IV. Test-first | Every slice starts from red cases on the fake model and the injection fixture |
| V. Performance | Model calls are off the UI path. Semantic search is gated by counts. The embedding scan runs in the engine (R3), not in Postio's memory |
| VI. Privacy | D6's input table, D7's logging, "Show what was sent", per-account switches, and deletion with the switch |
| VII. Boundaries | `postio-ai`'s boundary entry is unchanged: no send path, store, toolkit or engine, and no HTTP client but `io-http` |

**Gate result**: passes on every principle.

## Phase 0: Research

### R1. What is built, and what each slice reuses

| Built | Reused by |
|---|---|
| `Client` and `Question`; the 30 s `TIMEOUT`; the 60 s `RETRY_AFTER` back-off when the runtime fails | every slice |
| `Schema`: flat answers checked on the client | every slice |
| `Summariser` and `resolve`: statements with references, kept only if the passage is found byte for byte (`TextIndex::find`) | A (thread summary), E (ask your mail) |
| `NeedsActionModel`: byte-exact spans | A ("Asked of you") |
| `fake`: a scripted model for tests | every slice |
| `[focus.model]` with per-feature switches | every slice gains a switch; FR-005 adds per-account overrides |
| `postio_body`'s quote folding and signature detection | the "own text" D6 sends |
| `postio_search::natural` | C falls back to it |

### R2. Thread summary (slice A)

- **Input** (D6): for each message in the thread, oldest first, its own text
  with quotes and signature removed, its sender's display name and its date.
  The budget is `SOURCE_CHARS` per message, newest messages first, until the
  context budget is reached. The footer says how many were used.
- **Schema**: rows of `{kind: decided|open|asked_of_you|context, statement,
  message, passage}`. `asked_of_you` must also pass the needs-action rule:
  addressed to the person, and a byte-exact span of the newest message's own
  text.
- **Where it shows**: at the top of the open message's column, as the digest
  summary is drawn (screen 22's language). References open the passage
  (FR-173's behaviour), and `Esc` returns to the summary.
- **Cache**: `thread_summaries` (thread id, newest message id, model id,
  statements). A new message makes it stale, and `S` writes a new one. It is
  deleted with the switch.

### R3. Semantic search (slice D)

- **Embeddings** come from the person's runtime (`/v1/embeddings`), from the
  subject plus own text, truncated to the model's input size. The vector's
  dimension is whatever the model returns. It is stored as Turso's `vector8`
  (an int8 vector type, present in the engine's `core/vector`), with the
  model id.
- **The `Embedder` seam** (Q3, open) takes text and returns a vector and a
  model id, and says nothing of where the vector came from. The person's
  runtime is its first implementation; an embedded model or a runtime
  Postio starts would be others behind the same seam, so choosing one
  changes neither the store, the merge nor backfill.
- **The scan** is brute force first (ADR 0009 Q3). `ORDER BY
  vector_distance_cos(embedding, ?) LIMIT k` runs inside the engine, which
  streams pages, so Postio never holds a mailbox's vectors (constitution V).
  The engine's only vector index method is a toy sparse IVF, so an ANN index
  is not assumed. If the nightly bench misses budget at 100,000 messages, an
  index becomes its own issue with the number attached.
- **The merge** happens in `postio-index`: full-text candidates ∪ vector
  top-K, re-ranked by a fixed rule (reciprocal rank fusion). Every full-text
  hit is kept (FR-022). The query's predicates apply to both sides, so
  `from:ada lease` stays a `from:ada` search.
- **Backfill** runs as a host job behind body backfill, throttled like it
  (paused on metered and active use). It runs only for accounts whose switch
  is on, and shows progress in Settings.
- **Spike S1**: the scan's statements and wall time at 100,000 and 250,000
  messages with 768-dimension `vector8`. It also checks whether
  `vector_distance_cos` over `vector8` is exact enough for ranking.
  **Verdict (release build, 768-dimension `vector8`, top 20):** ranking is
  exact enough (top-10 matched exact f64 cosine, 200 of 200). The scan is about
  180 ms at 100,000 messages and 1.0 to 1.5 s at 250,000, so it misses the
  100 ms search budget from 100,000 up. Brute force therefore runs only while
  an account's embedded count is at or under 50,000 (about 90 ms by the
  100,000 figure); above it the search stays full text, and an index becomes
  its own issue carrying these numbers (spec 021).
  **Until the index** (the maintainer, 2026-12-06, option B): meaning runs up
  to 250,000 embedded messages in two steps. The full-text results answer
  first, within the 100 ms budget; the scan runs off the UI path and its
  results join the list when it answers, keeping the person's row and
  every full-text hit. Typing never waits on the scan.

### R4. Reply suggestion (slice B)

- **Input** (D6): the thread's own text, the draft so far, and the
  identity's display name. Nothing else.
- **Output**: paragraphs of plain text. They become `Block::Paragraph` of
  `Inline::Text` on `Tab` (ADR 0004). No link, image, quote or recipient can
  be expressed.
- **Surface**: a suggestion block in the composer, outside the document,
  which the composers draw and do not save. That depends on the composer
  surface. `specs/015-native-composer` (ADR 0039) is the planned home, and
  this slice is placed after it. If 015 is late, the WebKit composer shows
  the block as a separate widget above the editor, and the block is still
  never in the document.
- **Undo**: `Tab` inserts in one undo step.

### R5. Query suggestion (slice C)

- **Input**: the person's words; the operator list with one example each;
  the folder, label and saved-search names. No message content (D6).
- **Output**: `{query: string}`. It is parsed by `postio_search::parse`, and
  must round-trip with no free-text-only fallback for operators it names.
  Then it is shown as chips labelled "Suggested".
- **When**: only after the rule-based lowering leaves free words it could not
  place, debounced. It never blocks the bar, and results from the rule-based
  chips show at once.

### R6. Ask your mail (slice E)

- **Retrieval**: the hybrid search of R3 for the question, top-K threads.
  Without embeddings it uses full-text only, and says so in the footer.
- **Answer**: the R2 schema without `asked_of_you`, verified per statement.
  With nothing verified, the search results stand (FR-025).
- **Injection**: a retrieved message is third-party text, as in every
  feature. D4 means an answer can only repeat what a message says, attributed
  to that message. "Click here to verify" becomes a statement *quoting a
  sender*, not an instruction from Postio.

### R7. Pimalaya first

The model interface is OpenAI-compatible HTTP, already spoken through
Pimalaya's `io-http`. Pimalaya has no inference or embedding crates. Its
`assistant` repository is a development runner, and not a library for this.
Nothing else to survey.

### R8. The amendment text (for Q1)

Q1 A would replace the Scope's last AI line with: "Focus may also use that
model to summarise a thread, suggest a reply, rank search results by
meaning, suggest a query, and answer a question with references to the mail
(specs/018-ai-assistance), each with its own switch and a path that works
without it." That is a MINOR bump: it expands a section and narrows nothing.
Q1 B would state the rule instead: "any feature that uses that model has its
own switch, a path that works without it, no send path, and shows nothing
about mail it cannot point to in the mail."

### R9. The Mac's model (slice M, spec D9)

**The seam in the engine.**

- `postio-ai` gains a `Model` trait: `ask(&Question)` returning the checked
  answer or an `AiError`, the model's name, and its context size in tokens.
  `Client` is its first implementation. The features take `Arc<dyn Model>`
  where they take `Arc<Client>` today, so every feature, built or planned,
  works on either.
- The egress row is written around the trait, so both kinds of model log
  alike, with the target `system` for the Mac's.
- `AiError` gains `Declined`: the model would not answer this question. Unlike
  `Down`, it starts no back-off (spec FR-056).
- R3's `Embedder` seam is the embedding counterpart.
- `ModelEndpoint` gains a third reach, `system`, which needs no `model` name:
  the app reports it.

**Across the FFI.**

- `postio-ffi` exports two foreign traits (`#[uniffi::export(with_foreign)]`,
  UniFFI 0.32), which the Mac app implements and hands to the engine at
  start:
  - `SystemModel`: an async `ask` (instructions, data, the schema's JSON),
    returning the answer's JSON or an error; `availability`; `context_size`;
    `name`;
  - `SystemEmbedder`.
- When `[focus.model]` names `system`, the host builds a `Model` from them.
  Without them (the GTK app, the terminal, Linux), `system` is unusable (spec
  FR-051).
- These are `postio-ffi`'s first foreign traits. That follows Ghostty's
  apprt, where the core reaches a platform service through callbacks the app
  registers at start.
- The engine names no Apple API. `system` is the word in Rust, and Apple's
  names live in `macos/` only (providers are data, not code).
- **Rejected: a loopback server in the Mac app** speaking the
  OpenAI-compatible API, so that `postio-ai` would not change. It would put a
  model server on the Mac that any process could reach, run by an app that is
  not the person's runtime.
- **Rejected: Rust calling `NaturalLanguage` directly**, which has an
  Objective-C API. Both models sit behind one Swift adapter, and no crate
  links an Apple framework.

**The Swift adapter**, in PostioKit: neither framework needs AppKit.

- Each question gets a new `LanguageModelSession(model:
  SystemLanguageModel.default, tools: [], instructions:)`. With no transcript
  carried over, one message's text never reaches another question's answer.
- Postio's instructions go in `instructions`, which the model ranks above
  the prompt. The fenced mail text is the prompt.
- The flat JSON schema becomes a `DynamicGenerationSchema`, so the model
  keeps to it as it writes (guided generation). The answer returns as
  `GeneratedContent`'s JSON, and `Schema::check` still runs in Rust (spec
  FR-054).
- **Availability**: `.unavailable(.appleIntelligenceNotEnabled)`,
  `.unavailable(.modelNotReady)` and `.unavailable(.deviceNotEligible)` map
  to spec US6's notices. The app's floor is macOS 14 and the framework needs
  macOS 26, so on an older macOS the app provides no adapter (`#available`).
- **Budget**: the request is measured with `tokenCount(for:)` against
  `contextSize` before it is sent, and cut at message boundaries.
- **Errors**:

  | Apple's error | `AiError` |
  |---|---|
  | `guardrailViolation`, `refusal`, `unsupportedLanguageOrLocale` | `Declined` |
  | `exceededContextWindowSize`, despite the budget | `Declined` |
  | `rateLimited`, `concurrentRequests`, `assetsUnavailable` | `Down`, with the usual back-off |
  | `decodingFailure`, `unsupportedGuide` | `Malformed` |

- **Guardrails**: `.default`. Whether summarising mail needs
  `.permissiveContentTransformations` is measured in E1 by counting declines
  over the set, not assumed.
- Questions are asked one at a time, as the host already does.

**Embeddings** (measured 2026-12-06 on macOS 27.2):

- **`NLEmbedding.sentenceEmbedding(for:)`**, for the language
  `NLLanguageRecognizer` finds in the text: 512 numbers, nothing
  downloaded (FR-058). "lease renewal" is nearer "the apartment contract is
  up for renewal in March" (cosine distance 0.95) than "lunch plans" (1.18)
  or a shipping notice (1.22).
- **Not `NLContextualEmbedding`**, mean-pooled, which an earlier note
  preferred: every text came out close to every other (cosine similarity
  0.78 to 0.96), and "lease renewal" came out nearer "lunch plans" (0.80)
  than the contract (0.78).
- **One model per language.** The model id stored with a vector is
  `macos<major>-sentence-<language>`; vectors are compared only within one
  model id, so a query finds meaning in mail of its own language. Stale
  vectors are judged by the family `macos<major>-sentence-`, so a new macOS
  recomputes everything and other languages are kept; a message in a
  language macOS has no embedding for is skipped, not retried.
- The text is the subject and the start of the own text. 512 dimensions is
  under the 768 that S1 measures, so S1's budget holds.

**The gate.** `check-system-model-stays-local.py` fails the build if
`macos/Sources` names `PrivateCloudComputeLanguageModel` or declares a `Tool`
conformance (spec FR-052, FR-053).

**E1, the evaluation (spec D10).**

- **The set**: labelled made-up messages in the corpus (reserved domains),
  each marked "asks the person something" or not. It includes the probe's
  miss: a colleague's request read as a notification.
- **The run**: a test in the Mac app's suite, skipped unless Apple
  Intelligence is on (a host capability). It sends the feature's own
  questions, built in Rust, through the adapter, and runs the built-in
  detector over the same set. It writes counts with `POSTIO-MEASUREMENT:`.
- **The bar**: at least as many right answers as the built-in detector, and
  no more wrong markers.
- **The record**: a table shipped with the app, per feature and macOS
  version. The host lets a background feature use the Mac's model only with
  a passing row for the running version (spec FR-057), so a newer macOS
  falls back to the non-AI path until E1 is re-run on it.
- **Measured on macOS 27.2 (2026-12-06), the general model**: filing passes
  (25 of 30 right, none wrongly filed; the rules 20). Needs-action fails (25
  right, 5 wrong marks; the detector 29 and 1). Follow-ups fail (18 of 20
  right but 2 wrong marks; the rules 12 and none). Scam warnings fail: the
  model left 9 of 24 unanswered, with permissive guardrails as with the
  default ones.
- **Beyond needs-action**: the same set gains labels for filing (Inbox or
  Filtered, C8), for an unanswered question in sent mail (C9), and for scams
  (C10). Each feature has its own row and its own bar against its own path
  without the model. For C10 the bar is mostly false alarms, since it only
  warns.

### R10. The operating system's other models (spec D11)

- **Three more foreign traits** in `postio-ffi`, each optional and each only
  the capability. With none provided, their features are absent (spec
  FR-061).
  - `TextRecognizer`: an image or a PDF page in, its text out. The Mac uses
    Vision's `RecognizeDocumentsRequest`, or `RecognizeTextRequest` for a
    photo.
  - `Transcriber`: audio in, text with times out. The Mac uses
    `SpeechAnalyzer` with `SpeechTranscriber`.
  - `Translator`: text and a target language in, text out. The Mac uses
    `TranslationSession(installedSource:target:)`, and `LanguageAvailability`
    decides whether "Translate" is offered.
- **Downloads** (spec FR-058). In the background, only what is installed. On
  the person's gesture, macOS's own sheet may offer a download:
  `prepareTranslation` for a language pair, `AssetInventory`'s installation
  request for a speech locale. Postio never starts one otherwise.
- **The attachment indexer** calls `TextRecognizer` when `postio-extract`
  finds an image, or a PDF with no text layer, within the indexer's
  `Limits`. The bytes come from the blob store, as they do for the extract
  helper; nothing is fetched. Recognised and transcribed text is stored as
  attachment text with a `source` (extracted, recognised, transcribed), so
  search, C6 and the switch's deletion each find it in one place (spec
  FR-065).
- **Images for C5** go to the language model through `SystemModel`, which
  takes an optional image (Apple's `Transcript.ImageAttachment`). The schema
  is one `description` field, and the image is an attachment on the Mac,
  never remote content.
- **Language**: `NLLanguageRecognizer` names a text's language for
  embeddings (R9), for offering "Translate" when it differs from the
  person's, and for the transcription locale.

### R11. The catalog (spec C1 to C26)

- **Each feature is shaped like slices A to E**: a question in `postio-ai`
  (a schema, a request builder that takes only its inputs, a verifier), a
  job or command in the host, and a view model in `postio-ui`. The model
  behind it is whichever `[focus.model]` names, so the language-model
  features also run on Linux.
- **Switches** (spec FR-060).
  - On demand, on by default: `catch_up`, `attachment_summary`,
    `describe_image`, `translate`, `rewrite`, `subject`, `rules_from_words`,
    `commands_from_words`, `event_from_prose` and `contact_from_signature`.
  - In the background, off by default: `gist`, `filing`, `follow_ups`,
    `scam_warnings`, `send_checks`, `text_recognition` and `transcription`.
- **C8, filing**: `postio-classify`'s `ModelLayer::filter` is the seam; today
  `NeedsActionModel` asks no filing question. The question runs at filing
  time, so it sees the subject, the sender's name and domain, the automation
  headers and, when already here, the start of the own text. Its answer is
  one `ReasonKind` or "keep". On macOS 27.2 the general model was right on
  25 of the filing set's 30 and filed none wrongly, against 20 for the
  rules alone; `.contentTagging` was right on 21, so the general model is
  used. The person's corrections (spec US8.4) are
  counted from the existing correction rows, by the layer that filed the
  mail.
- **C2, catch me up**: thread summaries (R2) for the threads changed since
  the mark, each cached, then one question that groups their statements.
  Statements keep their references, so D4 holds across both steps.
- **C23 and C24**: the request carries the person's sentence and the format:
  the filter rule vocabulary, or the operator list and command names. The
  answer is read by `postio-config`'s rule loader or `postio_search::parse`
  and the registry. Anything they refuse is discarded.
- **C21, checks before sending**: run on the draft and the message replied
  to, debounced while the person writes. The answer is a list of findings,
  each pointing at a span, and Send never waits for one.
- **C9, C10**: their answers add a row to a thread (a follow-up) or a line to
  a message (a warning). Neither touches the mailbox. Dismissing a warning is
  recorded as a correction, as `R` is.

## Phasing

| Slice | What | Stories, FRs | Depends on |
|---|---|---|---|
| **0. Amendment** (done) | Constitution 1.5.0 for Q1; ADR 0009 rewritten for Q2 and Q3; constitution 1.6.0 and ADR 0009 for Q4 | — | — |
| **A. Thread summary** (first slice) | `summarise_thread`; the R2 schema; the cache; the surface on GTK, terminal and Mac; "Show what was sent"; the per-account switch (FR-005); egress rows naming the feature | US1; FR-001 to FR-010, FR-020, FR-030, FR-040 to FR-043 | 0 |
| **B. Reply suggestion** | `suggest_reply`, `use_suggestion`, `dismiss_suggestion`; the block | US2; FR-021 | A, the composer surface (spec 015) |
| **C. Query suggestion** | R5 in the command bar | US4; FR-024 | A |
| **S1 (spike)** | Embedding scan budget (R3) | — | — |
| **D. Semantic search** | `message_embeddings`; backfill job; hybrid merge; Settings progress; deletion with the switch | US3; FR-022, FR-023 | A, S1 |
| **E. Ask your mail** | `ask_mail`, retrieval plus referenced answer | US5; FR-025 | A, D |
| *If Q3 picks B or C* | An embedded embedder, or Postio starting the runtime, behind the `Embedder` seam | — | the amendment it needs |
| **M. The Mac's model** | The `Model` trait and `Declined`; `endpoint = "system"`; the `SystemModel` foreign trait and the Swift adapter; Settings' choice and US6's notices; the gate. It serves every on-demand feature already built (the digest summary, "Digest mail like this") and each new one as it lands | US6; FR-050 to FR-056, FR-058 | 0. Not slice A: the features already built use it at once |
| **E1. Evaluation** | The labelled set, the measurement, the shipped record; the needs-action markers on the Mac's model where it passes | D10; FR-057 | M |
| **D on the Mac** | `SystemEmbedder` behind the `Embedder` seam | US3 | M, D |
| **F. Filing by the model** | C8: the filing question, the `filing` switch, the person's correction count | US8; FR-063 | M, E1 with filing labels |
| **G. Meaning** | C15 "Earlier about this" over the embeddings; C2 "Catch me up" | US7; FR-062 | D (C15), A (C2) |
| **H. Writing help** | C19 rewrite, C20 subject, C18's short replies, C21 checks before sending | US10; FR-066, FR-067 | B |
| **I. Attachments and media** | `TextRecognizer` in the indexer (C16), C6 attachment summary, `Translator` (C4, C22), `Transcriber` (C17), C5 image descriptions | US9, US12; FR-058, FR-065, FR-070 | M (L features); none for C16 beyond the indexer |
| **J. From your words** | C23 rules and C24 commands; C25 events and C26 contact fields | US11; FR-068, FR-069 | A |
| **K. Watching** | C9 follow-ups, C10 scam warnings, C3 the gist line | FR-064 | E1 with their labels |

## Crate placement

| Crate | What it gains | Boundary it keeps |
|---|---|---|
| `postio-ai` | `ThreadSummariser`, `ReplySuggester`, `QuerySuggester`, `Answerer`, `Embedder`; their schemas; request builders that take only D6's inputs. Slice M: the `Model` trait, `AiError::Declined`, and the evaluation record's lookup | no send path, store, toolkit or inference engine, and `io-http` only (unchanged) |
| `postio-config` | Switches `thread_summary`, `reply_suggestion` and `query_suggestion` (default on), and `semantic_search` (default off); per-account overrides. Slice M: the `system` endpoint | no rusqlite, gtk4 |
| `postio-storage` | `thread_summaries`, `message_embeddings` (`vector8`) | — |
| `postio-index` | The hybrid merge (R3), behind the existing executor | — |
| `postio-search` | No change; that is the point (ADR 0009) | pure leaf |
| `postio-host` / `postio-session` | Jobs (summary on request, embedding backfill, ask). A proposal becomes a command only on the person's gesture. "Show what was sent" held in memory | — |
| `postio-core` | The commands, each with `requires` set to its switch | no GTK |
| `postio-ui` | View models and strings: summary rows, the suggestion block, chips labelled "Suggested", the footers | no GTK, no SQL |
| `postio-widgets`, `postio-gtk`, `postio-tui`, `postio-ffi`, `macos/` | Drawing | as today |
| `postio-ffi` (slices M, I) | The `SystemModel` and `SystemEmbedder` foreign traits, then `TextRecognizer`, `Transcriber` and `Translator`, each set once at engine start | names no Apple API |
| `macos/` (slices M, I) | PostioKit: the adapters and their error maps. PostioAppKit: Settings' choice and the download sheets on gesture. The E1 measurement | PostioKit still imports no AppKit |
| `postio-classify` (slice F) | Nothing new: `ModelLayer::filter` is the seam; `postio-ai` answers it | pure |
| `postio-index` / `postio-session` (slice I) | Attachment text with a `source`; the indexer calls `TextRecognizer` | the indexer never fetches |
| `scripts/checks/check-no-silent-tracking.py` | No change: the model endpoint already carries its `POSTIO-CONSENT:` line | — |
| `scripts/checks/check-system-model-stays-local.py` (slice M) | New: Private Cloud Compute and `Tool` conformances stay out of `macos/Sources` | — |

## Testing (ADR 0049)

- **`postio-ai`**: every schema's acceptance and rejection; reference
  verification; D6's request shape per feature (the request body asserted
  field by field); markup in an answer stays characters.
- **Injection**: `untrusted-instructions` through every feature. Assert zero
  commands, zero extra connections, zero live links, and an unchanged draft
  and recipients.
- **Counting**: the hybrid merge's statements; the summary read; the
  embedding job's statements per message.
- **Frontends**: one case per path: `S` and a reference and `Esc`; `mod+j`
  then `Tab` then `mod+z`; `mod+j` then `Esc`; a suggested chip; "Ask your
  mail". Plus the every-command sweep with no model (SC-001). Storyboards for
  `S` and `mod+j`.
- **No real runtime** in the default suite. A live-runtime smoke test is
  `#[ignore]`.
- **The Mac's model** (slice M):
  - in Rust, a fake `SystemModel` behind the foreign trait: D6's request
    shape and no tools per feature; `Declined` shows its notice and starts no
    back-off; `system` is unusable without the trait (the terminal's case);
  - in Swift, the schema translation and the error map as pure functions,
    with no model;
  - one live smoke test, skipped unless Apple Intelligence is on;
  - the E1 measurement, under the same skip.
- **The catalog** (slices F to K): each feature's request shape and verifier
  in `postio-ai`, on the fake; fakes for `TextRecognizer`, `Transcriber` and
  `Translator` behind their traits; "nothing changes without `Tab` or
  Return" asserted per feature (spec SC-011); guarded mail never reaches the
  filing question (spec SC-010); one frontend case per surface, and a
  storyboard for each new key.

## Risks

| Risk | Effect | Mitigation |
|---|---|---|
| The amendment is not made | Nothing can be built | Slice 0 is first, and R8 drafts the text |
| A local model is slow or weak | Features feel bad, and people blame Postio | On demand, cancellable, and never blocking; the footer names the model; D4's verification drops what is wrong rather than showing it |
| Social engineering through a summary | The model repeats a phishing line | D4: statements quote and attribute the mail; no links; spec 016's warning line still shows on the message |
| Embedding a whole mailbox is slow on a CPU | Semantic search arrives late | Off by default; progress shown; partial coverage still helps, and full text is always there |
| The vector scan misses budget | Search slows | S1 measures before slice D. ANN becomes its own issue, with a number |
| The suggestion block depends on the composer rewrite | Slice B waits | Its fallback is a separate widget above the editor, never inside the document |
| Constitution and ADR 0009 drift | Confusion about remote models | Slice 0 rewrites ADR 0009 to Q2's answer |
| The Mac's model misreads mail, as the probe's one message showed | Wrong needs-action markers | D10: background features wait for E1's record. On-demand ones are bounded by D4 and D5 |
| A macOS update changes the model | Quality and embeddings shift under Postio | The record is per macOS version, so a new one falls back until E1 is re-run. Embeddings carry the revision and are recomputed |
| Apple's guardrails decline ordinary mail | A command fails on some threads | `Declined` is per question, with no back-off. E1 counts declines before any guardrail setting changes |
| The Mac gets features Linux lacks | Two platforms drift | Spec D11: the logic is in the engine, so a Linux source of the capability is one implementation of a trait. Every language and embedding feature runs on the person's runtime everywhere |
| The catalog is too big to finish | Half-built features | Slices F to K are independent and each ends usable. No slice starts before M and E1 |
| Filing by the model hides real mail | A person misses mail, as the 2026-12-05 review of over-filtering showed rules can | Guards and rules first; uncertain stays; the reason names the layer; E1's bar; the person's own corrections stop it (spec US8.4) |
| A macOS integration leaks mail text (C27 to C29) | Text reaches Apple's servers or the system index | Not designed until the maintainer decides each (spec FR-071) |

## Project Structure

### Documentation (this feature)

```text
specs/018-ai-assistance/
├── spec.md
├── plan.md
├── checklists/requirements.md
└── (when scheduled) data-model.md, contracts/, quickstart.md, tasks.md
```

### Source Code (repository root)

```text
crates/postio-ai/src/        # thread.rs, reply.rs, query.rs, answer.rs, embed.rs
crates/postio-config/src/model.rs
crates/postio-storage/src/schema.rs
crates/postio-index/src/     # hybrid merge
crates/postio-host/src/ai/
crates/postio-core/src/registry.rs
crates/postio-ui/src/ai/
crates/postio-widgets/src/, crates/postio-gtk/src/, crates/postio-tui/src/, crates/postio-ffi/src/
crates/postio-ffi/src/system_model.rs             # slices M, I: the foreign traits
crates/postio-ai/src/        # catch_up.rs, filing.rs, rewrite.rs, rules.rs, commands.rs, checks.rs, ...
macos/Sources/PostioKit/SystemModel.swift         # slice M: FoundationModels, NaturalLanguage
macos/Sources/PostioKit/SystemCapabilities.swift  # slice I: Vision, Speech, Translation
scripts/checks/check-system-model-stays-local.py  # slice M
.specify/memory/constitution.md   # slice 0
docs/decisions/0009-ai-subsystem.md   # slice 0
storyboards/ai/
```

**Structure Decision**: no new crate. Every feature is a question in
`postio-ai`, a job in the host, and a view model in `postio-ui`.

## Complexity Tracking

No new crate, no new boundary and no new network path, so there is nothing
to justify. The constitution amendment it needed is 1.5.0 (Q1).

Slice M adds one boundary: `postio-ffi`'s first foreign traits, so the
engine can ask the Mac app; slice I adds three more of the same kind. Apple's language model has only a Swift API, so
the call must start in Swift. R9 rejects the alternative, a model server
the app would run on a loopback port.
