# Feature Specification: AI assistance with the model you run

**Feature Branch**: `feature/ai-assistance`

**Created**: 2026-11-22

**Status**: Roadmap. Not scheduled. The maintainer answered the questions
under "Clarifications" on 2026-11-29, and Q1's amendment is constitution
1.5.0. No `tasks.md` until the maintainer schedules it. The Mac's own models
(D9 to D11, US6 to US12, the catalog, FR-050 to FR-071) were added on
2026-12-05, when the maintainer answered Q4; its amendment is constitution
1.6.0.

**Input**: The maintainer, 2026-11-22: "I want to create roadmap specs/docs
for: … Continue the AI integration". This spec also takes in issue #7, "AI
subsystem: summarize, draft reply, semantic search". On 2026-12-05 the
maintainer asked what Postio could do with the models on their Mac, "the mac
local models not ollama or lm studio", and then for that design here. On
answering Q4 they asked for every use: "go all in into the apple model, allow
all models and figure out all the ways we could use it in postio, summarizing
threads, finding meaning, search, everything you can think of". The catalog
is that answer.

## Context

"Continue" starts from what is built. Postio has one AI client, and it is
narrow on purpose:

| What exists on `main` | Where |
|---|---|
| **`postio-ai`**, a client for a model the person runs on this computer. It speaks the OpenAI-compatible chat completions that Ollama and llama.cpp's server serve, over `io-http` with no TLS, to a `ModelEndpoint` that can only be built from a loopback address or a local socket | ADR 0009 "What is built"; spec 007 R16 |
| **`[focus.model]`** in `config.toml`: endpoint, model, and one switch per feature. With no section, no client exists and nothing connects | `postio-config/src/model.rs`; spec 007 FR-165 to FR-169 |
| **Three features**, each with a fixed, flat answer schema checked on the client. The digest summary keeps a statement only if its quoted passage is found byte for byte in the message | FR-170 to FR-175 |
| A **non-AI path for every feature**: the built-in needs-action detector, digests opening on their plain list, and "Digest mail like this" absent | FR-105, FR-167, FR-175 |
| **The egress log** records every model call (`subsystem = 'model'`): ids, counts and outcomes only | ADR 0009 Q6 |
| **Rule-based natural-language search**: `postio_search::natural` lowers "the invoice Ada sent last month" into the one query language, as chips | spec 010 FR-062, R5 |
| **`postio-mcp`**, for external agents: reads and drafts, never sends | ADR 0010 |

### The rules every feature here obeys

The constitution's Scope, as amended to 1.3.0, says:

- Postio **embeds, bundles, downloads and starts no model and no inference
  engine**;
- a model the person runs on this machine is **optional, off until named,
  reached only on this machine, and never required**;
- **other AI features stay deferred to epic E12**.

This spec is E12's work. Building any of it needs Q1's amendment to that last
line. Nothing here needs more than a local model the person runs. Where a
capability would need more (a remote model, an embedded engine, Postio
starting a runtime), the spec does not assume it: Q2 and Q3 put it to the
maintainer. Q4 allowed the models the operating system provides (D9), and
constitution 1.6.0 reads: "It may use a model on this machine, the user's or
the operating system's, named in `config.toml`".

`PRODUCT.md` §12 and ADR 0009 add two more constraints:

- **AI never silently modifies or sends mail.** Every externally visible
  action needs the person's own gesture in Postio's UI;
- **mail is attacker-controlled text.** Prompt injection is the dominant
  design constraint, and is answered structurally:
  - no tools in any request;
  - message text fenced as data;
  - output shown as text, never markup;
  - a proposal shown before it is anything.

### What this spec supersedes

- **Issue #7** is folded in. Its three capabilities (summarise, draft reply,
  semantic search) are US1, US2 and US3. Its acceptance criteria map as
  follows:
  - "provider choice and data-sharing controls are explicit and enforced"
    is FR-002 to FR-005;
  - "every externally visible action requires confirmation" is FR-006;
  - "works with a local model" is the premise of the whole spec.

  Its "cloud and local" provider trait is Q2, not assumed. The issue stays
  open until this spec lands, and then closes.
- **ADR 0009**'s design for summarise, draft and semantic search is kept and
  cited. Its **remote provider with consent** contradicts the constitution's
  "reached only on this machine", and the constitution wins. ADR 0009 is
  rewritten in place to match Q2's answer, in the slice that settles it.

## Decisions this spec takes

These are design calls an agent can make. Each is reviewable.

**D1. One model section, one switch per feature, and background work is off
until switched on.** `[focus.model]` stays the one home (one fact, one home).
Each new feature gets its own switch:

- **On-demand features** run only when the person invokes them. They default
  to on once the section exists: summarise a thread, suggest a reply, ask
  for a query.
- **Background features** read mail the person did not point at. They
  default to **off** even when the section exists: computing embeddings for
  semantic search.

An upgrade never starts a background feature the person has not turned on.

**D2. Every feature degrades to a path that already exists, and its command
is absent when it cannot run.**

| Feature | With the model | Without it, or when it is not running |
|---|---|---|
| Summarise thread (US1) | A summary with references | The command is absent. The thread reads as today, with the built-in detector's markers |
| Suggest a reply (US2) | A suggestion in the composer | The command is absent. Reply opens empty, as today |
| Semantic search (US3) | Full-text results re-ranked with meaning | Full-text results only, the same query, the same chips |
| Ask for a query (US4) | The model proposes a query in the one language, shown as chips | `postio_search::natural`'s rules, as today |
| Ask your mail (US5) | An answer whose every statement cites a message | The command is absent. Search answers the question |

"Absent" means absent from every surface (ADR 0009 Q2; constitution II: a
command that cannot run is not offered). A model that is configured but not
running, or too slow, is treated the same, and nothing waits on it
(FR-167).

**D3. The model's text is never mail until the person makes it so.**

- A summary is shown, never stored in a message.
- A suggested reply is drawn **beside** the draft as a suggestion block:
  "Suggestion from <model> · `Tab` use · `Esc` dismiss". It becomes draft text
  only on `Tab`. Before that it is not autosaved, not synced to the server's
  Drafts, and not sent.
- After `Tab` the text is the person's draft, and Send (`mod+Return`) is the
  only way it leaves (ADR 0009 Q4).

**D4. Every statement the model makes about mail must point into the
mail.** The digest summariser's rule (FR-173) applies to every feature that
writes about mail:

- each statement carries a reference to a message and a passage;
- a statement whose passage is not found byte for byte in that message's own
  text is dropped;
- "Asked of you" items are byte-exact spans, as needs-action markers are
  (FR-104).

A summary can be incomplete. It cannot invent a quote.

**D5. A proposed query is shown, never run blind.** The model's answer to
"ask for a query" is a string that `postio-search` parses. It appears as
chips in the command bar, exactly as the rule-based lowering does, and runs
as the person sees it (constitution III). An answer that does not parse is
discarded, and the rule-based lowering stands.

**D6. What is sent to the model is the least the feature needs, and the
person can see it.**

| Feature | Sent to the local model | Never sent |
|---|---|---|
| Summarise thread | Each message's own text: the newest part, with quoted history and signatures removed, up to a budget. Sender display names. Dates | Addresses, headers, attachments, remote content, other threads |
| Suggest a reply | The thread's own text as above. The person's draft so far. Their signature's name | Other threads, contacts, addresses |
| Semantic search | Each message's subject and own text, to compute its embedding. The query text, to embed it | Attachments, headers, addresses |
| Ask for a query | The person's words. The names of folders, labels and saved searches | Any message content |
| Ask your mail | The question, and the own text of the top results (as US1) | Everything else |

"Show what was sent" opens, for the last request of a feature, the exact text
that went to the model. It reads from memory, and is never logged or stored.

**D7. Logs and the egress log carry no content.** `POSTIO_LOG` and the
`egress_log` carry the feature, message ids, counts, byte totals, duration
and outcome. They never carry prompts, answers, subjects, names or
addresses. Embeddings are stored in the encrypted store, and are deleted when
their switch is turned off.

**D8. Keys.**

| Command | Key | Where |
|---|---|---|
| `summarise_thread` | `S` | List, thread, reader |
| `suggest_reply` | `mod+j` | Composer |
| `use_suggestion` | `Tab`, while a suggestion is shown | Composer |
| `dismiss_suggestion` | `Esc`, while a suggestion is shown | Composer |
| `show_model_input` ("Show what was sent") | in the command bar only | wherever a model answer is shown |
| `ask_mail` | the command bar: a sentence ending in `?` offers "Ask your mail" as its last row | Command bar |

There are no `ai:` prefixes in ids. These are built-in commands, each with
`requires` set to its switch (ADR 0009 Q5's provenance is kept in the
command's title and its footer line "Written by <model> on this computer").

**D9. On a Mac, the model can be the one macOS provides.** With Apple
Intelligence on, a Mac has a language model and an embedding model of its
own, and macOS also recognises text in images, transcribes speech and
translates on the Mac (D11). macOS ships them, keeps them current and runs
them; the person turns Apple Intelligence on in System Settings. Postio can ask them with nothing installed, and
installing a runtime is the hardest step of every feature here today.

What a probe on this project's development Mac (macOS 27.2, 2026-12-05)
found:

- **The language model** reads 8,192 tokens at a time, about a long thread.
  It keeps its answer to a schema as it writes it. It can read images (C5),
  and call tools, which Postio never offers it (FR-007). It does no
  step-by-step reasoning.
- **It is fast**: a one-sentence summary of a short message in 0.42 s, a
  two-field classification in 1.7 s.
- **It misread that message**: a colleague asking for slides before Thursday
  was classed as a notification, though it saw that the message asked
  something. One message proves nothing, and it is why D10 exists.
- **The embedding model** gives 512 numbers per text, reads the first 256
  tokens, and was already on the Mac.

How it is chosen and what changes:

- Settings' model section offers **"This Mac's model (Apple Intelligence)"**
  beside the person's own runtime. Choosing it writes `endpoint = "system"`
  to `[focus.model]`.
- **`system` means the model the operating system provides, through the app
  that is running.** The Mac app provides Apple's. The GTK app, the terminal,
  and Linux provide none; for them the section is reported and unused, as an
  endpoint on another computer is.
- **Nothing else changes.** The same switches, the same inputs (D6), the same
  verification (D4), the same logging (D7). The footer reads "Written by
  Apple Intelligence on this computer".
- **Never Apple's servers.** Apple also offers a larger model that runs in its
  Private Cloud Compute. The text then leaves the Mac, which Q2 A forbids, so
  Postio never asks it (FR-052).

**D10. An evaluation, not a guess, decides which features the Mac's model
serves.**

- **On-demand features that write about mail** (US1, US2, US4, US5) are
  bounded by structure: D4 drops a statement whose quote is not in the mail,
  and D5 discards a query that does not parse. They may use the Mac's model
  as soon as it is chosen.
- **Features that mark or sort mail the person did not point at**, such as
  the needs-action markers (FR-105), use the Mac's model only once a labelled
  evaluation shows it **at least as good as the path without it**: at least
  as many right answers as the built-in detector on the same messages, and no
  more wrong markers. Until then the non-AI path stands, even with the Mac's
  model chosen.
- The evaluation is re-run when a macOS update changes the model, because its
  quality can change without Postio changing.

**D11. A feature may be Mac-first when its capability is the operating
system's.**

- Its behaviour still lives in the engine (`postio-ai`, `postio-focus`,
  `postio-ui`). The app supplies only the capability, as it supplies the
  Mac's model (D9).
- Where the capability is missing (the GTK app, the terminal, Linux, an
  older macOS), the feature is absent (D2), never imitated by a weaker path
  under its name.
- The language and embedding features also run on the person's own runtime,
  on every platform. Text recognition, speech and translation have no
  runtime source today, so they are Mac-only until one exists within the
  Scope.

## The catalog: every use of this machine's models

The maintainer asked for every use (2026-12-05). Each row is a candidate
held to D1 to D11, and becomes a user story when it is scheduled; US1 to
US12 are written out. The Mac's models are:

- **L**, the language model;
- **E**, the embedding model;
- **T**, text recognition, for words in images and scans;
- **S**, speech transcription;
- **X**, translation.

"Background" means off until switched on (D1). "Built" means the question is
asked today, so the Mac's model answers it as soon as slice M lands.

**Reading**

| # | What the person gets | Model | Runs | Held by | Without it |
|---|---|---|---|---|---|
| C1 | A thread summary on `S`: decided, open, asked of you (US1) | L | on demand | D4 | the thread as today |
| C2 | "Catch me up": what was decided, asked of you and arrived since you last looked, each line referenced (US7) | L | on demand | D4 | the inbox as today |
| C3 | A one-line gist of a long message under its subject, in place of the snippet | L | background | D4: the gist points to its passage | the snippet |
| C4 | A message in your language, the original one key away (US12) | X, else L | on demand | FR-008 | as today |
| C5 | A description of an attached image, read by VoiceOver and found by search | L | on demand; background with VoiceOver on | FR-008, FR-070 | the file name |
| C6 | "What's in this attachment": a summary of a PDF or document, with page references | L | on demand | D4 over the attachment's text | the attachment |

**Sorting** (each waits on D10's evaluation)

| # | What the person gets | Model | Runs | Held by | Without it |
|---|---|---|---|---|---|
| C7 | Needs-action markers, with a due date read from the text ("before Thursday noon"). Built | L | background | D10; byte-exact spans | the built-in detector |
| C8 | Filing what no rule decides, with the reason "decided by this Mac's model" (US8). The seam is built; its question is not | L | background | D10; guards first, the uncertain stays (FR-111, FR-112) | rules only |
| C9 | Follow-ups: a question you sent that got no answer comes back after a few days, "Ada hasn't answered your question about the venue" | L | background, over sent mail | D10 | nothing comes back |
| C10 | A scam warning on a message that asks for a password, a payment or haste, from a sender you never wrote to | L | background | D10, judged mostly on false alarms; warn only (FR-064) | no warning, as today |
| C11 | "Digest mail like this" chooses its candidates. Built | L | on demand | a proposal (FR-175) | absent, as today |

**Finding**

| # | What the person gets | Model | Runs | Held by | Without it |
|---|---|---|---|---|---|
| C12 | Search by meaning (US3) | E | background index; search on demand | every full-text hit kept (FR-022) | full text |
| C13 | A query from your words, as chips (US4) | L | on demand | D5 | the rule-based lowering |
| C14 | Ask your mail (US5) | L, E | on demand | D4 | search results |
| C15 | "Earlier about this": the threads nearest in meaning, under the open message | E | on demand | a list of threads; nothing written | absent |
| C16 | Words in images and scanned PDFs become searchable and quotable (US9) | T | background, with the attachment indexer | the text is the attachment's own (FR-065) | the file name only |
| C17 | Voice messages and audio attachments become text to search and summarise | S | on demand; background with its switch | labelled a transcript (FR-065) | the file |

**Writing** (the person's own text, so the risk of injection is lower; a
thread it answers is still third-party data)

| # | What the person gets | Model | Runs | Held by | Without it |
|---|---|---|---|---|---|
| C18 | A suggested reply beside the draft (US2), or up to three short ones for a message that asks one simple thing | L | on demand | D3: `Tab` makes it text | an empty reply |
| C19 | Your draft or a selection rewritten: shorter, friendlier, more formal, spelling and grammar fixed (US10) | L | on demand | beside the draft; `Tab` replaces in one undo step | absent |
| C20 | A subject line from the body | L | on demand | a suggestion in the field | absent |
| C21 | Before sending: "you mention an attachment, but none is attached"; "Ada asked two questions, and this answers one" | L | while composing, debounced | a quiet line; Send is never delayed (FR-067) | absent |
| C22 | Your reply in the thread's language, your own text beside it | X, else L | on demand | you send what you see | as today |

**Acting** (the model proposes; the person's key acts)

| # | What the person gets | Model | Runs | Held by | Without it |
|---|---|---|---|---|---|
| C23 | Rules from your words: "keep order confirmations from shops, filter their newsletters" becomes filter rules, shown in your words before they are saved (US11) | L | on demand | D5 over the rule format (FR-068) | the filter editor |
| C24 | Commands from your words: "archive everything from the airline older than a month" becomes a query and a command, shown; Return runs them, with their usual undo | L | on demand | D5; FR-006 | the command bar as today |
| C25 | An event from prose: "can we meet Thursday at 3?" offers an event on the message (spec 017) | L | with C7's marker | a byte-exact span; Return adds it (FR-069) | invitations only |
| C26 | Contact details from a signature (name, title, phone), offered for the sender's card (spec 011) | L | on demand | byte-exact spans; Return saves (FR-069) | as today |

**Reaching Postio from macOS** (each was the maintainer's call, because mail
text would leave Postio's store or reach a service that may use Apple's
servers; FR-071). Decided 2026-12-06: "It is fine to use those tools in the
Mac since they respect privacy." C27 is on in the composer; C28 is
deferred; C29 is not now.

- **C27. Writing Tools**, macOS's own proofreading and rewriting panel.
  Postio can neither see nor choose where Apple runs a request, and an
  optional extension can send it further. C19 does the same on this Mac
  only. **Decided: on in the composer, off in the reader**, where mail is
  third-party text.
- **C28. Siri and Shortcuts**: "find Ada's mail about the venue", "summarise
  my unread". An action that opens, searches or starts a draft hands Siri no
  mail text. An action that returns mail text does, and Siri may use Apple's
  servers. **Decided: deferred**; neither kind is built for 0.9.
- **C29. Spotlight**: mail found from anywhere in macOS. It copies mail text
  out of Postio's encrypted store into the system's index. **Decided: not
  now.**

**Left out, and why**

- **Private Cloud Compute**: the text leaves the Mac (Q2 A; FR-052).
- **Tools in a request**: the model would act while reading text an attacker
  wrote (FR-007). C14's retrieval is Postio's search, run before the
  question, never the model's call.
- **A custom adapter** (Apple's way to tune its model): weights Postio would
  ship, which the Scope forbids.
- **Anything that sends, deletes or moves mail on the model's word** without
  D10's evaluation or the person's key (FR-006).
- **Image generation**: nothing in mail needs it.

**Order.** The plan's phasing: slice M, so the built features (C7, C11) and
C1 run on the Mac's model; E1, so C7 may act, and C8's filing question with
it; then C12, C15 and C14; C2; C19 and C18; C16, C6 and C4; C23 to C26; C9
and C10; then the rest.

## Clarifications

### Session 2026-11-29 (the maintainer's answers)

- Q1: **A.** A MINOR amendment names the five features under the existing
  conditions, in plan R8's text (constitution 1.5.0). CLAUDE.md's scope line
  changes with it.
- Q2: **A, never.** A model runs only on this machine. ADR 0009's remote
  provider is rewritten out.
- Q3: **open.** The person's own runtime serving embeddings comes first. An
  embedded model, or Postio starting the installed runtime, stay possible;
  the choice is made when semantic search is scheduled, so the embeddings
  seam takes any of the three. Slice A does not depend on it.

### Session 2026-12-05 (the maintainer's answer)

- Q4: **A, widened to every model macOS runs on the Mac** (2026-12-05):
  the language model, the embedding model, text recognition, speech
  transcription and translation. Constitution 1.6.0 states it, and its
  boundary line now reads "No crate links an inference engine", which is
  what the crate check enforces. Private Cloud Compute stays out: Q2 A still
  holds, so "all models" means all the models on the Mac.

### The questions as asked (constitution amendments)

- **Q1. Lift E12's deferral for these features?** The constitution says
  "Other AI features stay deferred to epic E12." Nothing here can be built
  until that line changes.
  - **A: a MINOR amendment naming these features** (thread summary, reply
    suggestion, semantic search, query suggestion, ask your mail) under the
    same three conditions: optional and off until named, only on this
    machine, never required. Each feature keeps its own switch and its
    non-AI path. This is the spec's recommendation.
  - **B: a MINOR amendment stating the rule, not the list.** Any feature that
    uses the person's local model is allowed if it has its own switch, a
    non-AI path and no send path. Later features then need no amendment.
  - **C: keep them deferred.** This spec stays on the roadmap.
- **Q2. May a model run anywhere but this machine?** ADR 0009 designed a
  remote provider with per-account, per-feature consent. The constitution
  since forbids it.
  - **A: never.** Only this machine. ADR 0009 is rewritten to drop the remote
    provider. This is the spec's default, and nothing in the spec needs more.
  - **B: a machine the person names on their own network** (a GPU box at
    home), over TLS with a pinned certificate. This needs an amendment of
    "reached only on this machine", and a TLS stack in `postio-ai`, which
    today links none.
  - **C: a cloud provider, per account and per feature, with consent**, as
    ADR 0009 drew it, and an egress log the person reads. This needs an
    amendment to Scope, and weighs hardest on constitution VI: message text
    would leave the machine to a third party.
- **Q3. May Postio carry or start an inference engine for semantic search?**
  Embeddings need a model. Without one the person runs, semantic search does
  not exist.
  - **A: no.** Semantic search exists only when the person's runtime serves
    embeddings (OpenAI-compatible `/v1/embeddings`, which Ollama and
    llama.cpp serve). This is the spec's default.
  - **B: an embedded, in-process embedding model** (a small sentence model
    in pure Rust). This needs the amendment of "embeds no model", the
    boundary check "no app links an inference engine" relaxed for one crate,
    and weights shipped or downloaded.
  - **C: Postio starts the person's installed runtime** when a feature needs
    it. This needs the amendment of "starts no model". Postio would own a
    process it did not install.
- **Q4. May Postio use the model the operating system provides (D9)?** The
  Scope allows "a model the user runs on this machine and names in
  `config.toml`", and says no app links an inference engine. The Mac's model
  is on this machine and named in `config.toml`, and Postio bundles,
  downloads and starts nothing. But the person turns it on in System Settings
  rather than running it, and the Mac app would link the Apple framework that
  reaches it.
  - **A: yes, the language model and the embedding model.** A MINOR
    amendment: the Scope's model may be "one the operating system provides
    and the person turns on", and the boundary line reads "an operating
    system's framework that reaches the system's model is not an inference
    engine the app links". On the Mac, semantic search then needs no answer
    to Q3. This is the spec's recommendation.
  - **B: the language model only.** The same amendment for the language model.
    Embeddings stay with Q3, the person's runtime first, because embedding
    reads the whole mailbox in the background.
  - **C: no.** The Mac reaches a runtime the person installs, as Linux does,
    and D9 is dropped.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Summarise a long thread (Priority: P1)

A person opens a thread of 23 messages and presses `S`. In a few seconds a
summary appears at the top of the thread:

- what was decided;
- what is still open;
- what is asked of them.

Each statement ends in a numbered reference that opens the message with the
passage highlighted. The footer says "Written by <model> on this computer".

**Why this priority**: It is `PRODUCT.md` §25's workflow ("`Ctrl+K →
Summarise`"). It reuses the digest summariser's proven machinery (FR-172 to
FR-175) on one thread, and it runs only on demand.

**Independent Test**: With the fake model (`postio-ai`'s `fake`), summarise
corpus threads. Assert that every shown statement's passage is in its
message, that a fabricated passage is dropped, that a reference opens the
passage, and that output looking like markup is drawn as characters. With no
model, assert that `S` is absent from the key map and the command bar.

**Acceptance Scenarios**:

1. **Given** a model is configured and running, **When** the person presses
   `S` on a thread, **Then** a summary appears with numbered references, and
   the thread is readable and actionable while it is written.
2. **Given** the model returns a statement quoting text not in the thread,
   **When** the summary is shown, **Then** that statement is absent.
3. **Given** the thread contains the corpus's `untrusted-instructions`
   fixture, **When** it is summarised, **Then** no command runs, no
   connection other than the one completion is made, and no live link
   appears.
4. **Given** no model is configured, **When** the person opens the command
   bar on a thread, **Then** "Summarise thread" is not offered.
5. **Given** the model is configured but not running, **When** the person
   presses `S`, **Then** a notice says "Your model at 127.0.0.1:11434 isn't
   answering", and nothing waits.

---

### User Story 2 - Get a suggested reply, and decide (Priority: P1)

A person presses `r` and then `mod+j`. A suggested reply appears beside the
empty draft. They press `Tab` to use it, edit it, and send it with
`mod+Return`. Or they press `Esc`, and it is gone.

**Why this priority**: It is issue #7's "draft reply" and §25's second half.
It is also the feature closest to sending, so its safety must be built
first and right.

**Independent Test**: Assert that before `Tab` the draft document is
unchanged, that nothing is autosaved, synced or queued, and that the
suggestion is plain paragraphs. After `Tab`, the text is the draft. After
`Esc`, nothing remains. Over the injection fixture, the suggestion cannot add
a recipient, an attachment or a link.

**Acceptance Scenarios**:

1. **Given** a reply composer, **When** the person presses `mod+j`, **Then**
   a suggestion block appears, and the draft and its recipients are
   unchanged.
2. **Given** a suggestion, **When** the person presses `Tab`, **Then** its
   text becomes paragraphs of the draft, and `mod+z` takes it back out.
3. **Given** a suggestion, **When** the person closes the composer, **Then**
   the saved draft does not contain it.
4. **Given** a suggestion containing `<a href="https://phish.example/">`,
   **When** it is used, **Then** the draft holds those characters as text,
   not a link.
5. **Given** no model, **When** the person presses `mod+j`, **Then** nothing
   happens beyond the absent-command hint, and replying works as today.

---

### User Story 3 - Find mail by meaning, not only by words (Priority: P2)

A person searches `lease renewal`. Postio also finds the message that says
"the apartment contract is up in March", ranked among the literal matches.
The same query typed tomorrow means the same thing, with or without
embeddings.

**Why this priority**: It is issue #7's "semantic search". It is a
background feature that reads the whole mailbox through the model, so it is
off until switched on, and it comes after the on-demand features.

**Independent Test**: With fake embeddings over the corpus, assert that the
hybrid results include every full-text hit, that semantic-only hits are
merged under the 100 ms budget (counted), that turning the switch off
deletes the embeddings, and that a message without an embedding is still
found by its words.

**Acceptance Scenarios**:

1. **Given** semantic search on, and embeddings computed, **When** the
   person searches, **Then** every full-text hit is in the results, and
   semantic hits are merged and ranked.
2. **Given** the switch off, **When** the person searches, **Then** the
   results are full-text only, and the query and chips are identical.
3. **Given** the switch turned off, **When** that happens, **Then** every
   stored embedding is deleted.
4. **Given** embeddings still being computed, **When** the person searches,
   **Then** results come from what exists, and Settings shows progress ("12,400
   of 81,700 messages").

---

### User Story 4 - Say what you want, get the query (Priority: P2)

A person types "that thing Ada sent before her trip about the venue" in the
command bar. The rule-based lowering finds `from:ada` and stops. With the
model on, the bar offers `venue from:ada before:2026-10-03` as chips. The
person sees them, adjusts one, and runs it.

**Why this priority**: Constitution III already says natural language lowers
into the one language. The model is a better lowerer, never a second
language.

**Independent Test**: With the fake model, assert that its proposal is
parsed, shown as chips and run only as shown, that an unparseable proposal
falls back to the rules, and that no message content is in the request
(D6).

**Acceptance Scenarios**:

1. **Given** the model proposes a query, **When** it parses, **Then** it
   appears as chips labelled "Suggested", and Return runs exactly those
   chips.
2. **Given** the model proposes text that does not parse, **When** that
   happens, **Then** the rule-based chips stand, and nothing says the model
   failed.
3. **Given** the request sent, **When** the person runs "Show what was
   sent", **Then** it holds their words and folder names only.

---

### User Story 5 - Ask your mail a question (Priority: P3)

A person types "when is the dentist appointment?" in the command bar and
chooses "Ask your mail". The answer is "Thursday 3 Dec at 15:00 [1]", and
[1] opens the confirmation email with the passage highlighted.

**Why this priority**: It is the most useful and the most exposed feature:
it reads mail the person did not open. It builds on US1's references and
US3's retrieval, so it comes last.

**Independent Test**: With the fake model and fake embeddings, assert that
every statement in an answer is referenced and verified (D4), that an answer
with no verified statement shows "I couldn't find that in your mail" and the
search results, and that the injection fixture changes nothing.

**Acceptance Scenarios**:

1. **Given** a question whose answer is in one message, **When** the person
   asks, **Then** the answer cites that message, and the reference opens it.
2. **Given** the model answers without a valid reference, **When** that
   happens, **Then** no statement is shown, and the search results are.
3. **Given** no model, **When** the person ends a sentence with `?`, **Then**
   "Ask your mail" is not offered, and the sentence is searched as today.

---

### User Story 6 - Use the Mac's own model (Priority: P2)

A person on a Mac with Apple Intelligence on opens Settings and chooses
"This Mac's model". They install nothing. On a thread they press `S`, and a
summary appears whose footer says "Written by Apple Intelligence on this
computer".

**Why this priority**: It removes the install step for everyone on a recent
Mac, and every feature above works through it unchanged. It adds no feature
of its own, so it comes after the features it serves have a first slice.

**Independent Test**: With a fake standing in for the Mac's model at the
boundary between the engine and the Mac app, assert that:

- choosing it writes `endpoint = "system"` and nothing else;
- each feature's request reaches it with D6's inputs only, and no tools;
- a decline shows its notice for that thread only, and an unavailable model
  makes the commands absent;
- the GTK app and the terminal, given the same `config.toml`, offer no AI
  command.

On a Mac with Apple Intelligence on, one smoke test asks the real model one
question; elsewhere it is skipped as a missing host capability.

**Acceptance Scenarios**:

1. **Given** Apple Intelligence on and "This Mac's model" chosen, **When**
   the person presses `S` on a thread, **Then** a summary appears with
   references, and its footer names Apple Intelligence.
2. **Given** Apple Intelligence turned off in System Settings, **When** the
   person opens the command bar, **Then** no AI command is offered, and
   Settings says "Apple Intelligence is off in System Settings".
3. **Given** macOS is still preparing the model (after an update), **When**
   the person presses `S`, **Then** a notice says "This Mac's model isn't
   ready yet", and nothing waits.
4. **Given** the model declines a thread (its own safety rules, or a
   language it does not read), **When** the person presses `S`, **Then** a
   notice says "This Mac's model wouldn't summarise this thread", and other
   threads still summarise.
5. **Given** `endpoint = "system"`, **When** the terminal app starts, **Then**
   validation says only the Mac app provides that model, and the terminal
   offers no AI command.
6. **Given** a macOS too old to have the model, **When** the person opens
   Settings, **Then** "This Mac's model" is not offered.

---

### User Story 7 - Catch up after time away (Priority: P2)

A person comes back after two days and runs "Catch me up". At the top of the
inbox: "Since Tuesday: 3 decided, 2 asked of you, 4 arrived", then a line
each. Every line ends in a reference that opens its passage.

**Why this priority**: It is "read less" across the whole inbox, not one
thread. It is US1's verified statements over the threads that changed, so
it comes after slice A.

**Independent Test**: With the fake model over a corpus inbox, assert that
every shown line's passage is in its message, that threads unchanged since
the mark are left out, that the footer counts what was covered, and that
with no model the command is absent.

**Acceptance Scenarios**:

1. **Given** 40 threads changed since the person last caught up, **When**
   they run "Catch me up", **Then** a brief appears grouped as decided,
   asked of you and arrived, each line referenced, and the inbox stays
   usable while it is written.
2. **Given** a line whose passage is not in its message, **When** the brief
   is shown, **Then** that line is absent.
3. **Given** more threads than the model reads at once, **When** the brief is
   written, **Then** it covers the newest that fit and says "From 25 of 40
   threads".
4. **Given** the person has never caught up, **When** they run it, **Then**
   it covers the last 24 hours.

---

### User Story 8 - The Mac files what no rule decides (Priority: P1)

A newsletter arrives from a sender no rule knows. No rule decides it, so the
Mac's model reads it and files it to Filtered, with the reason "newsletter ·
decided by this Mac's model". A personal note from a new address stays in
the inbox, because the model is not sure.

**Why this priority**: Filtering is Focus's core, and rules leave a tail
they cannot name. The seam is built (spec 007's model layer), so once E1
passes, this is the largest gain the Mac's model brings to a person's day.

**Independent Test**: With a fake behind the Mac's model, assert that a
guard keeps mail without the model being asked, that "not sure" or no
answer keeps it in the inbox, that the reason names the layer, and that the
person's corrections stop the model as US8.4 says. E1 measures the real
model separately.

**Acceptance Scenarios**:

1. **Given** a message no rule decides, and E1's record passing for filing,
   **When** it arrives, **Then** the model files or keeps it, and a filed
   message's reason says "decided by this Mac's model".
2. **Given** a message a guard keeps (the person has written to its sender),
   **When** it arrives, **Then** the model is not asked.
3. **Given** the model answers "not sure", or does not answer, **When** the
   message is filed, **Then** it stays in the inbox (FR-112).
4. **Given** the person's `R` corrections in the last 30 days undo a larger
   share of the model's filings than of the rules', **When** the next
   message arrives, **Then** the model files nothing more for that person,
   Settings says why, and its switch turns it back on.

---

### User Story 9 - Find the words in a picture (Priority: P3)

A person searches `invoice 4821`. A supplier's scanned PDF is found: its
text was recognised on the Mac, and the hit says so.

**Why this priority**: Scans and photographed receipts are mail that full
text cannot see today. It rides the attachment indexer that exists, and
needs nothing from the language model.

**Independent Test**: With a fake text recogniser, assert that recognised
text enters the index by the same path as extracted text, that turning the
switch off deletes it, that an image with no text records nothing, and that
nothing is fetched to recognise it.

**Acceptance Scenarios**:

1. **Given** text recognition on and a scanned PDF already on the Mac,
   **When** the indexer runs, **Then** its words are searchable, and a hit
   says "Text recognised on this Mac".
2. **Given** the switch turned off, **When** that happens, **Then** every
   recognised text is deleted, and search finds only extracted text.
3. **Given** an attachment not downloaded, **When** the indexer runs,
   **Then** nothing is fetched to recognise it.

---

### User Story 10 - Rewrite your own draft (Priority: P2)

A person selects a paragraph of their draft and runs "Make shorter". A
suggestion appears beside it. `Tab` replaces the selection; `mod+z` brings
it back.

**Why this priority**: It is writing help on the person's own text, the
lowest-risk use of the model, and the composer feature people ask for
first. It needs the suggestion block of slice B.

**Independent Test**: With the fake model, assert that the draft is
unchanged before `Tab`, that `Tab` is one undo step, and that the request
holds the selection and the instruction only.

**Acceptance Scenarios**:

1. **Given** a selection, **When** the person runs "Make shorter", **Then** a
   suggestion appears beside the draft, and the draft is unchanged until
   `Tab`.
2. **Given** a suggestion, **When** the person presses `Tab`, **Then** the
   selection is replaced in one undo step.
3. **Given** the request sent, **When** the person runs "Show what was
   sent", **Then** it holds the selection and the instruction only.
4. **Given** no model, **When** the person opens the command bar in the
   composer, **Then** no rewrite is offered.

---

### User Story 11 - Write filter rules in your own words (Priority: P2)

In Settings' filtering section, a person types "keep order confirmations
from shops in the inbox, but filter their newsletters". The model proposes
two rules, shown in words as Focus already shows its filter rules (spec 007
FR-119). Return saves them.

**Why this priority**: The rule format is precise and unforgiving; a person
knows what they want in a sentence. It is US4's pattern applied to rules:
the model is a better writer of the one format, never a second one.

**Independent Test**: With the fake model, assert that the proposal is read
by the one rule loader, that a proposal the loader refuses is discarded
with the rules unchanged, and that the request holds the sentence and the
rule vocabulary only, never mail.

**Acceptance Scenarios**:

1. **Given** a sentence, **When** the person asks, **Then** proposed rules
   appear in words, and nothing is saved until Return.
2. **Given** a proposal the loader refuses, **When** that happens, **Then**
   it is discarded, and nothing says the model failed.
3. **Given** Return, **When** the rules are saved, **Then** they apply to
   mail filed afterwards (spec 007 FR-118), and one undo removes them.

---

### User Story 12 - Read a message in your language (Priority: P3)

A message arrives in German. The person runs "Translate". The text appears
in their language, marked "Translated on this Mac", and `Esc` shows the
original.

**Why this priority**: Useful to some people every day and to most people
rarely. It uses translation, not the language model, so it is independent
of the rest.

**Independent Test**: With a fake translator, assert that the translation
is drawn as plain text, that the stored message is unchanged, and that a
language that is not installed leads to macOS's own download sheet only on
the person's gesture.

**Acceptance Scenarios**:

1. **Given** a message in a language the Mac translates, **When** the person
   runs "Translate", **Then** the translation shows, marked, as plain text,
   and `Esc` returns to the original.
2. **Given** a language that is not installed, **When** the person runs
   "Translate", **Then** macOS's own sheet offers the download, and nothing
   downloads without the person's answer there.
3. **Given** no translation is possible on this Mac, **When** the person
   opens the command bar, **Then** "Translate" is not offered.

---

### Edge Cases

- **The model is slow** (a 7B model on a laptop CPU). Every feature shows
  "Writing on <model>…" in place and stays cancellable with `Esc`. The
  interaction budget is the UI's, not the model's.
- **A very long thread**: the summary uses the newest messages up to the
  budget, and says "From the last 18 of 40 messages".
- **A thread in several languages**: the model answers in the language the
  person's UI uses. Quoted passages stay in their own language, byte-exact.
- **Encrypted mail** (spec 016): its text is not decrypted, so it is never
  sent to a model.
- **A message from an account whose switch is off** (per-account switches,
  FR-005): it is left out of summaries, embeddings and answers, and the
  summary footer says what was left out.
- **The model's context is too small for the request**: the request is cut
  to fit at message boundaries, never mid-passage, and the footer says so.
- **The person changes models**: embeddings from the old model are deleted
  and recomputed. Cached summaries say which model wrote them.
- **The fake model in tests**: every test drives the fake. No test touches a
  real runtime unless it is `#[ignore]`.
- **macOS updates its model**: a cached summary records that the Mac's model
  wrote it and under which macOS version. Embeddings record the embedding
  model's identifier and revision, and a new revision deletes and recomputes
  them, as a change of model does.
- **The Mac's model reads 8,192 tokens**: the summary budget is that, less the
  instructions and the schema, and US1's footer says how many messages were
  used. "Ask your mail" retrieves fewer threads, and says so.
- **Many background questions at once** (500 messages arriving with
  needs-action on): macOS may refuse requests that come too fast or
  together. Postio asks one at a time, and a refusal backs off as a runtime
  that stops answering does.
- **Catching up after a month away**: the brief covers the newest threads
  that fit, and offers the next batch rather than a longer brief.
- **A scan in a script text recognition does not read**: it is recorded as
  unreadable, as a file the extractor cannot read is, and is not retried.
- **A scam warning on a real message**: the warning is a line the person can
  dismiss for that sender, and the dismissal is a correction E1 counts.

## Requirements *(mandatory)*

### Functional Requirements

**Configuration and consent**

- **FR-001**: Every feature MUST use only a model the person runs on this
  machine, named in `[focus.model]` (constitution Scope; Q2 A). On a Mac,
  that may be the operating system's (D9; Q4 A).
- **FR-002**: Each feature MUST have its own switch in `[focus.model]`.
  On-demand features MUST default on when the section exists. Background
  features MUST default off (D1).
- **FR-003**: Postio MUST NOT look for, start, download or embed a model or
  runtime (constitution Scope; spec 007 FR-165, FR-166).
- **FR-004**: Settings MUST show each feature's switch, the endpoint, and
  whether the model answers. It MUST link to the egress log's model rows.
- **FR-005**: Each feature MUST be switchable per account, so that one
  account's mail is never sent to the model while another's is.

**Safety**

- **FR-006**: Model output MUST NOT change, move, send or delete mail, or
  change a recipient, a label or a setting. Every externally visible effect
  MUST follow the person's own gesture: `Tab`, Return, or Send.
- **FR-007**: A request MUST NOT carry a tool definition. Message text MUST be
  fenced as third-party data (ADR 0009 Q4).
- **FR-008**: Model output MUST be shown as plain text. Markup, links and
  images in it MUST be drawn as characters.
- **FR-009**: Every statement about mail MUST carry a reference whose
  passage is found byte for byte in the referenced message's own text, or
  MUST NOT be shown (D4).
- **FR-010**: `postio-ai` MUST keep no send path, no store engine, no
  toolkit and no inference engine in its graph, and no HTTP client but
  `io-http` (the boundary check).

**Features**

- **FR-020**: `summarise_thread` MUST summarise the thread under the cursor,
  on demand, as statements with references, including "Asked of you" items
  as byte-exact spans. It MUST NOT block reading or acting on the thread.
- **FR-021**: `suggest_reply` MUST show a suggestion beside the draft. The
  suggestion MUST NOT enter the draft, autosave, sync or the outbox until
  `use_suggestion`, and `use_suggestion` MUST be one undo step.
- **FR-022**: Semantic search MUST re-rank full-text candidates with
  embedding candidates. It MUST NOT change the query language or the meaning
  of a saved search, and MUST keep every full-text hit (ADR 0009 Q3).
- **FR-023**: Embeddings MUST be computed in the background, throttled like
  backfill, only for accounts whose switch is on. They MUST be deleted when
  the switch is turned off or the model changes.
- **FR-024**: A suggested query MUST be parsed by the one parser and shown as
  chips before it runs. An unparseable one MUST be discarded silently.
- **FR-025**: `ask_mail` MUST answer only with referenced, verified
  statements, and MUST fall back to search results when none verifies.

**Degradation**

- **FR-030**: When the model is not configured, not running, or past its
  timeout, every command that needs it MUST be absent or answer with the
  notice in US1, and the non-AI path of D2 MUST hold. The UI MUST NOT wait
  on the model.

**Privacy**

- **FR-040**: A request MUST contain only the inputs D6 lists for its
  feature.
- **FR-041**: `show_model_input` MUST show the last request's exact text
  from memory. Requests MUST NOT be stored or logged.
- **FR-042**: Logs and the egress log MUST carry only the feature, ids,
  counts, bytes, duration and outcome (D7).
- **FR-043**: Summaries MAY be cached in the store, encrypted at rest with
  the rest of it. A cached summary MUST record the model that wrote it, and
  caches MUST be deleted with their switch.

**The Mac's model (D9, D10)**

- **FR-050**: On macOS, Settings MUST offer the Mac's model beside the
  person's own runtime. Choosing it MUST write `endpoint = "system"` to
  `[focus.model]` and nothing else. Postio MUST NOT ask macOS about the model
  before the person chooses it (FR-003).
- **FR-051**: `system` MUST be usable only in a frontend that provides the
  system's model. Elsewhere the section MUST be reported by validation and
  used by no feature, as an endpoint on another computer is.
- **FR-052**: Postio MUST NOT use a model that runs anywhere but this
  machine, including Apple's Private Cloud Compute (Q2 A). The build MUST
  fail if the Mac app's source names it.
- **FR-053**: A request to the Mac's model MUST carry only D6's inputs for
  its feature, and no tools. Postio's instructions MUST be the model's
  instructions, and mail text MUST be the request's data, never part of the
  instructions (FR-007).
- **FR-054**: An answer from the Mac's model MUST pass the same schema check
  and D4 verification as any other model's.
- **FR-055**: When the Mac's model is off, not ready, or absent from this
  macOS, every command that needs it MUST be absent or show its notice, and
  the non-AI path MUST hold (FR-030).
- **FR-056**: A decline about one question (the model's safety rules, a
  language it does not read) MUST show its notice for that question only. It
  MUST NOT make the model count as down.
- **FR-057**: A feature that marks or sorts mail the person did not point at
  MUST use the Mac's model only with an evaluation on record that meets
  D10's bar for that feature and that macOS version. Until then the
  feature's non-AI path MUST stand.
- **FR-058**: Postio MUST NOT download a model or its assets, or have macOS
  download them, except through macOS's own sheet after the person's
  gesture in an on-demand feature (C4, C17, C22). A background feature MUST
  use only what is already on the Mac (FR-003).

**The catalog (D11)**

- **FR-060**: Every catalog feature MUST have its own switch (D1): on by
  default when on demand, off by default when background.
- **FR-061**: A catalog feature MUST be absent where its capability is
  missing (D11), and MUST NOT be imitated under its name by a weaker path.
- **FR-062**: "Catch me up" MUST show only referenced, verified lines (D4),
  and MUST say how many threads it covered.
- **FR-063**: Filing by the Mac's model (C8) MUST run after every guard and
  rule, MUST keep uncertain mail in the inbox, MUST name its layer in the
  reason (spec 007 FR-113), and MUST stop for a person whose corrections
  undo a larger share of its filings than of the rules' (US8).
- **FR-064**: A follow-up (C9) and a scam warning (C10) MUST only add a line
  or bring a thread back. They MUST NOT move, hide or file mail, and no
  message MUST ever be called safe.
- **FR-065**: Recognised and transcribed text (C16, C17) MUST be stored with
  the attachment's other text, encrypted with the store, marked with its
  source, and deleted with its switch.
- **FR-066**: A rewrite, a subject, a short reply or a translated reply (C18
  to C22) MUST stay outside the draft until `Tab`, and `Tab` MUST be one
  undo step (D3).
- **FR-067**: A check before sending (C21) MUST NOT delay or block Send.
- **FR-068**: A proposed rule or command (C23, C24) MUST be read by the one
  rule loader or query parser, shown in the person's words, and saved or run
  only on Return.
- **FR-069**: A proposed event or contact field (C25, C26) MUST quote a
  byte-exact span of the message, and MUST be saved only on Return.
- **FR-070**: An image description (C5) MUST describe only an attachment on
  this machine, never remote content.
- **FR-071**: Postio MUST offer Writing Tools in the composer only, never
  over a message being read (C27). It MUST NOT offer a Siri or Shortcuts
  action (C28) or index mail in Spotlight (C29) until the maintainer
  schedules them.

### Key Entities

- **Feature switch**: a feature, on or off, per account.
- **Proposal**: a model's answer before the person acts on it. It is one of:
  a summary (statements, references), a reply suggestion (paragraphs), a
  query (a string the parser accepts), or an answer (statements,
  references).
- **Reference**: a message id and a passage, verified against the message's
  own text.
- **Embedding**: a message id, the model that computed it, and a quantised
  vector, deleted with its switch.
- **Model request record**: in the egress log only: the feature, ids,
  counts, bytes, duration and outcome.
- **System model**: the model the operating system provides, reached through
  the running app, named `system` in `[focus.model]`. On a Mac, Apple's.
- **Evaluation result**: a feature, the macOS version, and the counts of right
  and wrong answers for the Mac's model and for the non-AI path on the same
  labelled messages (D10).
- **Catch-up mark**: when the person last caught up (US7).
- **Recognised text**: an attachment's text from text recognition or
  transcription, with its source, deleted with its switch.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: With no `[focus.model]` section, Postio makes zero model
  connections, and no AI command appears on any surface. Asserted on every
  frontend's command sweep.
- **SC-002**: Across the corpus and the fake model's fabricated answers,
  zero statements with an unverifiable passage are shown.
- **SC-003**: Over the injection fixtures, zero commands run, zero
  connections are made beyond the one model call, and zero live links are
  drawn, for every feature.
- **SC-004**: A suggested reply reaches the server, the outbox or the saved
  draft in zero cases without `use_suggestion`.
- **SC-005**: Semantic search keeps 100% of full-text hits, and stays within
  the 100 ms local search budget at 100,000 messages, gated as counts with
  the nightly bench reporting.
- **SC-006**: A person reaches a thread summary in one key from the thread,
  and the thread stays operable while it is written.
- **SC-007**: Every request's content matches D6's table for its feature, in
  100% of the request-shape tests.
- **SC-008**: With the Mac's model chosen, every request matches D6's table
  and carries no tool, in 100% of the request-shape tests at the boundary
  with the Mac app.
- **SC-009**: No feature that marks or sorts mail uses the Mac's model
  without an evaluation result that meets D10's bar for the running macOS
  version.
- **SC-010**: Filing by the Mac's model keeps 100% of guarded mail in the
  inbox across the corpus.
- **SC-011**: No catalog feature changes a draft, the outbox, a rule, an
  event or a contact without the person's `Tab` or Return, in 100% of the
  request-shape and frontend tests.

## Assumptions

- The person's runtime serves the OpenAI-compatible chat completions and,
  for semantic search, `/v1/embeddings`. No runtime is named in code
  (FR-169). The Mac's model is the one exception, and its name lives in the
  Mac app only (D9).
- Apple's models also exist on iPhone and iPad. Nothing here is designed for
  iOS, which is on hold.
- `postio-mcp` stays as it is. External agents are ADR 0010's question, not
  this spec's.
- Triage (filtering and holding) is already Focus's model layer (spec 007
  FR-110 onwards). This spec lets the Mac's model answer it under D10 (C7,
  C8), and adds follow-ups and scam warnings (C9, C10), which only add.
- Writing help on the person's own text (rewrite, shorten, change tone) has
  a lower injection risk than reading mail. It is C19 and C20, with US10.
- Spec 016's encrypted mail and spec 017's events are not sent to a model by
  this spec.
