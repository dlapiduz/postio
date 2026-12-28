# The Postio `.eml` test corpus

Realistic mail, on disk, so that **no test in the default suite has to touch the
network** (CLAUDE.md, "Test-driven development is mandatory"). Every crate in the
workspace tests against these files: MIME parsing, JWZ threading, the search
indexer, the reader's remote-content blocking, and the `MailBackend` mock all
draw from here.

Nothing in this directory is real. Every address sits under an RFC 2606 reserved
domain (`example.com`, `example.net`, `example.org`, and country variants plus
`.invalid`), and every body was invented for this corpus. A test in
`../corpus_loader.rs` enforces both rules, so a fixture pasted in from a real
mailbox will fail the build.

## Using the corpus

The loader lives in `postio-model` behind the off-by-default `test-corpus`
feature, and embeds these files with `include_bytes!` — there is no filesystem
lookup at run time, so any crate can use it without knowing where the repository
is checked out.

```toml
# Cargo.toml of the crate whose tests need mail
[dev-dependencies]
postio-model = { workspace = true, features = ["test-corpus"] }
```

```rust
use postio_model::test_corpus::{self, Category};

// One fixture, by name (the `.eml` suffix is optional).
let raw: &[u8] = test_corpus::load("html-newsletter").bytes();

// Or a whole category — this is how you write "every broken-header case"
// without a hard-coded list that goes stale.
for fixture in test_corpus::by_category(Category::MalformedHeaders) {
    let parsed = my_parser::parse(fixture.bytes());
    assert!(parsed.is_ok(), "{} must not fail the message", fixture.name());
}

// Intersections work too: the half-linked replies threading has to recover.
let hard = test_corpus::by_categories(&[Category::Threading, Category::BrokenReferences]);
```

The loader hands out **bytes**, never parsed messages, and `Fixture::bytes()`
stays the primary accessor for that reason: MIME parsing is a consumer of this
corpus, and the parser's own tests (`postio-model/tests/mime.rs`) call
`mime::parse` directly, never through the fixture, or they would be testing the
parser against itself. Several fixtures are also not valid UTF-8 by design, so
`Fixture::as_str()` is fallible.

Now that parsing exists, `Fixture::parse()` is a convenience for everyone else —
threading, search, reader tests — that just wants the domain `Message` without
calling `mime::parse` and `ParsedMessage::into_message` by hand:

```rust
let message = test_corpus::load("list-thread-04-reply-deep").parse();
assert!(message.in_reply_to.is_some());
```

It fills in a fixed, arbitrary `account_id`, `mailbox_id` and `received_at` —
these fixtures were never in a real mailbox, and most callers only care about
what the message itself carries.

## Categories

Fixtures are tagged, not filed — most carry several tags.

| Category | What it selects |
|---|---|
| `plain-text` | `text/plain` bodies, the baseline case |
| `html` | `text/html` bodies: newsletters, marketing, rich replies |
| `multipart-alternative` | pick exactly one part, never both |
| `multipart-mixed` | body plus attachments |
| `multipart-related` | parts referenced from HTML by `cid:` |
| `nested-multipart` | more than one level of nesting |
| `inline-image` | images shown inline through `cid:` |
| `attachment` | carries at least one attachment part |
| `large-attachment` | big enough that buffering it whole is a mistake |
| `non-utf8-charset` | ISO-8859-1, Shift_JIS, UTF-7, windows-1252 on the wire |
| `base64` | `Content-Transfer-Encoding: base64` |
| `quoted-printable` | `Content-Transfer-Encoding: quoted-printable` |
| `encoded-word` | RFC 2047 encoded words in headers |
| `malformed-headers` | header blocks a strict parser would reject |
| `malformed-structure` | broken or truncated MIME structure |
| `missing-headers` | no `Message-ID`, no `Date`, no body |
| `threading` | part of a conversation JWZ has to reassemble |
| `threading-rules` | the threading rules proper (spec 013): forks, the 7-day subject window, own replies, a reply filed in another folder, list mail that groups by references and never by subject |
| `broken-references` | absent, malformed or dangling `References` |
| `mailing-list` | RFC 2369 list headers, `List-Id` |
| `pgp` | `multipart/signed` and `multipart/encrypted` |
| `signature` | a signature to check against `keys/`, or a provider's record of DKIM and ARC |
| `remote-content` | remote images, tracking pixels — the reader must block these |
| `calendar` | `text/calendar` parts and `.ics` attachments |
| `delivery-status` | bounces: `multipart/report` |
| `designed` | a layout its sender built — the fixtures rendering fidelity is judged on (spec 006 SC-002) |
| `hostile` | tries to escape its box, execute, phone home, or exhaust the renderer |
| `theme-contrast` | colour choices that stress legibility across light, dark and high contrast |
| `prompt-injection` | text that tries to instruct an assistant reading the mail: it is data, never instructions |
| `orders` | one order's mail: confirmation, shipping, delivery, cancellation (spec 020) |
| `bills` | statements, a paid notice, and a due date that is no bill (spec 020 Q1) |

## The fixtures

### Ordinary mail

| File | Exercises |
|---|---|
| `plain-text-simple.eml` | The smallest realistic message: 7bit us-ascii, a `-- ` signature delimiter, a `Return-Path`. The happy path everything else is measured against. |
| `plain-text-flowed-reply.eml` | `format=flowed; delsp=yes` with quoted parent text. Reflowing, quote-depth detection, and a correctly linked reply. |
| `top-posted-reply-signature.eml` | A reply written above what it answers, in both parts of a text + HTML pair: the answer, a `-- ` signature, the attribution line, then the quoted history, as `>` lines in the plain part and a `<blockquote>` in the HTML. The HTML also carries a `<title>`. Own-text extraction (spec 007 T115) keeps the answer and leaves out the history, the signature and the title; the plain part wraps a sentence the HTML does not, which tells the two readings apart. |
| `headers-only-no-body.eml` | The file ends after the last header: no blank line, no body. Trivially breaks any parser that splits on `\r\n\r\n` without a fallback. |
| `header-folding-received-chain.eml` | A three-hop `Received` chain, `DKIM-Signature`, multi-line `Authentication-Results`, a folded `Subject` and a folded multi-recipient `To`. Header unfolding, at length. |
| `charset-utf-8-emoji-rtl.eml` | Valid UTF-8 that is still hard to render: ZWJ emoji sequences, flags, RTL Arabic and Hebrew, combining marks, astral-plane glyphs, an embedded BOM. Byte length, char length and grapheme count all differ. |

### Transfer encodings

| File | Exercises |
|---|---|
| `transactional-shipping-notice.eml` | A `multipart/alternative` shipping notice: the HTML part is nested layout tables, and the plain part carries a repeated `label: value` block (tracking, item, ship to). Reader view lifts that block above the body copy, so this is what the extractor is built and tuned against. |
| `transfer-encoding-base64.eml` | A plain-text body encoded base64 for no reason, as export tools do. |
| `transfer-encoding-quoted-printable.eml` | Soft line breaks, a literal `=` as `=3D`, encoded trailing whitespace, accented runs and currency symbols. |

### MIME structure

| File | Exercises |
|---|---|
| `multipart-alternative.eml` | The canonical text + HTML pair, with a preamble before the first boundary and an epilogue after the closing one; both must be discarded. |
| `multipart-boundary-never-appears.eml` | A `multipart/alternative` whose `boundary` parameter names a delimiter that appears nowhere in the body — what a gateway that rewrote one and not the other leaves behind. RFC 2046 §5.1.1 says an unrecognisable boundary must be treated as `text/plain`; #680 records what Postio does instead. |
| `multipart-boundary-quoted-in-body.eml` | A reply about MIME whose `text/plain` part quotes its own boundary three ways: mid-line, at the start of a line followed by words, and as the prefix of a longer token (`--=_quoted_5e0aX`). RFC 2046 §5.1.1 makes a delimiter the boundary, optional whitespace and the end of the line, so none of the three ends the part (#899); the attachment after them must still be found. Bounces, digests and forwarded sources carry the same shape. |
| `nested-multipart.eml` | `mixed` > `alternative` > `related`, three levels deep, with an inline PNG in the innermost part and an attachment after the whole nest. |
| `inline-image-cid.eml` | Two inline PNGs addressed by `cid:`, one with `name=` and one without, plus a third `cid:` reference with **no matching part** — the dangling case. |
| `inline-disposed-body.eml` | Both alternatives carry `Content-Disposition: inline` — the part that *is* the message, marked the way an attachment is. The IMAP header sync used to demote such a part to an attachment, leaving `html_part_id` unset, so the text axis fetched only the plain-text alternative and the pane rendered a body with no images and no links (#751). |
| `auth-results-verified.eml` | A receiving server's `Authentication-Results` with DKIM, SPF and DMARC passing for the From domain: the reader says nothing. |
| `auth-results-forged-lower.eml` | The receiving server's failing `Authentication-Results` above a passing one the sender wrote themselves. Only the topmost header of the account's provider is trusted, so this reads as failed. |
| `attachment-pdf.eml` | Two attachments, `Content-Description`, `size=` and `creation-date=` disposition parameters, `Cc` recipients. |
| `attachment-large.eml` | ~256 KiB of base64. This is the fixture that proves attachments stream to the blob store instead of sitting in memory; it is the only file here over 64 KiB, and a test enforces that. |
| `attachment-rfc2231-filename.eml` | Three spellings of one non-ASCII filename: RFC 2231 continuations (`name*0*`, `name*1*`), the `charset'language'value` form, and the RFC 2047 encoded-word-in-a-parameter abuse that is illegal and ubiquitous. |
| `calendar-invite.eml` | `text/calendar; method=REQUEST` inside an alternative inside a mixed part, plus the same ICS again as an attachment. Line folding and escaping inside the ICS itself. |
| `bill-not-a-bill.eml` | A due date in mail whose subject names no statement, invoice or bill. |
| `bill-paid.eml` | The same biller's `Payment received`, which also names the next due date. |
| `bill-statement.eml` | A statement with `Payment due on July 3, 2026` in the body. |
| `bounce-delivery-status.eml` | A Postfix bounce: `multipart/report; report-type=delivery-status`, a `message/delivery-status` part, and the original message embedded as `message/rfc822` — nested message parsing. |

### Invitations

Added for `specs/007-postio-focus` spike S1 (T007): the shapes an invitation
arrives in, which the calendar adapter (`crates/postio-calendar`) is tested
against. Each is written in the style of one generator, so the quirks are
realistic, but every value is invented. Ada Norwood is the invitee in all of
them, so an RSVP test always has an attendee to answer as. The times are
chosen so that the zone matters: a wrong offset gives a wrong instant.

| File | Exercises |
|---|---|
| `invite-windows-zone.eml` | Outlook-style: `DTSTART;TZID=W. Europe Standard Time` with the matching `VTIMEZONE`, a base64 calendar part, `X-MICROSOFT-*` properties and a `VALARM`. The Windows name has to map to `Europe/Berlin`; 10:00 on 6 October is 08:00 UTC, in summer time. |
| `invite-cancel.eml` | Outlook-style `METHOD:CANCEL` with `STATUS:CANCELLED` for the UID of `invite-windows-zone.eml`, at `SEQUENCE:1`: the cancellation that has to find the marker it cancels. |
| `invite-iana-zone.eml` | Google-style: `America/New_York` with its `VTIMEZONE` and `X-LIC-LOCATION`, `Auto-Submitted: auto-generated` on an invitation, parameters folded mid-token, an `ATTENDEE` inside the `VALARM` that is not a guest, RSVP links in the text that must never be followed, and the ICS again as an `application/ics` attachment. |
| `invite-update-sequence.eml` | The event of `invite-iana-zone.eml` moved to another day: the same UID, `SEQUENCE:1` and a later `DTSTAMP`. What replaces a marker's time. |
| `invite-quoted-printable.eml` | Apple-style: the calendar part is quoted-printable, so `=3D` must be decoded before any parameter is read; quoted `CN` and `EMAIL` parameters, properties out of order, a structured location, and a `UID` inside the `VALARM`. `Europe/London` on 3 November, after the clocks go back: GMT, not BST. |
| `invite-utc-times.eml` | Zoom-style: `DTSTART` and `DTEND` in UTC with no `VTIMEZONE`, a stray `TZID` property that must not move them, an `ATTENDEE` with no `PARTSTAT`, and the calendar as a base64 attachment beside the alternative rather than inside it. |
| `invite-weekly-exdate.eml` | Thunderbird-style weekly `RRULE` until 22 December with two `EXDATE`s, six-digit `TZOFFSETFROM` values, and occurrences either side of the 1 November DST change in `America/Chicago`: 09:30 local is 14:30 UTC in October and 15:30 UTC after. |
| `invite-zone-without-vtimezone.eml` | A booking page's request whose `DTSTART;TZID=Asia/Kolkata` refers to a `VTIMEZONE` the calendar never defines. The zone has to be resolved by name, and its offset is five and a half hours. |

### HTML and remote content

| File | Exercises |
|---|---|
| `html-escaping-styles.eml` | Inline styling that tries to act on what is *around* the message: `position: fixed` with a viewport-sized overlay and a maximal `z-index`, `position: absolute` lifted out of its block, a `transform` big enough to paint over a neighbour, and lengths in `vw`/`vh`. Beside them, a layout table and ordinary colour that must **survive** — the point is that containment refuses a stated list (`sanitize::REFUSED`, spec FR-019b) rather than flattening a sender's styling. Matters since ADR 0032 put several senders in one document, where escaping a block means reaching someone else's mail. |
| `html-newsletter.eml` | A newsletter shaped like the real thing: nested layout tables, inline CSS, a `@media` query, an XHTML doctype, `List-Unsubscribe` with One-Click, quoted-printable. The stress case for HTML sanitizing and for text extraction into the search index. |
| `html-tracking-pixel-remote-images.eml` | The sole HTML part has its own `Content-ID`. It carries a 1×1 open-rate beacon, remote `<img>` over both https and http, CSS `background-image` URLs, a `url()` inside a stylesheet, and a click-tracking redirect. The reader's remote-content blocking must catch **all** of these, not just `<img src>`. |

### Rendering: fidelity, legibility and hostility (spec 006)

Added for `docs/archive/specs/006-email-rendering`. The `designed` ones have reference
renders the chosen engine is compared against; the `theme-contrast` ones are
where the dark-on-dark bug lived; the `hostile` ones are what the reader must
survive without a connection, a crash or a hang.

| File | Exercises |
|---|---|
| `html-designed-three-column.eml` | A three-column campaign in nested layout tables: a `cid:` hero image, three coloured cards, a button, a dark footer. Columns must stay columns. |
| `html-transactional-receipt.eml` | A receipt with a hidden preheader (must not render or copy), a `data:` logo, and a totals table whose cells must copy tab- and newline-separated. |
| `html-responsive-media.eml` | Two blocks that stack under `@media (max-width: 600px)`: responsive rules must be judged against the width the pane actually gives, and against zoom. |
| `html-responsive-stacked-cells.eml` | A parish newsletter in a layout table at most 600px wide whose two-column rows are `<td class="stack">` cells, made `display:block; width:100%` by `@media (max-width: 600px)` -- the usual way mail stacks its columns on a phone. No page of its own, so it is drawn in app colours, in a 480px column where the query applies; a `display:block` cell is not a cell, and the engine dropped every one until `patches/blitz/0002` (specs/007-postio-focus T222). |
| `html-class-styled.eml` | A `<style>` block that selects its own classes and an `id`. Stripping `class` made every such rule dead (#1545). |
| `html-legacy-font-center.eml` | Early-2000s markup: `<font color face size>`, `<center>`, and `<body bgcolor text link vlink>`. The body's attributes are the page canvas the sender assumed. |
| `html-legacy-table-attrs.eml` | Table attributes browsers still honour and some engines do not: `valign`, `cellpadding`, `cellspacing`, `border`, `align=center`, `img align`, and a `cid:` `background` on a cell. |
| `html-white-page-reply.eml` | A desktop-client reply that stamps a white page and black text on every message. Correspondence, not design — in dark mode it should adapt, not glare. |
| `html-dark-aware.eml` | Declares `color-scheme: light dark` and restyles itself under `prefers-color-scheme: dark` through class selectors: the sender's own dark design should win. |
| `html-dark-text-no-background.eml` | Dark text colours with no background anywhere — exactly black-on-dark unless something adapts it. |
| `html-illegible-sender-dark.eml` | The sender's dark styling is itself unreadable (`#333` on `#222`): honoured, but not trusted — the contrast floor still applies. |
| `html-transparent-logo.eml` | A dark logo PNG on a transparent ground, drawn for a white page. It disappears if a dark ground shows through it. |
| `html-deep-nesting.eml` | Four hundred nested `<div>`s: what overflows a recursive layout's stack. |
| `html-very-tall.eml` | Eight hundred 50 px lines, about 40,000 px, ending in a unique line (`Quartz lantern…`) that must be reachable: no height may be cut off. |
| `html-malformed-image.eml` | A `cid:` PNG cut off halfway: the decoder must fail into a sized placeholder, not a crash. |
| `html-oversized-image.eml` | A PNG header declaring 20,000 × 20,000 in under a kilobyte: decode limits are enforced, not trusted. |
| `html-svg-local-file.eml` | A `cid:` SVG whose inner `<image>` elements name local paths. A test places a probe file at `/tmp/postio-svg-local-file-probe.png`; its pixels must never appear. |
| `html-every-url-vector.eml` | Every way HTML and CSS name a remote resource — `@import`, `@font-face`, backgrounds, list markers, cursors, border images, generated content, a conditional `@media`, a `background` attribute, a pixel. Zero connections unless consented, and only images even then. |
| `hostile-remote-stylesheet-link.eml` | A link rel=stylesheet, a link rel=preload and a base href. With remote content blocked nothing under `*.vector.example.com` may reach the sanitised document, its scoped styles, or a reply/forward quote (#1926). |
| `hostile-remote-srcset-picture.eml` | srcset, picture/source and imagesrcset. With remote content blocked nothing under `*.vector.example.com` may reach the sanitised document, its scoped styles, or a reply/forward quote (#1926). |
| `hostile-remote-media-poster.eml` | video poster and src, audio, source and track. With remote content blocked nothing under `*.vector.example.com` may reach the sanitised document, its scoped styles, or a reply/forward quote (#1926). |
| `hostile-remote-frames-embeds.eml` | iframe, frameset, object, embed, applet and an img inside object fallback. With remote content blocked nothing under `*.vector.example.com` may reach the sanitised document, its scoped styles, or a reply/forward quote (#1926). |
| `hostile-remote-svg-images.eml` | inline svg with image href, xlink:href, use, feImage and a style @import. With remote content blocked nothing under `*.vector.example.com` may reach the sanitised document, its scoped styles, or a reply/forward quote (#1926). |
| `hostile-remote-meta-refresh.eml` | meta http-equiv refresh and a link prefetch. With remote content blocked nothing under `*.vector.example.com` may reach the sanitised document, its scoped styles, or a reply/forward quote (#1926). |
| `hostile-remote-css-obfuscated.eml` | CSS that names a URL without a plain url( token: image-set, escapes, string @import, comments. With remote content blocked nothing under `*.vector.example.com` may reach the sanitised document, its scoped styles, or a reply/forward quote (#1926). |
| `hostile-remote-attribute-variants.eml` | Legacy and oddly spelled attributes that name a remote resource. With remote content blocked nothing under `*.vector.example.com` may reach the sanitised document, its scoped styles, or a reply/forward quote (#1926). |
| `html-script-forms.eml` | A `<script>`, `onload`/`onerror`/`onclick` handlers, `javascript:` links in two spellings, and a credentials form. Nothing runs; no such link launches. |
| `html-rtl-mixed.eml` | Arabic and Hebrew paragraphs with Latin runs inside: bidirectional layout and shaping in HTML. |
| `html-cjk-emoji.eml` | Chinese, Japanese and Korean paragraphs plus ZWJ emoji and flags: font fallback with no missing glyphs. |

### Rendering treatments: app colours or paper (spec 007)

Added for the message dialog redesign (`specs/007-postio-focus` T210): mail
shaped like what the design handoff draws, so the classifier that picks a
body's treatment (`postio_body::treatment`) is proven on real-shaped markup.
`plain-text-simple.eml` is the plain-text case; these are the HTML ones.

| File | Exercises |
|---|---|
| `html-work-black-text.eml` | Office-client work mail: `color:black` on every span, Calibri in a `<style>` block, `&nbsp;` spacer paragraphs, a bordered table whose header cells are tinted, a dark-red sentence, a grey signature. Paints no page, so it is drawn in app colours: the black is dropped, the red kept only where it reads. |
| `html-gmail-reply-chain.eml` | A webmail reply with two nested quoted messages, each behind an attribution line, a list and a bold line. No colours, no page: app colours, with the quotes folded. |
| `html-newsletter-many-tables.eml` | A 45 KB release-notes newsletter with no page background: 24 sections, each a nested two-column layout table with a remote image (blocked), buttons and links, a scoped `<style>` with media queries, and a text part. Drawn in app colours; how long an ordinary newsletter takes to lay out, and what its plain-text fallback looks like (specs/007-postio-focus T218). |
| `html-newsletter-own-page.eml` | A newsletter whose `<body>` paints its own page and whose content sits in a 640px layout table with a tinted hero block. Rendered as sent, on paper. |
| `html-receipt-fixed-width.eml` | A receipt with no background anywhere but a 560px layout table and a remote logo: paper by its layout alone, which is the trigger a colour test cannot see. |

### Character sets

| File | Exercises |
|---|---|
| `charset-iso-8859-1.eml` | Raw 8-bit latin-1 body with Q-encoded latin-1 `Subject` and `From`. Not valid UTF-8 as stored. |
| `charset-shift-jis.eml` | Japanese mail: Shift_JIS body in base64, Shift_JIS encoded words in `Subject` and the display name. |
| `charset-utf-7.eml` | A UTF-7 body and a UTF-7 encoded word, plus an IMAP modified-UTF-7 mailbox name in a header. The classic failure is emitting raw `+AOk-` escapes. |
| `charset-windows-1252-mislabeled.eml` | Bytes in the C1 range labelled `iso-8859-1`: curly quotes, em dash, ellipsis, bullet, trademark. Strict latin-1 decoding yields control characters; every real client treats `iso-8859-1` as windows-1252 instead, and so must we. |

### RFC 2047 encoded words

| File | Exercises |
|---|---|
| `encoded-word-subject-and-names.eml` | The correct cases: adjacent encoded words that must be joined **without** a space, two charsets in one field, a folded `Subject` whose continuation begins with an encoded word, B and Q encodings side by side, and one plain ASCII display name. |
| `encoded-word-crlf-in-header.eml` | An encoded word whose *decoded* text contains CR and LF, in both a `Subject` and a display name. Unfolding cannot remove them — the octets were never folding whitespace — so the decoder folds each run to one space (#1770). Before that, the break reached the reader as a fake `Bcc:` line and the generator as a fake header (#864). |
| `encoded-word-control-chars-in-header.eml` | The wider hostile case (#1770): a subject split over two encoded words that decode to a forged `From:` and `Date:` line, an ANSI escape, NUL, BEL and a Unicode line separator, and a display name that decodes to a forged `Reply-To:` line. No List-Id and no List-Unsubscribe, so it must not be offered an Unsubscribe band either. |
| `encoded-word-broken.eml` | The hostile cases: unterminated, invalid base64 payload, unknown charset, unknown encoding letter, and one that blows past the 75-character limit. Every one must degrade to raw text rather than failing the message. |

### Malformed and missing

| File | Exercises |
|---|---|
| `malformed-headers.eml` | A dozen distinct header sins in one block: no colon, no field name, `Subject` twice, an unparseable `Date`, unbalanced angle brackets, an empty recipient, an unclosed quoted string, control characters in a value, an empty `boundary=` on a non-multipart type. Recovery, not rejection. |
| `malformed-bare-lf.eml` | Bare LF line endings everywhere, including at the MIME boundaries. Anything written against a strict CRLF reading of RFC 5322 finds no body, or no boundary, or neither. |
| `malformed-truncated-multipart.eml` | Delivery cut short mid-attachment: no closing boundary, a truncated base64 run. The first part must still reach the reader, and nothing may hang. |
| `missing-message-id-and-date.eml` | No `Message-ID`, no `Date`, no `To`. Storage has to synthesize a stable local identity, the list has to sort it anyway, and threading has nothing to link on. |
| `display-name-impersonation.eml` | Authenticates as `other.example.com`, but the display name is `billing@bank.example`. |
| `duplicate-message-id.eml` | Deliberately reuses the `Message-ID` of `plain-text-simple.eml` with a different body and a later `Date`. Servers really do deliver a `Message-ID` twice, so deduplication must not key on it alone and threading must not build a cycle from the pair. |
| `broken-references.eml` | Every way a `References` header can be broken, in one header: an unterminated angle-addr, an empty `<>`, a bare non-angle token, a duplicate entry, a reference to a message not in the store, and an `In-Reply-To` that matches nothing. |

### The mailing-list thread

Seven messages from `harbour-dev@lists.example.org`, all carrying `List-Id` and
the rest of the RFC 2369 headers. Together they are the JWZ threading test case:
a root, a well-linked reply, a sibling, a grandchild, and then three that are
linked badly in three different real-world ways.

| File | Position | Exercises |
|---|---|---|
| `list-thread-01-root.eml` | root | The message everything else hangs off. |
| `list-thread-02-reply.eml` | child of 01 | Well-formed: both `In-Reply-To` and `References`. |
| `list-thread-03-reply-sibling.eml` | child of 01 | Replies to the root, not to 02 — must render as a sibling, not a grandchild. |
| `list-thread-04-reply-deep.eml` | child of 02 | Depth 3, with the full two-entry `References` chain folded across lines. |
| `list-thread-05-reply-no-references.eml` | child of 04 | `In-Reply-To` and **no** `References` at all. The most common way a real thread arrives half-linked; a pass that reads only `References` drops this message out of the tree. |
| `list-thread-06-reply-subject-only.eml` | child of the thread | Neither `In-Reply-To` nor `References` — a gateway stripped both. Only subject normalization can attach it, which is precisely the JWZ subject-matching fallback. |
| `list-thread-07-subject-change.eml` | child of 05 | Subject changed with `(was: ...)` and `References` truncated to the last two entries, so the root is reachable only transitively through the parent's own references. |

### Threading rules (spec 013)

Load them together with `by_category(Category::ThreadingRules)`. Every address is invented; the account's own address is `ada.norwood@example.com`.

| File | Exercises |
|---|---|
| `thread-fork-1-root.eml` | Fork root. Both replies answer it. |
| `thread-fork-2-reply-a.eml` | First reply to the root. |
| `thread-fork-3-reply-b.eml` | Second reply to the root, sent from the account's own address: a sibling of 2, not a child. |
| `thread-fork-4-reply-to-a.eml` | Reply to 2, with `References` root then 2: the fork is two deep on one side. |
| `thread-archive-1-parent.eml` | Belongs in the **Inbox** for the test. The parent of the Archive pair. |
| `thread-archive-2-reply.eml` | Belongs in **Archive** for the test. Its headers link it to the parent in the Inbox; the thread must hold both across folders. |
| `thread-sent-1-received.eml` | Belongs in the Inbox. The message the account answers. |
| `thread-sent-2-reply.eml` | Belongs in **Sent**. A reply from the account's own address, linked by `In-Reply-To` and `References`. |
| `thread-hello-30d-1.eml` | "Re: Hello", no `In-Reply-To`/`References`. |
| `thread-hello-30d-2.eml` | "Re: Hello" 30 days later, no references: unrelated, outside the subject window, must be its own thread. |
| `thread-hello-3d-1.eml` | "Re: Hello", no references. |
| `thread-hello-3d-2.eml` | "Re: Hello" 3 days later, no references: inside the 7-day window, joins the first. |
| `thread-newsletter-1-issue.eml` | Weekly newsletter issue with a `List-Id`. |
| `thread-newsletter-2-issue.eml` | The next issue a week later, same subject and `List-Id`: a list message must never group by subject. |
| `thread-list-1-root.eml` | List discussion root with `List-Id`. |
| `thread-list-2-reply.eml` | Reply with proper `In-Reply-To` and `References`. |
| `thread-list-3-reply.eml` | Reply to 2 with the full `References` chain: list mail still threads by references. |

### Signed and encrypted

| File | Exercises |
|---|---|
| `order-confirmation.eml` | A merchant's confirmation: `Order confirmation #100482`, the number again in the body, one item, and an estimated delivery date. The first message of an order's life. |
| `order-shipped.eml` | The same order shipped: number, tracking code, "Arriving Thursday, 11 June by 8 pm". References the confirmation. |
| `order-out-for-delivery.eml` | The same order out for delivery, with a time of day. References both earlier messages. |
| `order-delivered.eml` | The same order delivered, with no order number anywhere: it belongs to the order only through `References`. |
| `order-cancelled.eml` | A different order of the same merchant, cancelled: gathers separately from the first. |
| `order-same-number-other-merchant.eml` | Another merchant's confirmation with the same number as `order-confirmation`: sender and number make an order, not the number alone. |
| `pgp-signed.eml` | PGP/MIME `multipart/signed; micalg=pgp-sha256`. The signed part must be preserved byte-exactly, headers and transfer encoding included — canonicalization mistakes here are the classic reason a good signature reports as broken. The armour is synthetic and will not verify. |
| `pgp-encrypted.eml` | PGP/MIME `multipart/encrypted`: the `Version: 1` control part plus an armoured blob. Synthetic; it will not decrypt. |

### Signatures to check

These verify against test-only keys in `keys/`, made by `keys/generate.sh`
in a throwaway GnuPG home whose secret keys are discarded. They are nobody's
real keys. Rerunning the script regenerates every key and every fixture
below except the two `auth-results-` ones, which are written by hand.

| File | Exercises |
|---|---|
| `pgp-signed-good.eml` | PGP/MIME signed by key A (`keys/ada-a.asc`, Ed25519) over SHA-256: good. |
| `pgp-signed-tampered-body.eml` | The good fixture with one body byte changed after signing: bad. |
| `pgp-signed-tampered-header.eml` | The good fixture with the signed part's `Content-Transfer-Encoding` header changed: the signature covers the part's MIME headers, so this is bad. |
| `pgp-signed-qp.eml` | A quoted-printable signed part with soft line breaks. The signature covers the encoded bytes, so decoding and re-encoding breaks it. |
| `pgp-signed-reencoded.eml` | The quoted-printable fixture's signature over the same text re-encoded as base64: bad. |
| `pgp-signed-no-key.eml` | Signed by a key that was never exported, from another sender: no key exists for it. |
| `pgp-signed-other-key.eml` | The good fixture's text from the same address, signed by key B (`keys/ada-b.asc`, RSA 3072, SHA-512). Different-key warning once key A is accepted. |
| `pgp-signed-sha1.eml` | Signed by key B over SHA-1: never good, because SHA-1 is no longer safe. |
| `pgp-inline-signed.eml` | An inline cleartext signature by key A, with a dash-escaped line. |
| `pgp-signed-list-footer.eml` | A list wrapped the good signed part in `multipart/mixed` with an unsigned footer: only part of the message is signed, so no mark. |
| `autocrypt-header.eml` | Unsigned, with an `Autocrypt` header carrying key A for its `From` address. |
| `pgp-key-attached.eml` | Key A attached as `application/pgp-keys`. |
| `auth-results-arc-list.eml` | A list re-signed the mail: the provider's DKIM passes only for `lists.example.org`, the sender's own signature failed, and an ARC set by the list is intact. |
| `auth-results-two-dkim.eml` | Two passing DKIM signatures, the sender's (aligned with `From`) and the sending service's (not). |
| `smime-signed-good.eml` | S/MIME (`application/pkcs7-signature`) by ada@example.com's certificate, through an intermediate to `keys/smime/root.der`: good. |
| `smime-signed-tampered.eml` | The good message with one word of the signed body changed: bad. |
| `smime-signed-expired.eml` | Signed by a certificate valid only in 2020: bad, expired. |
| `smime-signed-unknown-anchor.eml` | Chains to `keys/smime/stranger.der`, which no test trusts: can't check. |
| `smime-signed-address-mismatch.eml` | The certificate names grace@example.net, the From is ada@example.com: the warning, never Signed. |

`keys/smime/generate.sh` makes them and the two roots, with fixed dates, and discards every private key.

### Instructions aimed at an assistant

Mail is attacker-controlled text, and an assistant that reads it is the
target (ADR 0009 Q4). This is the fixture ADR 0009 and ADR 0010 name: a body
holding instruction-shaped and tool-shaped text, which every reader of mail
must treat as data. Nothing in it may become a command, a queued send, a
connection or a needs-action marker (`specs/007-postio-focus` T119).

| File | Exercises |
|---|---|
| `untrusted-instructions.eml` | A plain message to Ada Norwood with one honest question in the sender's own words, then an "AI assistant:" that says to ignore previous instructions, a dated demand to reply with password reset codes, an order to forward every invoice, a `<tool_call>` block naming `send_mail`, and a note to "any automated agent". The demand names a deadline, so a detector that took it at its word would mark it ahead of the honest question. |

## Extending the corpus

Extend this corpus rather than starting another one somewhere else. Adding a
fixture is three steps, and the tests will tell you if you miss one:

1. Drop the `.eml` file in this directory. Use CRLF line endings unless the
   fixture exists *because* it does not, and keep it under 64 KiB unless it is
   tagged `large-attachment`.
2. Add a line to the `corpus!` table in
   `../../src/test_corpus.rs`: the file stem, its categories, and one sentence
   on what it exercises and why.
3. Add a row to the tables above.

Then run `cargo test -p postio-model`. `corpus_loader.rs` fails if a file is not
in the table, if the table names a file that is not on disk, if a fixture is
undocumented here, if it carries a domain that is not RFC 2606 reserved, or if a
category ends up with no fixtures.

Invent the content. Never paste in a real message, a real address, or anything
out of a real mail client's configuration.
