-- Payload ownership is independent of a mailbox occurrence. NULL identity
-- allocates independent content; only an adapter guarantee permits sharing.
CREATE TABLE message_contents (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    namespace TEXT,
    identity_key TEXT,
    body_text TEXT,
    body_html TEXT,
    body_headers TEXT,
    body_headers_truncated INTEGER NOT NULL DEFAULT 0,
    body_encoding_problems INTEGER NOT NULL DEFAULT 0,
    body_parsed_with INTEGER NOT NULL DEFAULT 0,
    body_line_count INTEGER,
    body_state TEXT NOT NULL DEFAULT 'headers_only',
    raw_blob_id TEXT,
    preview TEXT,
    content_type TEXT,
    text_part_id TEXT,
    text_part_headers TEXT,
    html_part_id TEXT,
    html_part_headers TEXT,
    text_is_flowed INTEGER NOT NULL DEFAULT 0,
    read_receipt_requested INTEGER NOT NULL DEFAULT 0,
    CHECK ((namespace IS NULL AND identity_key IS NULL) OR
           (namespace IS NOT NULL AND identity_key IS NOT NULL AND
            length(namespace) > 0 AND length(identity_key) > 0)),
    UNIQUE (account_id, namespace, identity_key)
);
CREATE INDEX idx_message_contents_raw_blob ON message_contents (raw_blob_id);

-- Cached MIME structure and blob keys survive the occurrence that fetched
-- them. The occurrence's attachment rows remain the reader/action projection.
CREATE TABLE message_content_parts (
    content_id INTEGER NOT NULL REFERENCES message_contents(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    filename TEXT,
    mime_type TEXT NOT NULL,
    size INTEGER NOT NULL,
    mime_content_id TEXT,
    disposition TEXT NOT NULL,
    disposition_raw TEXT,
    part_id TEXT,
    part_headers TEXT,
    blob_id TEXT,
    PRIMARY KEY (content_id, position)
);
CREATE INDEX idx_message_content_parts_blob ON message_content_parts (blob_id);

CREATE TABLE accounts (
    id                   INTEGER PRIMARY KEY AUTOINCREMENT,
    display_name         TEXT    NOT NULL,
    -- The account's primary address, verbatim, plus the display name it
    -- carried. Together these rebuild an `EmailAddress`.
    address              TEXT    NOT NULL,
    address_name         TEXT,
    incoming_host        TEXT    NOT NULL,
    incoming_port        INTEGER NOT NULL,
    incoming_security    TEXT    NOT NULL DEFAULT 'tls'
                                 CHECK (incoming_security IN ('none', 'starttls', 'tls')),
    incoming_username    TEXT    NOT NULL,
    outgoing_host        TEXT    NOT NULL,
    outgoing_port        INTEGER NOT NULL,
    outgoing_security    TEXT    NOT NULL DEFAULT 'starttls'
                                 CHECK (outgoing_security IN ('none', 'starttls', 'tls')),
    outgoing_username    TEXT    NOT NULL,
    auth_method          TEXT    NOT NULL DEFAULT 'password'
                                 CHECK (auth_method IN ('password', 'app_password',
                                                        'oauth2', 'xoauth2')),

    -- Which protocol family talks to this account. This names a backend, never
    -- a provider: providers are data, in the preset table.
    backend              TEXT    NOT NULL DEFAULT 'imap',
    -- Where this backend lives, whatever kind it is (#1278): JMAP's session
    -- resource for `backend = 'jmap'`, the tree on disk for
    -- `backend = 'maildir'`, and NULL for the backends that have neither.
    --
    -- One column rather than one per backend. A maildir account is nothing
    -- but a place -- the tree *is* the account -- and a maildir root stored
    -- in a field called `jmap_session_url` would be a lie every future
    -- reader has to work around.
    backend_location     TEXT,

    -- OAuth endpoints, from the provider preset table rather than from a
    -- constant in the code. Tokens themselves are in the keyring, never here.
    oauth_client_id      TEXT,
    oauth_token_url      TEXT,
    oauth_authorize_url  TEXT,
    oauth_scopes         TEXT,

    default_signature_id INTEGER REFERENCES signatures(id) ON DELETE SET NULL,
    -- Set while the account is being torn down, so a half-removed account is
    -- never offered as a live one.
    pending_deletion     INTEGER NOT NULL DEFAULT 0,
    enabled              INTEGER NOT NULL DEFAULT 1,
    created_at           INTEGER NOT NULL
, oauth_refresh_lifetime_days INTEGER, is_default INTEGER NOT NULL DEFAULT 0, max_message_size INTEGER);

CREATE TABLE addresses (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    -- The addr-spec as first seen, for display.
    address             TEXT    NOT NULL,
    -- Lowercased (`EmailAddress::normalized`), and the identity of the row.
    address_normalized  TEXT    NOT NULL,
    -- The person this address belongs to, or NULL. An address has at most
    -- one owner because this is a column (specs/005-contacts R1). NULL for
    -- the user's own addresses and for one only ever seen in a draft.
    contact_id          INTEGER REFERENCES contacts(id) ON DELETE SET NULL,
    -- What the user calls this address of a person.
    label               TEXT    CHECK (label IN ('work', 'personal', 'old')),
    -- When a delivery failure named this address.
    bounced_at          INTEGER
);

CREATE TABLE address_months (
    -- How many messages an address appeared on in each month, for a card's
    -- twelve-month strip (specs/011-focus-contacts S5). Per address, never
    -- per contact, so a merge or a split rewrites nothing; the month is
    -- `year * 12 + month - 1`. Kept beside the sighting.
    address_id  INTEGER NOT NULL REFERENCES addresses(id) ON DELETE CASCADE,
    month       INTEGER NOT NULL,
    n           INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (address_id, month)
);

CREATE TABLE address_recent (
    -- The newest fifty messages an address appeared on, so what is open
    -- between the user and a person is read over a bounded set of ids rather
    -- than over their mail (specs/011-focus-contacts S5). `direction` is
    -- `out` for a message the user sent to the address, else `in`.
    address_id  INTEGER NOT NULL REFERENCES addresses(id) ON DELETE CASCADE,
    message_id  INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    at          INTEGER NOT NULL,
    direction   TEXT    NOT NULL CHECK (direction IN ('in', 'out')),
    PRIMARY KEY (address_id, message_id)
);

CREATE TABLE attachments (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    message_id        INTEGER REFERENCES messages(id) ON DELETE CASCADE,
    -- An attachment added to a draft has no message yet; the model spells that
    -- `MessageId::UNASSIGNED`, storage spells it NULL.
    draft_id          INTEGER REFERENCES drafts(id) ON DELETE CASCADE,
    position          INTEGER NOT NULL DEFAULT 0,
    filename          TEXT,
    mime_type         TEXT    NOT NULL,
    size              INTEGER NOT NULL DEFAULT 0,
    content_id        TEXT,
    disposition       TEXT    NOT NULL DEFAULT 'attachment'
                              CHECK (disposition IN ('inline', 'attachment', 'other')),
    -- The verbatim disposition for `Disposition::Other`, so it round-trips.
    disposition_raw   TEXT,
    -- MIME part path within the message, e.g. `2.1`, for a lazy fetch.
    part_id           TEXT,
    -- The headers that part carried.
    part_headers      TEXT,
    -- Blob store key; NULL until the bytes have been downloaded. Payloads stay
    -- in the blob store: they are large, they stream, and the same PDF really
    -- does arrive five times.
    blob_id           TEXT,
    CHECK ((message_id IS NOT NULL) <> (draft_id IS NOT NULL)),
    CHECK (disposition <> 'other' OR disposition_raw IS NOT NULL)
);

-- A message whose body the server would not give up, remembered so a restart
-- does not walk into the same refusal again (#1918). `mod_seq` is the
-- message's as it stood: a row whose message has since changed no longer
-- matches and is ignored, so the server changing a message is what asks
-- again. The backfill's seeds skip a matching row; opening the message
-- never does.
CREATE TABLE body_failures (
    message_id  INTEGER PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE,
    mod_seq     INTEGER,
    failed_at   INTEGER NOT NULL
);

CREATE TABLE contact_join_candidates (
    -- A pair of addresses that may be one person: mail to one was answered
    -- from the other (specs/005-contacts R11). The lower id first, so a pair
    -- has one row.
    address_low   INTEGER NOT NULL REFERENCES addresses(id) ON DELETE CASCADE,
    address_high  INTEGER NOT NULL REFERENCES addresses(id) ON DELETE CASCADE,
    -- How many replies crossed between them.
    replies       INTEGER NOT NULL DEFAULT 1,
    PRIMARY KEY (address_low, address_high)
);

CREATE TABLE contact_join_dismissals (
    -- The user said these two are not the same person. Kept per address pair
    -- so it survives either side being joined to someone else: a suggestion
    -- between two people is hidden when any dismissed pair spans them.
    address_low   INTEGER NOT NULL REFERENCES addresses(id) ON DELETE CASCADE,
    address_high  INTEGER NOT NULL REFERENCES addresses(id) ON DELETE CASCADE,
    PRIMARY KEY (address_low, address_high)
);

CREATE TABLE contact_group_members (
    group_id   INTEGER NOT NULL REFERENCES contact_groups(id) ON DELETE CASCADE,
    contact_id INTEGER NOT NULL REFERENCES contacts(id) ON DELETE CASCADE,
    PRIMARY KEY (group_id, contact_id)
);

CREATE TABLE contact_counts (
    -- How many live people of each kind there are, and how many of them are
    -- saved: the Contacts tabs' counts and the footer, kept by triggers on
    -- `contacts` (ADR 0040) so a count is a read of a handful of rows.
    kind   TEXT    PRIMARY KEY,
    total  INTEGER NOT NULL DEFAULT 0,
    saved  INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE contact_groups (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    -- Shared across accounts, as people are. Unique ignoring case, so
    -- `group:<name>` names one group.
    name       TEXT    NOT NULL,
    -- vCard `KIND:group` UID, when the group came from or goes to a card.
    uid        TEXT,
    -- The whole group card as last imported, verbatim.
    vcard      TEXT,
    created_at INTEGER NOT NULL
);

CREATE TABLE contact_settings (
    -- What the user decided about a correspondent (specs/011-focus-contacts
    -- S3, ADR 0048). A person with nothing decided has no row.
    contact_id         INTEGER PRIMARY KEY REFERENCES contacts(id) ON DELETE CASCADE,
    -- Where their mail arrives; NULL is by the default rules. `blocked` moves
    -- it to the Blocked folder.
    arrival            TEXT    CHECK (arrival IN ('inbox', 'digest', 'filtered',
                                                  'blocked')),
    -- The digest `arrival = 'digest'` names, as a `[[focus.digests]]` rule
    -- with one `from:` query per address would write it. The name is the one
    -- the held mail and the deliveries are filed under.
    digest_name        TEXT,
    digest_cadence     TEXT,
    digest_day         TEXT,
    digest_at          TEXT,
    -- Marker kinds that are off: bit 1 questions, bit 2 to-dos.
    stop_markers       INTEGER NOT NULL DEFAULT 0,
    notify             INTEGER NOT NULL DEFAULT 0,
    -- How their HTML mail is always drawn: `app` or `paper`.
    html_treatment     TEXT    CHECK (html_treatment IN ('app', 'paper')),
    remind_days        INTEGER,
    archive_after_days INTEGER,
    -- "Ignore sender" (specs/011-focus-contacts S9): the new-sender popover is
    -- never offered for them again.
    ignored            INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE contact_details (
    -- A phone number or website of a person: one the signature parser found
    -- and the user added, or one they ignored so it is not offered again
    -- (specs/011-focus-contacts S9). What is merely seen in mail is not kept.
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    contact_id INTEGER NOT NULL REFERENCES contacts(id) ON DELETE CASCADE,
    kind       TEXT    NOT NULL CHECK (kind IN ('phone', 'url')),
    value      TEXT    NOT NULL,
    state      TEXT    NOT NULL CHECK (state IN ('added', 'ignored')),
    UNIQUE (contact_id, kind, value)
);

CREATE TABLE contact_evidence (
    -- What the body stage noticed in mail a person sent, kept so the review
    -- can find records that look like one person without reading mail again
    -- (specs/011-focus-contacts S10): the same signature (name, title and
    -- company, folded), a phone number, the address a `Resent-From`
    -- header named, or the card an import found them on together. A fact about the sender, never message content.
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    contact_id INTEGER NOT NULL REFERENCES contacts(id) ON DELETE CASCADE,
    kind       TEXT    NOT NULL CHECK (kind IN ('signature', 'phone', 'resent', 'card')),
    value      TEXT    NOT NULL,
    UNIQUE (contact_id, kind, value)
);
CREATE INDEX idx_contact_evidence_value ON contact_evidence (kind, value);

CREATE TABLE contact_sightings (
    -- What the mail says about one address in one account: evidence, so it
    -- stays with the address whoever the address belongs to, and never moves
    -- when people are joined or split (specs/005-contacts R2).
    address_id     INTEGER NOT NULL REFERENCES addresses(id) ON DELETE CASCADE,
    account_id     INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    -- Messages the address appeared on, once per message, on first insert.
    times_seen     INTEGER NOT NULL DEFAULT 0,
    last_seen_at   INTEGER,
    -- The display name the most recent of those messages carried.
    last_name      TEXT,
    -- Messages from one of this account's own addresses with this address
    -- in To, Cc or Bcc (R3).
    times_written  INTEGER NOT NULL DEFAULT 0,
    -- Messages from the address that have been read, kept in step by a
    -- trigger on `messages.seen` (specs/011-focus-contacts S5).
    seen_count     INTEGER NOT NULL DEFAULT 0,
    -- The only key. An index on `account_id` alone was tried and the planner
    -- chose it over this one for the per-message sighting lookup, walking an
    -- account's every sighting per correspondent
    -- (`threading_lookup_cost.rs`); deleting an account, its only reader, is
    -- rare enough to scan.
    PRIMARY KEY (address_id, account_id)
);

CREATE TABLE contact_suggestions (
    -- The four Suggestions switches (specs/011-focus-contacts D7). A switch
    -- with no row is at its own default, so a store that never touched
    -- Settings keeps none.
    name    TEXT PRIMARY KEY CHECK (name IN
              ('save_automatically', 'recognise_kinds', 'read_signatures', 'suggest_merges')),
    enabled INTEGER NOT NULL CHECK (enabled IN (0, 1))
);

CREATE TABLE contact_sync_links (
    -- A saved person and the address-book record they are the same person as
    -- (specs/011-focus-contacts S12), with the record's fields as of the last
    -- sync: what makes the next comparison three-way. One partner each way.
    contact_id   INTEGER PRIMARY KEY REFERENCES contacts(id) ON DELETE CASCADE,
    external_id  TEXT    NOT NULL UNIQUE,
    given        TEXT    NOT NULL,
    family       TEXT    NOT NULL,
    organization TEXT    NOT NULL,
    title        TEXT    NOT NULL,
    -- One per line.
    emails       TEXT    NOT NULL,
    phones       TEXT    NOT NULL
);

CREATE TABLE contact_terms (
    -- The filter index: one row per word a person can be found by -- of the
    -- name the user set, the organisation, the name the mail gave them, and
    -- each address whole, by local part, by domain and by their words (R5).
    -- A filter is a range over `term`, never a LIKE over everyone.
    term        TEXT    NOT NULL,
    contact_id  INTEGER NOT NULL REFERENCES contacts(id) ON DELETE CASCADE,
    PRIMARY KEY (term, contact_id)
);

CREATE TABLE contacts (
    -- A person: shared across accounts, owning one or more addresses through
    -- `addresses.contact_id` (specs/005-contacts).
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    -- The name the user set, or picked when joining people. Never written by
    -- sync, and never overwritten by a display name a later message carries.
    name                TEXT,
    organization        TEXT,
    note                TEXT,
    -- How the person first appeared. `mail` is the passive kind, collected
    -- from headers; the first edit or join promotes it to `user` in place.
    source              TEXT    NOT NULL DEFAULT 'mail'
                                CHECK (source IN ('mail', 'user', 'import')),
    -- Shown, deleted, or folded into another person by a join. An address is
    -- suppressed -- offered nowhere -- exactly when its owner is not `live`,
    -- so deleting keeps the person and new mail from them stays hidden (R4).
    state               TEXT    NOT NULL DEFAULT 'live'
                                CHECK (state IN ('live', 'deleted', 'merged')),
    -- The survivor, when `state = 'merged'`; kept so a join undoes exactly.
    merged_into         INTEGER REFERENCES contacts(id) ON DELETE SET NULL,
    -- The address offered first and written to by "write to"; one of the
    -- person's own.
    preferred_address   INTEGER REFERENCES addresses(id) ON DELETE SET NULL,
    -- The display name most recently seen on any of the person's addresses.
    seen_name           TEXT,
    -- The displayed name (the user's, else the mail's, else the preferred
    -- address), case-folded: what the list is ordered by.
    sort_key            TEXT    NOT NULL DEFAULT '',
    -- The displayed name, case-folded and whitespace-collapsed: two live
    -- people sharing one are suggested as possibly the same person (R11).
    name_key            TEXT    NOT NULL DEFAULT '',
    -- Aggregates over the person's addresses' sightings, kept in step on
    -- every recorded message so the list can order and filter people without
    -- adding them up. `written` > 0 puts the person in the default list.
    times_seen          INTEGER NOT NULL DEFAULT 0,
    last_seen_at        INTEGER,
    written             INTEGER NOT NULL DEFAULT 0,
    -- 1 when the person belongs in the Contacts list's default view: the user
    -- made or imported them, or has written to them (FR-005). Kept rather
    -- than derived because the view is an OR across two columns, which no
    -- index serves; with this, the default view is a prefix of one.
    listed              INTEGER NOT NULL DEFAULT 0,
    -- vCard identity, and the whole card as last imported, verbatim -- export
    -- edits the properties Postio models in place and leaves every other byte
    -- alone (R9). NULL for a person never imported.
    uid                 TEXT,
    vcard               TEXT,
    created_at          INTEGER NOT NULL,
    -- Also the vCard `REV`.
    updated_at          INTEGER NOT NULL,
    -- What sort of correspondent this is (specs/011-focus-contacts). Decided by
    -- the detector unless the user chose, and `kind_version` is the detector
    -- that decided, so a better one can re-decide every detected row.
    kind                TEXT    NOT NULL DEFAULT 'person'
                                CHECK (kind IN ('person', 'company', 'list',
                                                'newsletter', 'automated')),
    kind_source         TEXT    NOT NULL DEFAULT 'detected'
                                CHECK (kind_source IN ('detected', 'user')),
    kind_version        INTEGER NOT NULL DEFAULT 0,
    -- When the user saved this person; NULL for one only known from mail,
    -- however often they write. Not the same as `listed`.
    saved_at            INTEGER,
    -- "Ignore sender": when the user asked not to be shown this person.
    ignored_at          INTEGER,
    given_name          TEXT,
    family_name         TEXT,
    show_as             TEXT    NOT NULL DEFAULT 'full'
                                CHECK (show_as IN ('full', 'first', 'last_first', 'custom')),
    title               TEXT,
    -- Blob store key of a photo; local only.
    photo_blob_id       TEXT,
    -- A linked vault note, relative to the vault.
    note_path           TEXT,
    -- Bumped only when a field that syncs changes.
    sync_rev            INTEGER NOT NULL DEFAULT 0
);

-- Who the person has written to (spec 007): one row per address they have
-- sent mail to, in To, Cc or Bcc, maintained at local send and when a Sent
-- folder syncs. The filter's "you wrote to them" guard is one lookup here
-- (FR-111), and recipient completion's "wrote N times" (FR-052). The
-- sender's own addresses are never counted. Recomputed by a resync.
CREATE TABLE correspondents (
    address_id    INTEGER PRIMARY KEY REFERENCES addresses(id),
    -- Messages sent with this address in To, Cc or Bcc, each counted once.
    -- A send that failed takes its one back, so zero is possible, and means
    -- nobody was written to.
    sent_count    INTEGER NOT NULL,
    -- When the latest of them was sent.
    last_sent_at  INTEGER
);

CREATE TABLE cross_account_moves (
    id                   INTEGER PRIMARY KEY AUTOINCREMENT,
    source_message_id    INTEGER REFERENCES messages(id)  ON DELETE SET NULL,
    source_account_id    INTEGER REFERENCES accounts(id)  ON DELETE SET NULL,
    source_mailbox_id    INTEGER REFERENCES mailboxes(id) ON DELETE SET NULL,
    target_account_id    INTEGER REFERENCES accounts(id)  ON DELETE SET NULL,
    target_mailbox_id    INTEGER REFERENCES mailboxes(id) ON DELETE SET NULL,
    -- The provisional local row in the target account: local-first means the
    -- message appears there immediately, and the saga reconciles.
    target_message_id    INTEGER REFERENCES messages(id)  ON DELETE SET NULL,
    -- The raw RFC 5322 bytes to append, content-addressed. Held here as well
    -- as on the source row because phase 3 deletes that row, and the blob
    -- sweep's reference walk includes this column so the bytes survive the
    -- saga however the race with collection falls.
    raw_blob_id          TEXT,
    -- The Message-ID: phase 1's idempotency key and phase 2's fallback
    -- confirmation, on servers without UIDPLUS.
    rfc_message_id       TEXT,
    phase                TEXT    NOT NULL DEFAULT 'copying'
                                 CHECK (phase IN ('copying', 'unconfirmed', 'confirmed',
                                                  'done', 'aborted')),
    confirmed_uid        INTEGER,
    confirmed_remote_id  TEXT,
    created_at           INTEGER NOT NULL,
    updated_at           INTEGER NOT NULL
);

-- One delivery of a Focus digest (spec 007): what a `[[focus.digests]]`
-- rule held until it came due, surfaced as one row of Focus's inbox.
-- Lost on a resync like a snooze; the rules themselves live in config.toml.
CREATE TABLE digest_deliveries (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    -- The rule's `name` in `[[focus.digests]]`.
    rule                TEXT    NOT NULL,
    -- When it came due, and when Focus delivered it: later, if Focus was
    -- not running at the due time.
    due_at              INTEGER NOT NULL,
    delivered_at        INTEGER NOT NULL,
    -- Set by `⇧A`: the delivery's row leaves the inbox, and its holds no
    -- longer keep its mail out of it.
    archived_at         INTEGER,
    -- Milestone 2: the summary's statements and references as JSON, and
    -- when they were written; NULL until then.
    summary             TEXT,
    summary_written_at  INTEGER
);

-- Mail a digest rule holds back from Focus's inbox (spec 007, R13). While
-- its delivery is NULL or not archived, Focus's inbox leaves the message
-- out (`focus_excludes`); a release deletes the row and the message
-- rejoins. Search still finds held mail.
CREATE TABLE digest_holds (
    message_id   INTEGER PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE,
    rule         TEXT    NOT NULL,
    held_at      INTEGER NOT NULL,
    -- NULL while the rule's due time has not come.
    delivery_id  INTEGER REFERENCES digest_deliveries(id) ON DELETE SET NULL
);

CREATE TABLE "drafts" (
    id                      INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id              INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    -- NULL means the account's default identity.
    identity_id             INTEGER REFERENCES identities(id) ON DELETE SET NULL,
    kind                    TEXT    NOT NULL DEFAULT 'new'
                                    CHECK (kind IN ('new', 'reply', 'reply_all', 'forward')),
    in_reply_to_message_id  INTEGER REFERENCES messages(id) ON DELETE SET NULL,
    thread_id               INTEGER REFERENCES threads(id) ON DELETE SET NULL,
    -- The `messages` row this draft was synced back as, once it has one.
    message_id              INTEGER REFERENCES messages(id) ON DELETE SET NULL,
    subject                 TEXT    NOT NULL DEFAULT '',

    -- A draft's body is inline TEXT and uncompressed, unlike a message's, and
    -- for a different reason: autosave writes it on a keystroke. Compressing
    -- per keystroke would spend CPU on a few hundred bytes that are about to
    -- be overwritten. Do not unify these two without reading
    -- `repository/drafts.rs`.
    body_text               TEXT,
    body_html               TEXT,
    -- The Markdown typed in the terminal composer, exactly; NULL when a
    -- frontend that does not write Markdown saved the draft last.
    body_markdown           TEXT,

    state                   TEXT    NOT NULL DEFAULT 'editing'
                                    CHECK (state IN ('editing', 'queued', 'sending',
                                                     'sent', 'failed', 'unconfirmed')),
    -- Populated once the sync engine has appended the draft remotely.
    uid                     INTEGER,
    uid_validity            INTEGER,
    mod_seq                 INTEGER,
    remote_id               TEXT,
    created_at              INTEGER NOT NULL,
    updated_at              INTEGER NOT NULL,
    -- 0003's column. Named here so the rebuild carries it; see above.
    rfc_message_id          TEXT,

    -- The message a forward was made from (#1686): where a carried
    -- attachment whose bytes were never downloaded is fetched from at send
    -- time. Not `in_reply_to_message_id`, which decides threading headers a
    -- forward must not carry.
    forwarded_message_id    INTEGER REFERENCES messages(id) ON DELETE SET NULL,
    -- The labels chosen for the message (spec 007 US3), space-separated
    -- label ids: applied to its conversation when it is sent. A list column
    -- for `reference_ids`' reason -- only ever read and written whole, with
    -- the row -- and an id whose label has since been deleted is skipped
    -- when it is applied.
    label_ids               TEXT    NOT NULL DEFAULT '',
    -- The iCalendar answer an invitation's reply carries (spec 007 FR-102):
    -- a METHOD:REPLY object, sent as the text/calendar alternative beside
    -- the words. NULL for every draft a person writes.
    calendar_reply          TEXT,
    -- "Remind if no reply" (spec 007 US3, FR-044), in milliseconds: when
    -- the message is sent, its conversation gets a reminder due then. NULL
    -- when the draft asks for none.
    remind_at               INTEGER,
    -- Whether this draft is being written as rich text (#1271). Last, where
    -- the step from d8c1e5df's `ALTER TABLE ... ADD COLUMN` puts it, so a
    -- migrated store and a fresh one are shaped alike.
    --
    -- Not derived from `body_html`. `rich` used to mean "has an HTML part",
    -- which reads correctly right up to the moment somebody turns the switch
    -- off: the switch is on the *document*, so turning it off changes what
    -- will be built and must not throw the marks away in case it is turned
    -- back on. A derived flag cannot express "has marks, sending plain".
    rich                    INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE egress_log (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    at          INTEGER NOT NULL,
    -- 'model' is the person's own model runtime, on this computer (spec 007
    -- FR-168): every call Focus makes to it, by where and outcome.
    subsystem   TEXT    NOT NULL CHECK (subsystem IN ('imap', 'smtp', 'discovery', 'model', 'caldav')),
    -- NULL before an account exists: discovery during onboarding probes
    -- servers for an account not yet created.
    account_id  INTEGER REFERENCES accounts(id) ON DELETE SET NULL,
    host        TEXT    NOT NULL,
    port        INTEGER NOT NULL,
    outcome     TEXT    NOT NULL CHECK (outcome IN ('connected', 'failed'))
);

-- Why Focus filed a message out of the inbox (spec 007, FR-113): one
-- decision per message, from a vocabulary this CHECK keeps closed, and the
-- same six `postio_classify::ReasonKind` spells. Recomputable from the
-- message by the catch-up. Restoring it (`R`) keeps the row and marks it
-- `restored_at`: SC-012 measures filtering from the decisions and the
-- restores the store keeps, and undoing a restore puts back the reason it
-- had.
CREATE TABLE filter_decisions (
    message_id  INTEGER PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE,
    reason      TEXT    NOT NULL
                        CHECK (reason IN ('spam', 'promotion', 'notification',
                                          'receipt', 'shipping', 'social', 'chosen')),
    -- Shown after the reason, "notification · Forge": a sender's or a
    -- list's name, or NULL when there is none to show.
    source      TEXT,
    -- Which layer decided: the message's headers, the shipped senders
    -- table, the server's `$Junk`, the person's model (milestone 2), or the
    -- person's own choice on a contact (Filtered out).
    layer       TEXT    NOT NULL
                        CHECK (layer IN ('header', 'senders', 'server', 'model',
                                         'contact')),
    -- When. Local midnight bounds "filtered today".
    decided_at  INTEGER NOT NULL,
    -- When the person restored the message to the inbox (`R`, FR-116): it
    -- is no longer filtered, and a read of what is filtered leaves it out.
    restored_at INTEGER
);

-- Time-sensitive arrivals Focus files once the time comes (FR-112): a
-- delivery, a booking, a sign-in code stays in the inbox until `due_at`.
-- Read by `due_at`; a row goes when its message is filed or is not filed.
CREATE TABLE filing_waits (
    message_id  INTEGER PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE,
    due_at      INTEGER NOT NULL
);

-- New mail the rules left in the inbox, waiting for the person's model
-- (spec 018 C8) when its filing switch is on. A background pass asks the
-- model with every guard and rule applied again, so a row only says
-- "ask", never "file"; it goes once asked, or with its message.
CREATE TABLE filing_model_queue (
    message_id  INTEGER PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE,
    queued_at   INTEGER NOT NULL
);
CREATE INDEX idx_filing_model_queue_at ON filing_model_queue (queued_at);

-- Mail the background pass has looked at for one watch (spec 018 slice K),
-- so it is asked once. Gone with its message.
CREATE TABLE watch_checked (
    message_id  INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    watch       TEXT    NOT NULL CHECK (watch IN ('follow_up', 'scam', 'gist')),
    checked_at  INTEGER NOT NULL,
    PRIMARY KEY (message_id, watch)
);

-- A line on a message that asks for a password, a payment or haste, from a
-- sender the person never wrote to (C10). It warns and never files, hides or
-- calls anything safe; dismissing it is kept as the person's answer.
CREATE TABLE message_warnings (
    message_id    INTEGER PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE,
    quote         TEXT    NOT NULL,
    warned_at     INTEGER NOT NULL,
    dismissed_at  INTEGER
);

-- The one line a long message is read as (C3), with the passage of the
-- message it points into.
CREATE TABLE message_gists (
    message_id  INTEGER PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE,
    gist        TEXT    NOT NULL,
    quote       TEXT    NOT NULL,
    made_at     INTEGER NOT NULL
);

-- What Focus has classified (spec 007): one record per message and stage,
-- at the version of the classifier that did it. The catch-up at Focus's
-- start reads the rows with none at the current version, newest first
-- (FR-141), so a newer classifier makes every one of them due again.
-- Recomputed by a resync, like the markers and decisions it leads to.
CREATE TABLE focus_classified (
    message_id  INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    -- 'filing': as the mail was filed, or caught up for mail another app
    -- filed; 'body': the body stage, once the body is here.
    stage       TEXT    NOT NULL CHECK (stage IN ('filing', 'body')),
    version     INTEGER NOT NULL,
    PRIMARY KEY (message_id, stage)
);

CREATE TABLE identities (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id        INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    display_name      TEXT    NOT NULL,
    address           TEXT    NOT NULL,
    address_name      TEXT,
    reply_to_address  TEXT,
    reply_to_name     TEXT,
    signature_text    TEXT,
    signature_html    TEXT,
    is_default        INTEGER NOT NULL DEFAULT 0,
    -- Preserves the order of `Account::identities`, which the picker shows.
    position          INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE labels (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id  INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    name        TEXT    NOT NULL,
    -- Optional hex colour, e.g. `#5980a6`.
    color       TEXT
);

CREATE TABLE mailbox_role_refusals (
    account_id  INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    role        TEXT    NOT NULL
                        CHECK (role IN ('archive', 'sent', 'drafts', 'trash', 'junk')),
    -- When the server said no. A refusal does not expire on its own: nothing
    -- about waiting makes a permission change, and a retry that happens
    -- because enough time passed is the loop this table exists to stop.
    refused_at  INTEGER NOT NULL,
    -- What the server said, verbatim, for the settings pane to show.
    reason      TEXT    NOT NULL,
    PRIMARY KEY (account_id, role)
);

CREATE TABLE mailbox_roles (
    account_id  INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    role        TEXT    NOT NULL
                        CHECK (role IN ('archive', 'sent', 'drafts', 'trash', 'junk')),
    path        TEXT    NOT NULL CHECK (length(path) > 0),
    updated_at  INTEGER NOT NULL,
    PRIMARY KEY (account_id, role)
);

CREATE TABLE mailboxes (
    id                 INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id         INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    parent_id          INTEGER REFERENCES mailboxes(id) ON DELETE SET NULL,
    name               TEXT    NOT NULL,
    path               TEXT    NOT NULL,
    -- The server's hierarchy delimiter, a single character, or NULL for a flat
    -- namespace.
    delimiter          TEXT    CHECK (delimiter IS NULL OR length(delimiter) = 1),
    role               TEXT    NOT NULL DEFAULT 'regular'
                               CHECK (role IN ('inbox', 'archive', 'sent', 'drafts',
                                               'trash', 'junk', 'flagged', 'regular')),
    selectable         INTEGER NOT NULL DEFAULT 1,
    subscribed         INTEGER NOT NULL DEFAULT 1,
    -- Cached counts, so the sidebar never counts rows. Maintained by the
    -- triggers at the foot of this file.
    total_count        INTEGER NOT NULL DEFAULT 0,
    unread_count       INTEGER NOT NULL DEFAULT 0,
    flagged_count      INTEGER NOT NULL DEFAULT 0,
    snoozed_count      INTEGER NOT NULL DEFAULT 0,
    -- Visible messages whose body is not here yet (`body_state` not_fetched
    -- or headers_only). What a search asks to say whether its corpus is
    -- complete: `body_state` is in no index, so the question was a walk of
    -- every message once backfill had finished (#1612). Snoozing does not
    -- matter to it: a snoozed message is still searched.
    bodies_owed        INTEGER NOT NULL DEFAULT 0,
    -- A mailbox the user has told the backfill to leave alone (ADR 0016).
    backfill_excluded  INTEGER NOT NULL DEFAULT 0,
    signature_id       INTEGER REFERENCES signatures(id) ON DELETE SET NULL,
    last_synced_at     INTEGER,
    -- Created here and not yet on the server (ADR 0050): discovery must not
    -- retire it, and a move into it waits for its create.
    pending_create     INTEGER NOT NULL DEFAULT 0,
    -- The path the server still has while a rename is queued (ADR 0050):
    -- discovery matches the folder by it until the rename lands.
    pending_rename     TEXT,
    -- Hidden until the server agrees it is gone (ADR 0050).
    pending_delete     INTEGER NOT NULL DEFAULT 0
);

-- Focus's markers (spec 007): what a conversation's row calls out, at most
-- one per message. Written by Focus's body task; read with a Focus page in
-- one batched statement, so drawing a row reads no body. Recomputable from
-- the message, except a dismissal, which a resync forgets like a snooze.
CREATE TABLE markers (
    message_id       INTEGER PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE,
    -- What the row calls out. `no_reply` is a fired reminder's.
    kind             TEXT    NOT NULL
                             CHECK (kind IN ('invite', 'question', 'todo', 'no_reply')),
    -- What made it: a calendar part, the built-in detector, the person's
    -- own model, a reminder, or the notice patterns for automated mail.
    source           TEXT    NOT NULL
                             CHECK (source IN ('calendar', 'detector', 'model', 'notice',
                                               'reminder')),
    -- Character offsets of the sentence in the message's own text; NULL for
    -- an invitation or a reminder.
    span_start       INTEGER,
    span_end         INTEGER,
    -- The sentence, verbatim, at most 200 characters; NULL for an invitation.
    excerpt          TEXT,
    -- An invitation's event, UTC milliseconds.
    starts_at        INTEGER,
    ends_at          INTEGER,
    -- A to-do's due date; for `no_reply`, the day the reminder was set.
    due_at           INTEGER,
    -- The invitation's iTIP identity: which later REQUEST or CANCEL
    -- replaces this marker (research R9).
    invite_uid       TEXT,
    invite_sequence  INTEGER,
    invite_stamp     INTEGER,
    invite_state     TEXT    CHECK (invite_state IN ('open', 'cancelled', 'past')),
    -- How the person answered; the `-ing` two last while the reply's window
    -- is open.
    answer           TEXT    CHECK (answer IN ('accepting', 'accepted',
                                               'declining', 'declined',
                                               'tentative_pending', 'tentative')),
    -- While an answer's reply waits out its window in the outbox, when the
    -- window closes (research R9): Focus's due timer then makes the answer
    -- final. NULL otherwise.
    answer_until     INTEGER,
    -- When the person dismissed it. It never returns on this message.
    dismissed_at     INTEGER,
    -- An update moved the event the person had answered: where it was.
    moved_from       INTEGER
);

-- What the person's embedding model made of a message, as `vector8`
-- (specs/018-ai-assistance R3). Deleted with the switch or when the model
-- changes, so every row is of the model the settings name.
CREATE TABLE message_embeddings (
    message_id  INTEGER PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE,
    model       TEXT NOT NULL,
    embedding   BLOB NOT NULL
);

CREATE TABLE message_labels (
    message_id  INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    label_id    INTEGER NOT NULL REFERENCES labels(id) ON DELETE CASCADE,
    PRIMARY KEY (message_id, label_id)
);

CREATE TABLE messages (
    id                      INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id              INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    mailbox_id              INTEGER NOT NULL REFERENCES mailboxes(id) ON DELETE CASCADE,
    thread_id               INTEGER REFERENCES threads(id) ON DELETE SET NULL,

    -- RFC 5322 identity. Normalized by `RfcMessageId`: trimmed and always
    -- angle-bracketed, so lookups match without further munging.
    rfc_message_id          TEXT,
    in_reply_to             TEXT,
    -- `References`, oldest ancestor first, space separated. A list column
    -- rather than a join table: it is only ever read whole, by the threading
    -- pass, and never searched.
    reference_ids           TEXT    NOT NULL DEFAULT '',

    subject                 TEXT,
    -- `Subject` with Re:/Fwd: prefixes stripped, for subject-based threading.
    normalized_subject      TEXT,
    -- The `Date` header, as claimed by the sender; may be absent or a lie.
    date                    INTEGER,
    -- When the server received it. Always known, and what the query views,
    -- search and a conversation's own chronology are ordered by.
    received_at             INTEGER NOT NULL,
    -- The message's place in a folder's lists (spec 007, research R7):
    -- `received_at` when it is filed, and the wake time when a snooze wakes,
    -- so a woken message comes back at the top. The folder and conversation
    -- lists, their seek marks and their indexes order by it. A write that
    -- moves `received_at` later -- a draft's re-save -- takes it along; an
    -- earlier one leaves it where it is.
    sort_at                 INTEGER NOT NULL,
    -- `List-Id`, for the mailing-list filters.
    list_id                 TEXT,
    -- What `List-Unsubscribe`, `Precedence` and `Auto-Submitted` say (spec
    -- 007, research R8): headers promoted from the body-time header index
    -- (ADR 0025) so Focus's filing pass knows them at arrival. NULL while
    -- not known: an incremental sync asks for them, a first sync does not,
    -- and the body's own headers fill them otherwise. A write that does not
    -- know them never erases what one did.
    --
    -- `unsubscribe_offered`: 0 or 1, whether it carries `List-Unsubscribe`.
    -- `automation`: a bitmask, 1 `Precedence: bulk`, 2 `list`, 4 `junk`,
    -- 8 `Auto-Submitted: auto-generated` (or any value but `no` and
    -- `auto-replied`), 16 `auto-replied`. `is:bulk` answers from the first
    -- and bits 1-4, `is:automated` from bits 8 and 16.
    unsubscribe_offered     INTEGER,
    automation              INTEGER,
    -- The top-level `Content-Type`.
    content_type            TEXT,

    -- A short plain-text snippet for the list.
    preview                 TEXT,
    size                    INTEGER NOT NULL DEFAULT 0,

    -- Canonical flag spellings, space separated, in `FlagSet` order and with
    -- `\Recent` already stripped (`FlagSet::persistable`).
    flags                   TEXT    NOT NULL DEFAULT '',
    -- Denormalized from `flags` so the list and its filters never parse a
    -- string. Repositories write both in the same statement.
    seen                    INTEGER NOT NULL DEFAULT 0,
    flagged                 INTEGER NOT NULL DEFAULT 0,
    answered                INTEGER NOT NULL DEFAULT 0,
    draft                   INTEGER NOT NULL DEFAULT 0,
    -- The IMAP `\Deleted` flag (marked for expunge on the server). Postio's own
    -- local delete is `deleted_locally`.
    deleted                 INTEGER NOT NULL DEFAULT 0,
    has_attachments         INTEGER NOT NULL DEFAULT 0,
    -- Hidden until this time, and counted as snoozed rather than as unread.
    snoozed_until           INTEGER,
    -- Whether the sender asked to be told the message was opened. Postio never
    -- answers one automatically (PRODUCT.md §9); this column is what the
    -- reader shows a notice for.
    read_receipt_requested  INTEGER NOT NULL DEFAULT 0,

    -- Server identifiers. Protocol-neutral: IMAP fills the first three, another
    -- backend may fill only `remote_id`. A `uid` is meaningless without the
    -- `uid_validity` it was seen under.
    uid                     INTEGER,
    uid_validity            INTEGER,
    mod_seq                 INTEGER,
    remote_id               TEXT,

    -- Local synchronization state. These are what tell the sync engine the
    -- local row is ahead of the server.
    body_state              TEXT    NOT NULL DEFAULT 'not_fetched'
                                    CHECK (body_state IN ('not_fetched', 'headers_only',
                                                          'partial', 'full')),
    flags_dirty             INTEGER NOT NULL DEFAULT 0,
    has_pending_operations  INTEGER NOT NULL DEFAULT 0,
    -- Hidden locally pending a remote delete or move; the list filters on this.
    deleted_locally         INTEGER NOT NULL DEFAULT 0,
    last_synced_at          INTEGER,

    -- Outbound state, for a message this client is sending rather than one it
    -- received. NULL for everything that arrived.
    send_state              TEXT
                                    CHECK (send_state IS NULL
                                           OR send_state IN ('editing', 'queued', 'sending',
                                                             'sent', 'failed', 'unconfirmed')),
    send_at                 INTEGER,

    -- Large decoded bodies and the header block live in message_contents.
    -- These small fields are the mailbox list's bounded read projection.
    -- Whether `body_text` uses RFC 3676 format=flowed.
    text_is_flowed          INTEGER NOT NULL DEFAULT 0,
    -- Whether `body_headers` was cut at the header-block limit.
    body_headers_truncated  INTEGER NOT NULL DEFAULT 0,
    -- Whether decoding the body hit a charset or transfer-encoding problem the
    -- reader should disclose rather than hide.
    body_encoding_problems  INTEGER NOT NULL DEFAULT 0,
    -- Which parser wrote `body_text`/`body_html`
    -- (`postio_model::mime::PARSER_VERSION`). A body is fetched once and the
    -- raw bytes are not kept, so a parser fix cannot reach a stored body by
    -- re-parsing it; what it can do is fetch again the rows it got wrong.
    -- A row below the current version that carried the caveat is a backfill
    -- candidate once more (an empty body from a failed decode carries it
    -- too). Zero is "a parser before this column existed".
    body_parsed_with        INTEGER NOT NULL DEFAULT 0,
    -- Lines in `body_text`, for the reader's "show more" threshold, so that
    -- decision never loads the body.
    body_line_count         INTEGER,

    -- The raw RFC 5322 source, in the content-addressed blob store. Bodies are
    -- not there: the blob store holds attachments and raw messages, which are
    -- large, stream, and are worth deduplicating. Bodies are none of those
    -- (ADR 0020).
    raw_blob_id             TEXT,

    -- Where the text and HTML parts sit in the MIME structure, and the headers
    -- those parts carried, so a part can be refetched by path.
    text_part_id            TEXT,
    text_part_headers       TEXT,
    html_part_id            TEXT,
    html_part_headers       TEXT,
    -- The immutable payload this occurrence shows (ADR 0046): its decoded
    -- body, header block and MIME parts live on `message_contents`, shared
    -- by every occurrence a backend names as the same message. Appended
    -- last because the content-ownership migration adds them with
    -- `ALTER TABLE`, and a fresh store has to be shaped as a migrated one.
    content_id              INTEGER REFERENCES message_contents(id) ON DELETE CASCADE,
    -- The backend's native identity for that payload (a JMAP blob, a Gmail
    -- message id); NULL for IMAP and Maildir, whose occurrences never share.
    content_namespace       TEXT,
    content_key             TEXT,
    -- Whether the content holds a header block, kept here so the header
    -- backfill can find what still needs one without reading contents.
    body_has_headers        INTEGER NOT NULL DEFAULT 0,
    -- What a search walk reads of each matched message besides its own
    -- columns (spec 010 D30), kept by the triggers in `walk-columns.sql`
    -- so the walk reads three columns instead of three lookups a row.
    -- `people_ids`: the address ids of its From, To, Cc and Bcc rows,
    -- comma-separated, a From negated -- exactly the `group_concat` the
    -- lookup made, so the reader parses what it always parsed; NULL with
    -- nobody. `label_ids`: its labels' ids, the same way. Neither has an
    -- order. `attachment_count`: its `attachments` rows.
    people_ids              TEXT,
    label_ids               TEXT,
    attachment_count        INTEGER NOT NULL DEFAULT 0,
    -- What its `attachments` rows weigh, and the part of that with no blob
    -- here yet, kept by the triggers in `footprint.sql` so an account's
    -- weight is a maintained row rather than a walk of its mail (#1508).
    attachment_bytes            INTEGER NOT NULL DEFAULT 0,
    attachment_bytes_unfetched  INTEGER NOT NULL DEFAULT 0,
    -- The sender's own words, cut to a line: what a child row of a thread
    -- shows (spec 013, research R5). NULL until the body is local; '' when
    -- the message is all quote.
    own_line                    TEXT
);

-- The body folded for the full-text index, one row per indexed message.
--
-- A sibling of `messages` rather than a column on it, and the reason is
-- write cost: the body index is a `USING fts` index, and the engine merges
-- tantivy segments on **any** write to the table the index is on. With the
-- index on `messages` a header sync -- which never touches a body -- paid
-- whatever merge the body backfill had made due, measured at 14.6 ms mean
-- and 529 ms worst per header insert against 2.9 ms / 77 ms without
-- (`examples/fts_write_cost.rs`). Moving `body_search` here leaves writes to
-- `messages` -- header syncs, flag flips, moves -- clear of the body index,
-- which now only merges when a body is actually written. This is the same
-- shape `search_documents` already uses for the metadata index, for a
-- gentler version of the same reason.
--
-- Not the body. `body_text` -- what the reader displays -- stays a row in
-- `messages` (ADR 0020, rows not files, is untouched). This is the derived,
-- folded, never-displayed copy the index reads: the engine's tokenizer
-- lowercases and does not strip diacritics, so `postio_model::fold` folds it
-- on the way in and the query path applies the identical fold, both or
-- neither (`café` and `cafe` stop meeting otherwise).
--
-- A row's *presence* is the record that the message was indexed:
-- `messages_missing_body_text` asks for messages with no row here, and
-- `index_body` writes an empty-string row for an attachment-only message so
-- it is not re-selected for ever (#500). The `messages_body_fts` index over
-- `body_search` is created by `postio-index`, which owns the search indexes;
-- the table is here because it hangs off `messages`.
CREATE TABLE message_search_bodies (
    content_id  INTEGER PRIMARY KEY REFERENCES message_contents(id) ON DELETE CASCADE,
    body_search TEXT NOT NULL
);

CREATE TABLE operation_queue (
    id                   INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id           INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    op_type              TEXT    NOT NULL,
    target_kind          TEXT    NOT NULL DEFAULT 'message'
                                 CHECK (target_kind IN ('message', 'thread', 'mailbox',
                                                        'draft', 'account')),
    target_id            INTEGER,
    mailbox_id           INTEGER REFERENCES mailboxes(id) ON DELETE CASCADE,
    -- JSON arguments for the operation.
    payload              TEXT    NOT NULL DEFAULT '{}',
    -- JSON for the operation that undoes this one, so undo reuses this path.
    inverse              TEXT,
    -- The server identity the target had when the operation was enqueued. The
    -- local row may be gone or renumbered by the time this drains.
    source_uid           INTEGER,
    source_uid_validity  INTEGER,
    source_remote_id     TEXT,
    state                TEXT    NOT NULL DEFAULT 'pending'
                                 CHECK (state IN ('pending', 'in_flight', 'done', 'failed')),
    attempts             INTEGER NOT NULL DEFAULT 0,
    last_error           TEXT,
    -- Backoff: the drainer skips rows until this time.
    next_attempt_at      INTEGER,
    created_at           INTEGER NOT NULL,
    updated_at           INTEGER NOT NULL
);

CREATE TABLE proposals (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id      INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    query           TEXT    NOT NULL,
    proposed_count  INTEGER NOT NULL,
    created_at      INTEGER NOT NULL,
    state           TEXT    NOT NULL DEFAULT 'waiting'
                            CHECK (state IN ('waiting', 'accepted', 'dismissed'))
);

CREATE TABLE recipients (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    message_id  INTEGER REFERENCES messages(id) ON DELETE CASCADE,
    draft_id    INTEGER REFERENCES drafts(id) ON DELETE CASCADE,
    kind        TEXT    NOT NULL
                        CHECK (kind IN ('from', 'sender', 'reply_to',
                                        'to', 'cc', 'bcc')),
    position    INTEGER NOT NULL DEFAULT 0,
    -- The display name as this header carried it; per-message, so not shared.
    name        TEXT,
    address_id  INTEGER NOT NULL REFERENCES addresses(id),
    CHECK ((message_id IS NOT NULL) <> (draft_id IS NOT NULL))
);

-- The searches a person ran (spec 010 D16): the results view opened, a hit
-- opened from the dropdown, or a saved search run. Never each keystroke. The
-- last 20 distinct queries are kept; older rows are deleted on insert.
CREATE TABLE recent_searches (
    -- Exactly as run: the one query language.
    query        TEXT    PRIMARY KEY,
    -- UTC ms.
    last_run_at  INTEGER NOT NULL,
    -- Conversations, as the footer said.
    hits         INTEGER NOT NULL,
    -- 1 when that search stopped at its walk's cap, so `hits` is a floor
    -- and the Recent row says "5,000+ results" (spec 010 D30).
    capped       INTEGER NOT NULL DEFAULT 0
);

-- A reminder to follow up (spec 007 US5, research R7): when nobody but the
-- person has written in the conversation by `due_at`, the conversation
-- comes back to the top of Focus's inbox, marked "No reply since" the day
-- the reminder was set. Set and cleared by `remind_if_no_reply`, fired by
-- Focus's due timer, and lost on a resync, like a snooze: the person's
-- intent, but a short-lived one.
CREATE TABLE reminders (
    id                 INTEGER PRIMARY KEY AUTOINCREMENT,
    -- The conversation. Not a foreign key: a threading pass may renumber
    -- conversations, and a message's own `thread_id` is not one either.
    thread_id          INTEGER NOT NULL,
    -- The message it was set on: the one the person waits on a reply to.
    anchor_message_id  INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    set_at             INTEGER NOT NULL,
    due_at             INTEGER NOT NULL,
    -- When the due timer found no reply by `due_at`, and surfaced it.
    fired_at           INTEGER,
    -- When a message from somebody else arrived in the conversation before
    -- it fired: a reply cancels it (FR-044).
    cancelled_at       INTEGER,
    -- When a surfaced reminder stopped standing: a reply came after all.
    settled_at         INTEGER
);

-- Per saved search, the newest message the person has seen its results up
-- to (spec 010 D15); the badge counts matches received after it. Keyed by
-- the `[saved_searches.<key>]` identity in `config.toml`, so a row whose
-- saved search was deleted is an orphan that `forget_seen_except` removes.
CREATE TABLE saved_search_seen (
    key         TEXT    PRIMARY KEY,
    -- UTC ms, a `received_at`.
    seen_up_to  INTEGER NOT NULL
);

CREATE TABLE settings (
    key         TEXT    NOT NULL,
    -- NULL scopes the setting globally; otherwise it is per account.
    account_id  INTEGER REFERENCES accounts(id) ON DELETE CASCADE,
    -- JSON, so a setting can be richer than a scalar without a migration.
    value       TEXT    NOT NULL,
    updated_at  INTEGER NOT NULL
);

CREATE TABLE signatures (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id  INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    -- What the composer's picker shows. Unique per account so the picker
    -- never offers two entries a person cannot tell apart.
    name        TEXT    NOT NULL,
    text        TEXT    NOT NULL,
    html        TEXT,
    -- Preserves the order the picker lists them in.
    position    INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE sync_state (
    mailbox_id         INTEGER PRIMARY KEY REFERENCES mailboxes(id) ON DELETE CASCADE,
    account_id         INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    -- Generation of the UID space. A change invalidates every cached UID and
    -- forces a full resync of this mailbox.
    uid_validity       INTEGER,
    -- The UID the server said it will assign next.
    uid_next           INTEGER,
    -- Highest MODSEQ seen, for QRESYNC incremental resync.
    highest_mod_seq    INTEGER,
    last_full_sync_at  INTEGER,
    last_seen_at       INTEGER,
    -- Resync passes since this mailbox's flags were last read in full (#1915):
    -- what decides when a server whose change feed cannot be believed is next
    -- swept. Counted by the sync engine; reset by a sweep or an enumeration.
    passes_since_flag_sweep INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE thread_links (
    account_id     INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    -- The *folded* key (`RfcMessageId::folded`): trimmed, angle-bracketed
    -- and lowercased, so binary equality is the type's own case-insensitive
    -- identity and a plain index serves it (#1587). The wire-facing columns
    -- on `messages` keep original case; this table never reaches the wire.
    rfc_message_id TEXT    NOT NULL,
    thread_id      INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
    PRIMARY KEY (account_id, rfc_message_id)
);

-- A thread the person muted: new replies are archived on arrival (spec 013
-- FR-012). Keyed by a folded Message-ID the thread claims, so it survives
-- merges and the renumbering a rethread does (research R3): a thread is
-- muted when any of its `thread_links` claims is here.
CREATE TABLE thread_mutes (
    account_id     INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    rfc_message_id TEXT    NOT NULL,
    muted_at       INTEGER NOT NULL,
    replies_since  INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (account_id, rfc_message_id)
);

-- A message the person split into its own thread, with the replies to it
-- (FR-007). Later mail that names it joins the split thread, never merges.
CREATE TABLE thread_splits (
    account_id     INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    rfc_message_id TEXT    NOT NULL,
    split_at       INTEGER NOT NULL,
    PRIMARY KEY (account_id, rfc_message_id)
);

CREATE TABLE thread_summaries (
    thread_id         INTEGER PRIMARY KEY REFERENCES threads(id) ON DELETE CASCADE,
    newest_message_id INTEGER NOT NULL,
    model             TEXT    NOT NULL,
    statements        TEXT    NOT NULL,
    written_at        INTEGER NOT NULL
);

CREATE TABLE threads (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id       INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    -- Normalized subject of the root message (`normalize_subject`).
    subject          TEXT,
    message_count    INTEGER NOT NULL DEFAULT 0,
    unread_count     INTEGER NOT NULL DEFAULT 0,
    has_attachments  INTEGER NOT NULL DEFAULT 0,
    is_flagged       INTEGER NOT NULL DEFAULT 0,
    first_at         INTEGER NOT NULL DEFAULT 0,
    last_at          INTEGER NOT NULL DEFAULT 0,
    kept_count       INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE unsubscribe_activations (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id      INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    list_identifier TEXT    NOT NULL,
    activated_at    INTEGER NOT NULL
);

CREATE UNIQUE INDEX idx_addresses_normalized ON addresses (address_normalized);

CREATE INDEX idx_attachments_blob ON attachments (blob_id);

CREATE INDEX idx_attachments_draft
    ON attachments (draft_id, position);

CREATE INDEX idx_attachments_filename ON attachments (filename);

CREATE INDEX idx_attachments_message ON attachments (message_id, position);

CREATE INDEX idx_address_recent_newest ON address_recent (address_id, at DESC, message_id DESC);

CREATE INDEX idx_addresses_contact ON addresses (contact_id);

CREATE UNIQUE INDEX idx_contact_groups_name ON contact_groups (name COLLATE NOCASE);

CREATE INDEX idx_contact_group_members_contact ON contact_group_members (contact_id);

CREATE INDEX idx_contact_terms_contact ON contact_terms (contact_id);

-- The Contacts list's default view: people the user made, imported or has
-- written to, by name, paged by keyset on (sort_key, id).
CREATE INDEX idx_contacts_list_default ON contacts (state, listed, sort_key, id);

-- The everyone and Deleted views: every person in one state, by name.
CREATE INDEX idx_contacts_list ON contacts (state, sort_key, id);

-- Completion's order, for live people: the address book above the mail,
-- then recency, then frequency. The band is an expression, and the planner
-- only reads an expression index through the identical expression, so the
-- repository spells its ORDER BY exactly this way.
CREATE INDEX idx_contacts_rank ON contacts (
    state,
    (CASE WHEN source = 'mail' THEN 1 ELSE 0 END),
    last_seen_at DESC,
    times_seen DESC,
    id
);

CREATE INDEX idx_contacts_kind_list ON contacts (state, kind, sort_key, id);

CREATE INDEX idx_contacts_saved ON contacts (saved_at, kind, written);

CREATE INDEX idx_contacts_kind_pending ON contacts (state, kind_source, kind_version);

CREATE INDEX idx_contacts_name_key ON contacts (state, name_key);

CREATE INDEX idx_cross_account_moves_phase ON cross_account_moves (phase);

-- The deliveries not yet archived: the digest rows of Focus's inbox.
CREATE INDEX idx_digest_deliveries_open ON digest_deliveries (archived_at);

CREATE INDEX idx_digest_holds_delivery ON digest_holds (delivery_id);

CREATE INDEX idx_digest_holds_rule ON digest_holds (rule, delivery_id);

CREATE INDEX idx_drafts_account_updated ON drafts (account_id, updated_at DESC);

CREATE INDEX idx_drafts_message ON drafts (message_id);

CREATE INDEX idx_drafts_state ON drafts (state, updated_at);

CREATE INDEX idx_drafts_thread ON drafts (thread_id);

CREATE INDEX idx_egress_log_at ON egress_log (at DESC);

CREATE INDEX idx_filter_decisions_decided ON filter_decisions (decided_at);

CREATE INDEX idx_filter_decisions_reason
    ON filter_decisions (reason, restored_at, decided_at DESC);

CREATE INDEX idx_filter_decisions_standing
    ON filter_decisions (restored_at, decided_at DESC);

CREATE INDEX idx_filing_waits_due ON filing_waits (due_at);

CREATE INDEX idx_identities_account ON identities (account_id, position);

CREATE UNIQUE INDEX idx_identities_one_default
    ON identities (account_id) WHERE is_default = 1;

CREATE UNIQUE INDEX idx_labels_account_name ON labels (account_id, name COLLATE NOCASE);

CREATE UNIQUE INDEX idx_mailboxes_account_path ON mailboxes (account_id, path);

CREATE INDEX idx_mailboxes_account_role ON mailboxes (account_id, role);

CREATE INDEX idx_mailboxes_parent ON mailboxes (parent_id);

-- The answers waiting out their windows, for Focus's due timer.
CREATE INDEX idx_markers_answer_until ON markers (answer_until);

CREATE INDEX idx_markers_invite ON markers (invite_uid);

-- The has-action filter's seek (spec 007 T048): the markers the person has
-- not dismissed, a few hundred where an inbox is a hundred thousand. A full
-- index, because this engine's planner does not read a partial one.
CREATE INDEX idx_markers_dismissed ON markers (dismissed_at, message_id);

CREATE INDEX idx_message_labels_label ON message_labels (label_id, message_id);

CREATE INDEX idx_messages_account_list
    ON messages (account_id, received_at DESC, id DESC, deleted_locally, snoozed_until);

CREATE INDEX idx_messages_in_reply_to
    ON messages (account_id, in_reply_to);

CREATE INDEX idx_messages_list
    ON messages (mailbox_id, sort_at DESC, id DESC, deleted_locally, snoozed_until);

-- The backfill's top-up: a folder's newest messages that still owe a body.
-- Newest first puts the bodies already fetched at the front, so a read that
-- walks the folder and filters walks more of them on each of the hundreds of
-- top-ups a backfill makes. `body_state` leads the order so each state seeks
-- straight to the rows it wants, already in the order they are wanted.
CREATE INDEX idx_messages_body_state
    ON messages (mailbox_id, body_state, sort_at DESC, id DESC);

-- The same question for a body an older parser got wrong (see
-- `body_parsed_with`): nearly every message has `body_encoding_problems = 0`,
-- and the seek lands on the few that do not.
CREATE INDEX idx_messages_body_problems
    ON messages (mailbox_id, body_encoding_problems, sort_at DESC, id DESC);

CREATE INDEX idx_messages_list_id ON messages (account_id, list_id);

CREATE INDEX idx_messages_mailbox_remote_id ON messages (mailbox_id, remote_id);

CREATE INDEX idx_messages_mod_seq ON messages (mailbox_id, mod_seq);

-- A folder's thread count, read from the index alone (#1607, #1610).
CREATE INDEX idx_messages_mailbox_threads
    ON messages (mailbox_id, deleted_locally, snoozed_until, thread_id);

CREATE INDEX idx_messages_recency
    ON messages (received_at DESC, id DESC, deleted_locally, snoozed_until);

CREATE INDEX idx_messages_rfc_message_id
    ON messages (account_id, rfc_message_id);

CREATE INDEX idx_messages_send_state
    ON messages (account_id, send_state, deleted_locally);

CREATE INDEX idx_messages_snoozed_due
    ON messages (account_id, snoozed_until, mailbox_id);

CREATE INDEX idx_messages_thread
    ON messages (thread_id, received_at, id, deleted_locally, snoozed_until);

CREATE INDEX idx_messages_thread_mailbox
    ON messages (thread_id, mailbox_id, sort_at DESC, id DESC);

CREATE UNIQUE INDEX idx_messages_uid
    ON messages (mailbox_id, uid_validity, uid) WHERE uid IS NOT NULL;

CREATE INDEX idx_operation_queue_drain
    ON operation_queue (account_id, state, next_attempt_at, id);

CREATE INDEX idx_operation_queue_target ON operation_queue (target_kind, target_id);

-- What the undrained queue holds, by state. Every sync batch asks "which
-- moves, deletes and flag changes has the user made that the server has not
-- heard about yet" (#368, #317), and the answer is the few rows in
-- 'pending' or 'in_flight' among a table that also keeps every settled row
-- for the undo window. Without this the batch read all of them, per batch.
CREATE INDEX idx_operation_queue_state ON operation_queue (state, op_type);

CREATE INDEX idx_proposals_waiting ON proposals (state, account_id);

CREATE INDEX idx_recipients_address ON recipients (address_id, kind);

CREATE INDEX idx_recipients_draft ON recipients (draft_id, kind, position);

CREATE INDEX idx_recipients_message ON recipients (message_id, kind, position);

-- The reminders that still stand, in the order they fired: led by the two
-- columns every read of them asks `IS NULL` of, because the planner seeks
-- an equality and will not seek `fired_at IS NOT NULL` from the front of
-- an index. The due timer's read and the surfaced rows' both seek it.
CREATE INDEX idx_reminders_anchor ON reminders (anchor_message_id);

CREATE INDEX idx_reminders_standing ON reminders (settled_at, cancelled_at, fired_at);

CREATE INDEX idx_reminders_thread ON reminders (thread_id);

CREATE UNIQUE INDEX idx_settings_account_key
    ON settings (account_id, key) WHERE account_id IS NOT NULL;

CREATE UNIQUE INDEX idx_settings_global_key
    ON settings (key) WHERE account_id IS NULL;

CREATE INDEX idx_signatures_account ON signatures (account_id, position);

CREATE UNIQUE INDEX idx_signatures_name ON signatures (account_id, name);

CREATE INDEX idx_sync_state_account ON sync_state (account_id);

-- Plain, not `COLLATE NOCASE` (#1587): Turso's planner will not bind an
-- equality through a collated index column — it seeks to `account_id` and
-- walks every link the account has, once per message of a sync, which is a
-- per-row cost that grows with the store. The case-insensitive identity
-- moved into the key itself: `ThreadingRepository` writes and looks up
-- `RfcMessageId::folded`, so binary equality means what NOCASE meant.
-- The sibling of the rule the `_read` indexes already record: this planner
-- reads through neither partial nor collated indexes.
CREATE UNIQUE INDEX idx_thread_links_lookup
    ON thread_links (account_id, rfc_message_id);

CREATE INDEX idx_thread_links_thread ON thread_links (thread_id);

CREATE INDEX idx_threads_account_last_at ON threads (account_id, last_at DESC, id DESC);

CREATE INDEX idx_threads_account_subject ON threads (account_id, subject);

CREATE INDEX idx_threads_last_at ON threads (last_at DESC, id DESC);

CREATE INDEX idx_threads_subject ON threads (subject);

-- Spec 013: the subject fallback asks for the newest thread with a subject
-- inside a window, which this serves as one seek with no sort.
CREATE INDEX idx_threads_subject_recent ON threads (account_id, subject, last_at DESC, first_at);

CREATE INDEX idx_unsubscribe_activations_account
    ON unsubscribe_activations (account_id, activated_at DESC);


-- Read companions for the partial UNIQUE indexes above.
--
-- # Why these exist
--
-- The engine **enforces** a partial unique index correctly -- a duplicate
-- inside the predicate is refused and a row outside it is allowed -- but its
-- planner will not *read* through one: a query that matches a partial index
-- exactly still gets `SCAN`. Verified directly in
-- `turso_capabilities.rs::the_planner_does_not_use_a_partial_index`.
--
-- Every non-unique partial index in this schema simply dropped its predicate,
-- which costs a little index size and nothing else. The six unique ones
-- cannot: the predicate is what makes them mean "one default identity *per
-- account*" rather than "one default identity", and dropping it would change
-- what the schema forbids.
--
-- So the constraint keeps its partial index and the read path gets a
-- non-unique twin. That is one more index to write on each of these tables,
-- which is the price of the planner limitation and is written down here so
-- the day it lifts, these can go.
--
-- `idx_messages_uid` is the one that made this non-optional: `upsert_batch`
-- looks a message up by `(mailbox_id, uid_validity, uid)` once per message,
-- so a scan there is a scan per message of a sync.
CREATE INDEX idx_messages_uid_read ON messages (mailbox_id, uid_validity, uid);

CREATE INDEX idx_identities_default_read ON identities (account_id, is_default);

CREATE INDEX idx_settings_account_key_read ON settings (account_id, key);

CREATE INDEX idx_settings_global_key_read ON settings (key);

CREATE TRIGGER messages_count_delete AFTER DELETE ON messages
WHEN OLD.deleted_locally = 0
BEGIN
    -- Clamped at zero: a count that has drifted should degrade to a wrong
    -- number, never to a negative one that reads as a mailbox of length
    -- 4294967295 once it crosses the crate boundary as a u32.
    UPDATE mailboxes
       SET total_count = max(total_count -
               (OLD.snoozed_until IS NULL OR OLD.snoozed_until <= (strftime('%s','now') * 1000)), 0),
           unread_count = max(unread_count -
               ((OLD.snoozed_until IS NULL OR OLD.snoozed_until <= (strftime('%s','now') * 1000))
                AND OLD.seen = 0), 0),
           flagged_count = max(flagged_count -
               ((OLD.snoozed_until IS NULL OR OLD.snoozed_until <= (strftime('%s','now') * 1000))
                AND OLD.flagged = 1), 0),
           snoozed_count = max(snoozed_count -
               (OLD.snoozed_until IS NOT NULL AND OLD.snoozed_until > (strftime('%s','now') * 1000)), 0),
           bodies_owed = max(bodies_owed - (OLD.body_state IN ('not_fetched', 'headers_only')), 0)
     WHERE id = OLD.mailbox_id;
END;

CREATE TRIGGER messages_count_insert AFTER INSERT ON messages
WHEN NEW.deleted_locally = 0
BEGIN
    UPDATE mailboxes
       SET total_count = total_count +
               (NEW.snoozed_until IS NULL OR NEW.snoozed_until <= (strftime('%s','now') * 1000)),
           unread_count = unread_count +
               ((NEW.snoozed_until IS NULL OR NEW.snoozed_until <= (strftime('%s','now') * 1000))
                AND NEW.seen = 0),
           flagged_count = flagged_count +
               ((NEW.snoozed_until IS NULL OR NEW.snoozed_until <= (strftime('%s','now') * 1000))
                AND NEW.flagged = 1),
           snoozed_count = snoozed_count +
               (NEW.snoozed_until IS NOT NULL AND NEW.snoozed_until > (strftime('%s','now') * 1000)),
           bodies_owed = bodies_owed + (NEW.body_state IN ('not_fetched', 'headers_only'))
     WHERE id = NEW.mailbox_id;
END;

-- `bodies_owed` has a trigger of its own rather than joining the one below:
-- a body arriving is the backfill's every write, and the four counts below
-- would be rewritten for nothing each time. This one fires only when the
-- owed answer or the folder actually changed.
CREATE TRIGGER messages_bodies_owed_update
AFTER UPDATE OF mailbox_id, deleted_locally, body_state ON messages
WHEN OLD.mailbox_id <> NEW.mailbox_id
  OR (OLD.deleted_locally = 0 AND OLD.body_state IN ('not_fetched', 'headers_only'))
  <> (NEW.deleted_locally = 0 AND NEW.body_state IN ('not_fetched', 'headers_only'))
BEGIN
    UPDATE mailboxes
       SET bodies_owed = max(bodies_owed - (OLD.deleted_locally = 0
               AND OLD.body_state IN ('not_fetched', 'headers_only')), 0)
     WHERE id = OLD.mailbox_id;
    UPDATE mailboxes
       SET bodies_owed = bodies_owed + (NEW.deleted_locally = 0
               AND NEW.body_state IN ('not_fetched', 'headers_only'))
     WHERE id = NEW.mailbox_id;
END;

CREATE TRIGGER messages_count_update
AFTER UPDATE OF mailbox_id, seen, flagged, deleted_locally, snoozed_until ON messages
BEGIN
    UPDATE mailboxes
       SET total_count = max(total_count - (OLD.deleted_locally = 0 AND
               (OLD.snoozed_until IS NULL OR OLD.snoozed_until <= (strftime('%s','now') * 1000))), 0),
           unread_count = max(unread_count - (OLD.deleted_locally = 0 AND
               (OLD.snoozed_until IS NULL OR OLD.snoozed_until <= (strftime('%s','now') * 1000))
               AND OLD.seen = 0), 0),
           flagged_count = max(flagged_count - (OLD.deleted_locally = 0 AND
               (OLD.snoozed_until IS NULL OR OLD.snoozed_until <= (strftime('%s','now') * 1000))
               AND OLD.flagged = 1), 0),
           snoozed_count = max(snoozed_count - (OLD.deleted_locally = 0 AND
               OLD.snoozed_until IS NOT NULL AND OLD.snoozed_until > (strftime('%s','now') * 1000)), 0)
     WHERE id = OLD.mailbox_id;
    UPDATE mailboxes
       SET total_count = total_count + (NEW.deleted_locally = 0 AND
               (NEW.snoozed_until IS NULL OR NEW.snoozed_until <= (strftime('%s','now') * 1000))),
           unread_count = unread_count + (NEW.deleted_locally = 0 AND
               (NEW.snoozed_until IS NULL OR NEW.snoozed_until <= (strftime('%s','now') * 1000))
               AND NEW.seen = 0),
           flagged_count = flagged_count + (NEW.deleted_locally = 0 AND
               (NEW.snoozed_until IS NULL OR NEW.snoozed_until <= (strftime('%s','now') * 1000))
               AND NEW.flagged = 1),
           snoozed_count = snoozed_count + (NEW.deleted_locally = 0 AND
               NEW.snoozed_until IS NOT NULL AND NEW.snoozed_until > (strftime('%s','now') * 1000))
     WHERE id = NEW.mailbox_id;
END;;
CREATE TRIGGER trg_contact_counts_ai AFTER INSERT ON contacts WHEN new.state = 'live'
BEGIN
    INSERT INTO contact_counts (kind, total, saved)
    VALUES (new.kind, 1, CASE WHEN new.saved_at IS NOT NULL THEN 1 ELSE 0 END)
    ON CONFLICT (kind) DO UPDATE SET total = total + 1, saved = saved + excluded.saved;
END;

CREATE TRIGGER trg_contact_counts_au AFTER UPDATE OF state, kind, saved_at ON contacts
WHEN old.state <> new.state OR old.kind <> new.kind
  OR (old.saved_at IS NULL) <> (new.saved_at IS NULL)
BEGIN
    UPDATE contact_counts
       SET total = total - 1,
           saved = saved - CASE WHEN old.saved_at IS NOT NULL THEN 1 ELSE 0 END
     WHERE kind = old.kind AND old.state = 'live';
    INSERT INTO contact_counts (kind, total, saved)
    SELECT new.kind, 1, CASE WHEN new.saved_at IS NOT NULL THEN 1 ELSE 0 END WHERE new.state = 'live'
    ON CONFLICT (kind) DO UPDATE SET total = total + 1, saved = saved + excluded.saved;
END;

CREATE TRIGGER trg_contact_counts_ad AFTER DELETE ON contacts WHEN old.state = 'live'
BEGIN
    UPDATE contact_counts
       SET total = total - 1,
           saved = saved - CASE WHEN old.saved_at IS NOT NULL THEN 1 ELSE 0 END
     WHERE kind = old.kind;
END;

CREATE TRIGGER trg_sightings_seen_au AFTER UPDATE OF seen ON messages
WHEN (old.seen <> 0) <> (new.seen <> 0)
BEGIN
    UPDATE contact_sightings
       SET seen_count = max(seen_count + CASE WHEN new.seen <> 0 THEN 1 ELSE -1 END, 0)
     WHERE account_id = new.account_id
       AND address_id IN (SELECT address_id FROM recipients
                           WHERE message_id = new.id AND kind = 'from');
END;
CREATE INDEX idx_messages_content ON messages (content_id, id);
CREATE INDEX idx_messages_raw_blob ON messages (raw_blob_id);

CREATE TRIGGER trg_messages_content_ai AFTER INSERT ON messages
WHEN new.content_id IS NULL
BEGIN
    INSERT INTO message_contents (account_id, namespace, identity_key, raw_blob_id, preview)
    VALUES (new.account_id, new.content_namespace, new.content_key, new.raw_blob_id, new.preview)
    ON CONFLICT (account_id, namespace, identity_key) DO NOTHING;
    UPDATE messages SET content_id = (
        SELECT id FROM message_contents
         WHERE account_id = new.account_id
           AND namespace IS new.content_namespace AND identity_key IS new.content_key
         ORDER BY id DESC LIMIT 1)
     WHERE id = new.id;
END;

-- Acquiring/changing a backend guarantee does not guess that the old bytes
-- belong to it. Existing independent content may be fetched once again.
CREATE TRIGGER trg_messages_content_identity_au
AFTER UPDATE OF content_namespace, content_key ON messages
WHEN old.content_namespace IS NOT new.content_namespace OR old.content_key IS NOT new.content_key
BEGIN
    INSERT INTO message_contents (account_id, namespace, identity_key, raw_blob_id, preview)
    VALUES (new.account_id, new.content_namespace, new.content_key, new.raw_blob_id, new.preview)
    ON CONFLICT (account_id, namespace, identity_key) DO NOTHING;
    UPDATE messages SET content_id = (
        SELECT id FROM message_contents
         WHERE account_id = new.account_id
           AND namespace IS new.content_namespace AND identity_key IS new.content_key
         ORDER BY id DESC LIMIT 1)
     WHERE id = new.id;
    DELETE FROM message_contents WHERE id = old.content_id
      AND NOT EXISTS (SELECT 1 FROM messages WHERE content_id = old.content_id);
END;

CREATE TRIGGER trg_messages_content_account_bi BEFORE INSERT ON messages
WHEN new.content_id IS NOT NULL AND NOT EXISTS (
    SELECT 1 FROM message_contents WHERE id = new.content_id AND account_id = new.account_id)
BEGIN
    SELECT RAISE(ABORT, 'content belongs to another account');
END;
CREATE TRIGGER trg_messages_content_account_bu BEFORE UPDATE OF content_id, account_id ON messages
WHEN new.content_id IS NOT NULL AND NOT EXISTS (
    SELECT 1 FROM message_contents WHERE id = new.content_id AND account_id = new.account_id)
BEGIN
    SELECT RAISE(ABORT, 'content belongs to another account');
END;

CREATE TRIGGER trg_messages_content_ad AFTER DELETE ON messages
BEGIN
    DELETE FROM message_contents WHERE id = old.content_id
      AND NOT EXISTS (SELECT 1 FROM messages WHERE content_id = old.content_id);
END;

CREATE TRIGGER trg_attachments_content_ai AFTER INSERT ON attachments
WHEN new.message_id IS NOT NULL AND EXISTS (
    SELECT 1 FROM messages WHERE id = new.message_id AND content_namespace IS NOT NULL)
BEGIN
    INSERT INTO message_content_parts
        (content_id, position, filename, mime_type, size, mime_content_id,
         disposition, disposition_raw, part_id, part_headers, blob_id)
    SELECT content_id, new.position, new.filename, new.mime_type, new.size, new.content_id,
           new.disposition, new.disposition_raw, new.part_id, new.part_headers, new.blob_id
      FROM messages WHERE id = new.message_id
    ON CONFLICT (content_id, position) DO UPDATE SET
        filename = excluded.filename, mime_type = excluded.mime_type, size = excluded.size,
        mime_content_id = excluded.mime_content_id, disposition = excluded.disposition,
        disposition_raw = excluded.disposition_raw, part_id = excluded.part_id,
        part_headers = excluded.part_headers,
        blob_id = coalesce(excluded.blob_id, message_content_parts.blob_id);
END;

CREATE TRIGGER trg_attachments_content_blob_au AFTER UPDATE OF blob_id ON attachments
WHEN new.message_id IS NOT NULL AND new.blob_id IS NOT NULL
BEGIN
    UPDATE message_content_parts SET blob_id = new.blob_id
     WHERE content_id = (SELECT content_id FROM messages WHERE id = new.message_id)
       AND part_id = new.part_id AND blob_id IS NOT new.blob_id;
END;
CREATE TRIGGER trg_content_parts_blob_au AFTER UPDATE OF blob_id ON message_content_parts
WHEN new.blob_id IS NOT old.blob_id
BEGIN
    UPDATE attachments SET blob_id = new.blob_id
     WHERE message_id IN (SELECT id FROM messages WHERE content_id = new.content_id)
       AND part_id = new.part_id AND blob_id IS NOT new.blob_id;
END;

-- Parser repairs replace the decoded representation of immutable bytes.
-- A missing derived row is the existing asynchronous indexer's durable queue.
CREATE TRIGGER trg_message_contents_body_index_au
AFTER UPDATE OF body_text, body_html ON message_contents
WHEN old.body_text IS NOT new.body_text OR old.body_html IS NOT new.body_html
BEGIN
    DELETE FROM message_search_bodies WHERE content_id = new.id;
END;
-- Refresh the small read projection without changing location identity or flags.
CREATE TRIGGER trg_content_projection_contents_au AFTER UPDATE ON message_contents

BEGIN
    DELETE FROM attachments WHERE message_id IN (SELECT id FROM messages WHERE content_id = new.id)
      AND EXISTS (SELECT 1 FROM message_contents WHERE id = new.id AND namespace IS NOT NULL AND body_state IN ('partial','full'))
      AND position NOT IN (SELECT position FROM message_content_parts WHERE content_id = new.id);
    INSERT INTO attachments (message_id, position, filename, mime_type, size, content_id, disposition, disposition_raw, part_id, part_headers, blob_id)
    SELECT m.id, p.position, p.filename, p.mime_type, p.size, p.mime_content_id, p.disposition, p.disposition_raw, p.part_id, p.part_headers, p.blob_id
      FROM messages m JOIN message_content_parts p ON p.content_id = m.content_id
     WHERE m.content_id = new.id AND EXISTS (SELECT 1 FROM message_contents WHERE id = new.id AND namespace IS NOT NULL AND body_state IN ('partial','full'))
       AND NOT EXISTS (SELECT 1 FROM attachments a WHERE a.message_id = m.id AND a.position = p.position);
    UPDATE attachments SET blob_id = (
        SELECT p.blob_id FROM message_content_parts p
         WHERE p.content_id = new.id AND p.position = attachments.position)
     WHERE message_id IN (SELECT id FROM messages WHERE content_id = new.id) AND EXISTS (SELECT 1 FROM message_contents WHERE id = new.id AND namespace IS NOT NULL AND body_state IN ('partial','full'));
    UPDATE messages SET
        body_headers_truncated = (SELECT body_headers_truncated FROM message_contents WHERE id = new.id),
        body_encoding_problems = (SELECT body_encoding_problems FROM message_contents WHERE id = new.id),
        body_parsed_with = (SELECT body_parsed_with FROM message_contents WHERE id = new.id),
        body_line_count = (SELECT body_line_count FROM message_contents WHERE id = new.id),
        content_type = coalesce((SELECT content_type FROM message_contents WHERE id = new.id), content_type),
        text_part_id = coalesce((SELECT text_part_id FROM message_contents WHERE id = new.id), text_part_id),
        text_part_headers = coalesce((SELECT text_part_headers FROM message_contents WHERE id = new.id), text_part_headers),
        html_part_id = coalesce((SELECT html_part_id FROM message_contents WHERE id = new.id), html_part_id),
        html_part_headers = coalesce((SELECT html_part_headers FROM message_contents WHERE id = new.id), html_part_headers),
        text_is_flowed = (SELECT text_is_flowed FROM message_contents WHERE id = new.id),
        read_receipt_requested = (SELECT read_receipt_requested FROM message_contents WHERE id = new.id),
        body_has_headers = (SELECT body_headers IS NOT NULL FROM message_contents WHERE id = new.id),
        raw_blob_id = coalesce((SELECT raw_blob_id FROM message_contents WHERE id = new.id), raw_blob_id),
        preview = coalesce(preview, (SELECT preview FROM message_contents WHERE id = new.id)),
        has_attachments = EXISTS (SELECT 1 FROM attachments WHERE message_id = messages.id),
        body_state = CASE
            WHEN (SELECT body_state FROM message_contents WHERE id = new.id) IN ('partial','full')
            THEN CASE
                WHEN content_namespace IS NULL THEN (SELECT body_state FROM message_contents WHERE id = new.id)
                WHEN EXISTS (SELECT 1 FROM attachments WHERE message_id = messages.id AND blob_id IS NULL) THEN 'partial'
                ELSE 'full' END
            WHEN content_namespace IS NOT NULL THEN 'headers_only'
            ELSE body_state END
     WHERE content_id = new.id;
END;

-- Refresh the small read projection without changing location identity or flags.
CREATE TRIGGER trg_content_projection_location_au AFTER UPDATE OF content_id ON messages
WHEN new.content_namespace IS NOT NULL
BEGIN
    DELETE FROM attachments WHERE message_id IN (SELECT id FROM messages WHERE id = new.id)
      AND EXISTS (SELECT 1 FROM message_contents WHERE id = new.content_id AND namespace IS NOT NULL AND body_state IN ('partial','full'))
      AND position NOT IN (SELECT position FROM message_content_parts WHERE content_id = new.content_id);
    INSERT INTO attachments (message_id, position, filename, mime_type, size, content_id, disposition, disposition_raw, part_id, part_headers, blob_id)
    SELECT m.id, p.position, p.filename, p.mime_type, p.size, p.mime_content_id, p.disposition, p.disposition_raw, p.part_id, p.part_headers, p.blob_id
      FROM messages m JOIN message_content_parts p ON p.content_id = m.content_id
     WHERE m.id = new.id AND EXISTS (SELECT 1 FROM message_contents WHERE id = new.content_id AND namespace IS NOT NULL AND body_state IN ('partial','full'))
       AND NOT EXISTS (SELECT 1 FROM attachments a WHERE a.message_id = m.id AND a.position = p.position);
    UPDATE attachments SET blob_id = (
        SELECT p.blob_id FROM message_content_parts p
         WHERE p.content_id = new.content_id AND p.position = attachments.position)
     WHERE message_id IN (SELECT id FROM messages WHERE id = new.id) AND EXISTS (SELECT 1 FROM message_contents WHERE id = new.content_id AND namespace IS NOT NULL AND body_state IN ('partial','full'));
    UPDATE messages SET
        body_headers_truncated = (SELECT body_headers_truncated FROM message_contents WHERE id = new.content_id),
        body_encoding_problems = (SELECT body_encoding_problems FROM message_contents WHERE id = new.content_id),
        body_parsed_with = (SELECT body_parsed_with FROM message_contents WHERE id = new.content_id),
        body_line_count = (SELECT body_line_count FROM message_contents WHERE id = new.content_id),
        content_type = coalesce((SELECT content_type FROM message_contents WHERE id = new.content_id), content_type),
        text_part_id = coalesce((SELECT text_part_id FROM message_contents WHERE id = new.content_id), text_part_id),
        text_part_headers = coalesce((SELECT text_part_headers FROM message_contents WHERE id = new.content_id), text_part_headers),
        html_part_id = coalesce((SELECT html_part_id FROM message_contents WHERE id = new.content_id), html_part_id),
        html_part_headers = coalesce((SELECT html_part_headers FROM message_contents WHERE id = new.content_id), html_part_headers),
        text_is_flowed = (SELECT text_is_flowed FROM message_contents WHERE id = new.content_id),
        read_receipt_requested = (SELECT read_receipt_requested FROM message_contents WHERE id = new.content_id),
        body_has_headers = (SELECT body_headers IS NOT NULL FROM message_contents WHERE id = new.content_id),
        raw_blob_id = coalesce((SELECT raw_blob_id FROM message_contents WHERE id = new.content_id), raw_blob_id),
        preview = coalesce(preview, (SELECT preview FROM message_contents WHERE id = new.content_id)),
        has_attachments = EXISTS (SELECT 1 FROM attachments WHERE message_id = messages.id),
        body_state = CASE
            WHEN (SELECT body_state FROM message_contents WHERE id = new.content_id) IN ('partial','full')
            THEN CASE
                WHEN content_namespace IS NULL THEN (SELECT body_state FROM message_contents WHERE id = new.content_id)
                WHEN EXISTS (SELECT 1 FROM attachments WHERE message_id = messages.id AND blob_id IS NULL) THEN 'partial'
                ELSE 'full' END
            WHEN content_namespace IS NOT NULL THEN 'headers_only'
            ELSE body_state END
     WHERE id = new.id;
END;
-- The search walk's columns on `messages` (spec 010 D30): its people, its
-- labels and how many attachments it carries, kept here so the walk reads
-- three columns rather than three correlated lookups per matched message.
-- ADR 0040's rule: an aggregate on a hot path is a maintained answer.
--
-- An insert appends, which is one row write whatever the message already
-- holds; a delete or a move recounts the message from its rows, which is a
-- seek on the child table's `(message_id, ...)` key. Every lookup here is
-- by key, and nothing here touches a full-text index.

CREATE TRIGGER trg_walk_people_recipients_ai AFTER INSERT ON recipients
WHEN new.message_id IS NOT NULL AND new.kind IN ('from', 'to', 'cc', 'bcc')
BEGIN
    UPDATE messages
       SET people_ids = coalesce(people_ids || ',', '')
                        || CASE new.kind WHEN 'from' THEN -new.address_id
                                         ELSE new.address_id END
     WHERE id = new.message_id;
END;

CREATE TRIGGER trg_walk_people_recipients_ad AFTER DELETE ON recipients
WHEN old.message_id IS NOT NULL AND old.kind IN ('from', 'to', 'cc', 'bcc')
BEGIN
    UPDATE messages
       SET people_ids = (SELECT group_concat(CASE r.kind WHEN 'from' THEN -r.address_id
                                                         ELSE r.address_id END)
                           FROM recipients r
                          WHERE r.message_id = old.message_id
                            AND r.kind IN ('from', 'to', 'cc', 'bcc'))
     WHERE id = old.message_id;
END;

CREATE TRIGGER trg_walk_people_recipients_au
AFTER UPDATE OF message_id, kind, address_id ON recipients
BEGIN
    UPDATE messages
       SET people_ids = (SELECT group_concat(CASE r.kind WHEN 'from' THEN -r.address_id
                                                         ELSE r.address_id END)
                           FROM recipients r
                          WHERE r.message_id = messages.id
                            AND r.kind IN ('from', 'to', 'cc', 'bcc'))
     WHERE id IN (old.message_id, new.message_id);
END;

CREATE TRIGGER trg_walk_labels_message_labels_ai AFTER INSERT ON message_labels
BEGIN
    UPDATE messages
       SET label_ids = coalesce(label_ids || ',', '') || new.label_id
     WHERE id = new.message_id;
END;

CREATE TRIGGER trg_walk_labels_message_labels_ad AFTER DELETE ON message_labels
BEGIN
    UPDATE messages
       SET label_ids = (SELECT group_concat(ml.label_id) FROM message_labels ml
                         WHERE ml.message_id = old.message_id)
     WHERE id = old.message_id;
END;

CREATE TRIGGER trg_walk_labels_message_labels_au
AFTER UPDATE OF message_id, label_id ON message_labels
BEGIN
    UPDATE messages
       SET label_ids = (SELECT group_concat(ml.label_id) FROM message_labels ml
                         WHERE ml.message_id = messages.id)
     WHERE id IN (old.message_id, new.message_id);
END;

CREATE TRIGGER trg_walk_attachments_ai AFTER INSERT ON attachments
WHEN new.message_id IS NOT NULL
BEGIN
    UPDATE messages SET attachment_count = attachment_count + 1 WHERE id = new.message_id;
END;

CREATE TRIGGER trg_walk_attachments_ad AFTER DELETE ON attachments
WHEN old.message_id IS NOT NULL
BEGIN
    UPDATE messages SET attachment_count = max(attachment_count - 1, 0)
     WHERE id = old.message_id;
END;

CREATE TRIGGER trg_walk_attachments_au AFTER UPDATE OF message_id ON attachments
WHEN old.message_id IS NOT new.message_id
BEGIN
    UPDATE messages SET attachment_count = max(attachment_count - 1, 0)
     WHERE id = old.message_id;
    UPDATE messages SET attachment_count = attachment_count + 1 WHERE id = new.message_id;
END;
-- What an account's mail weighs, kept rather than counted (#1508).
--
-- The settings panel shows every account's weight and the privacy pane how
-- many messages asked for a read receipt. Both were aggregates over every
-- message the account holds, read each time the panel opened -- an
-- interaction, budgeted at 16 ms, paying a walk of the whole mailbox. ADR
-- 0040's rule: an aggregate a surface asks for is a maintained answer.
--
-- Two levels, so that no trigger here ever looks at another table's rows:
-- `attachments` keeps its message's `attachment_bytes` and
-- `attachment_bytes_unfetched` (those with no blob yet), and `messages`
-- keeps its account's row from its own columns. A message's delete then
-- carries its attachments' bytes in `old`, however its attachment rows are
-- removed around it. A message counts while `deleted_locally = 0`, as it did
-- in the aggregates this replaces. Decrements are clamped at zero, as the
-- mailbox counts are: a figure that drifted degrades to a wrong number, not
-- to a negative one read back as a byte count of 2^64.
--
-- What is local: a message's whole size once every part is here, and only
-- its text while its payloads are still on the server (ADR 0017).

CREATE TABLE account_footprints (
    account_id        INTEGER PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
    messages          INTEGER NOT NULL DEFAULT 0,
    total_bytes       INTEGER NOT NULL DEFAULT 0,
    attachment_bytes  INTEGER NOT NULL DEFAULT 0,
    local_bytes       INTEGER NOT NULL DEFAULT 0,
    read_receipts     INTEGER NOT NULL DEFAULT 0
);

CREATE TRIGGER trg_footprint_accounts_ai AFTER INSERT ON accounts
BEGIN
    INSERT INTO account_footprints (account_id) VALUES (new.id);
END;

CREATE TRIGGER trg_footprint_messages_ai AFTER INSERT ON messages
WHEN new.deleted_locally = 0
BEGIN
    UPDATE account_footprints SET
        messages = messages + 1,
        total_bytes = total_bytes + new.size,
        attachment_bytes = attachment_bytes + new.attachment_bytes,
        local_bytes = local_bytes + CASE new.body_state
            WHEN 'full' THEN new.size
            WHEN 'partial' THEN new.size - new.attachment_bytes_unfetched
            ELSE 0 END,
        read_receipts = read_receipts + (new.read_receipt_requested = 1)
     WHERE account_id = new.account_id;
END;

CREATE TRIGGER trg_footprint_messages_ad AFTER DELETE ON messages
WHEN old.deleted_locally = 0
BEGIN
    UPDATE account_footprints SET
        messages = max(messages - 1, 0),
        total_bytes = max(total_bytes - old.size, 0),
        attachment_bytes = max(attachment_bytes - old.attachment_bytes, 0),
        local_bytes = max(local_bytes - CASE old.body_state
            WHEN 'full' THEN old.size
            WHEN 'partial' THEN old.size - old.attachment_bytes_unfetched
            ELSE 0 END, 0),
        read_receipts = max(read_receipts - (old.read_receipt_requested = 1), 0)
     WHERE account_id = old.account_id;
END;

CREATE TRIGGER trg_footprint_messages_au
AFTER UPDATE OF account_id, deleted_locally, size, body_state, read_receipt_requested,
                attachment_bytes, attachment_bytes_unfetched ON messages
WHEN old.account_id IS NOT new.account_id
  OR old.deleted_locally IS NOT new.deleted_locally
  OR old.size IS NOT new.size
  OR old.body_state IS NOT new.body_state
  OR old.read_receipt_requested IS NOT new.read_receipt_requested
  OR old.attachment_bytes IS NOT new.attachment_bytes
  OR old.attachment_bytes_unfetched IS NOT new.attachment_bytes_unfetched
BEGIN
    UPDATE account_footprints SET
        messages = max(messages - 1, 0),
        total_bytes = max(total_bytes - old.size, 0),
        attachment_bytes = max(attachment_bytes - old.attachment_bytes, 0),
        local_bytes = max(local_bytes - CASE old.body_state
            WHEN 'full' THEN old.size
            WHEN 'partial' THEN old.size - old.attachment_bytes_unfetched
            ELSE 0 END, 0),
        read_receipts = max(read_receipts - (old.read_receipt_requested = 1), 0)
     WHERE account_id = old.account_id AND old.deleted_locally = 0;
    UPDATE account_footprints SET
        messages = messages + 1,
        total_bytes = total_bytes + new.size,
        attachment_bytes = attachment_bytes + new.attachment_bytes,
        local_bytes = local_bytes + CASE new.body_state
            WHEN 'full' THEN new.size
            WHEN 'partial' THEN new.size - new.attachment_bytes_unfetched
            ELSE 0 END,
        read_receipts = read_receipts + (new.read_receipt_requested = 1)
     WHERE account_id = new.account_id AND new.deleted_locally = 0;
END;

CREATE TRIGGER trg_footprint_attachments_ai AFTER INSERT ON attachments
WHEN new.message_id IS NOT NULL
BEGIN
    UPDATE messages SET
        attachment_bytes = attachment_bytes + new.size,
        attachment_bytes_unfetched = attachment_bytes_unfetched
            + CASE WHEN new.blob_id IS NULL THEN new.size ELSE 0 END
     WHERE id = new.message_id;
END;

CREATE TRIGGER trg_footprint_attachments_ad AFTER DELETE ON attachments
WHEN old.message_id IS NOT NULL
BEGIN
    UPDATE messages SET
        attachment_bytes = max(attachment_bytes - old.size, 0),
        attachment_bytes_unfetched = max(attachment_bytes_unfetched
            - CASE WHEN old.blob_id IS NULL THEN old.size ELSE 0 END, 0)
     WHERE id = old.message_id;
END;

CREATE TRIGGER trg_footprint_attachments_au AFTER UPDATE OF message_id, size, blob_id ON attachments
WHEN old.message_id IS NOT new.message_id
  OR old.size IS NOT new.size
  OR (old.blob_id IS NULL) <> (new.blob_id IS NULL)
BEGIN
    UPDATE messages SET
        attachment_bytes = max(attachment_bytes - old.size, 0),
        attachment_bytes_unfetched = max(attachment_bytes_unfetched
            - CASE WHEN old.blob_id IS NULL THEN old.size ELSE 0 END, 0)
     WHERE id = old.message_id;
    UPDATE messages SET
        attachment_bytes = attachment_bytes + new.size,
        attachment_bytes_unfetched = attachment_bytes_unfetched
            + CASE WHEN new.blob_id IS NULL THEN new.size ELSE 0 END
     WHERE id = new.message_id;
END;
-- The calendar (spec 017): "On this computer" and each account's CalDAV
-- calendars, their events as the iCalendar objects the server or Postio
-- wrote, and the occurrences views page over.

CREATE TABLE calendars (
    id                    INTEGER PRIMARY KEY AUTOINCREMENT,
    -- NULL for "On this computer", which never syncs.
    account_id            INTEGER REFERENCES accounts(id) ON DELETE CASCADE,
    href                  TEXT,
    name                  TEXT    NOT NULL,
    colour                TEXT,
    writable              INTEGER NOT NULL DEFAULT 1,
    shown                 INTEGER NOT NULL DEFAULT 1,
    -- The server answers invitations itself (RFC 6638), so an answer is a
    -- PUT and never a mail.
    schedules             INTEGER NOT NULL DEFAULT 0,
    default_alarm_minutes INTEGER,
    sync_token            TEXT,
    synced_at             INTEGER,
    -- A fixed vocabulary, never a server's body.
    error                 TEXT,
    -- Where a new event goes when nothing else decides (spec 017 D14).
    default_for           TEXT    CHECK (default_for IN ('work', 'outside')),
    UNIQUE (account_id, href)
);

CREATE UNIQUE INDEX idx_calendars_default_for ON calendars (default_for)
    WHERE default_for IS NOT NULL;

-- Where a mail account's calendars live once the person turns them on. The
-- password is in the keyring, never here.
CREATE TABLE calendar_servers (
    account_id INTEGER PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
    url        TEXT    NOT NULL,
    username   TEXT    NOT NULL
);

CREATE TABLE events (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    calendar_id       INTEGER NOT NULL REFERENCES calendars(id) ON DELETE CASCADE,
    uid               TEXT    NOT NULL,
    href              TEXT,
    etag              TEXT,
    -- Kept whole, so an edit changes only what Postio models.
    object            BLOB    NOT NULL,
    title             TEXT    NOT NULL,
    location          TEXT    NOT NULL DEFAULT '',
    -- The master's first instant, UTC ms, for ordering only.
    starts_at         INTEGER NOT NULL,
    recurs            INTEGER NOT NULL DEFAULT 0,
    status            TEXT    NOT NULL CHECK (status IN ('confirmed', 'tentative', 'cancelled')),
    my_partstat       TEXT,
    source_message_id INTEGER REFERENCES messages(id) ON DELETE SET NULL,
    UNIQUE (calendar_id, uid)
);

-- Expanded from a year back to two years ahead; paging past either end
-- expands more. A floating time is stored as its wall clock read as UTC.
CREATE TABLE event_occurrences (
    event_id      INTEGER NOT NULL REFERENCES events(id) ON DELETE CASCADE,
    start_utc     INTEGER NOT NULL,
    end_utc       INTEGER NOT NULL,
    all_day       INTEGER NOT NULL,
    floating      INTEGER NOT NULL,
    recurrence_id TEXT,
    PRIMARY KEY (event_id, start_utc)
);

CREATE INDEX idx_event_occurrences_start ON event_occurrences (start_utc, event_id);

CREATE TABLE event_changes (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    event_id    INTEGER REFERENCES events(id) ON DELETE SET NULL,
    calendar_id INTEGER NOT NULL REFERENCES calendars(id) ON DELETE CASCADE,
    kind        TEXT    NOT NULL CHECK (kind IN ('create', 'update', 'delete')),
    -- What the change was made against, for the three-way merge.
    base_object BLOB,
    base_etag   TEXT,
    state       TEXT    NOT NULL CHECK (state IN ('queued', 'sent', 'conflict', 'failed')),
    created_at  INTEGER NOT NULL,
    -- Where the server keeps it: a delete must name it after the event row is gone.
    href        TEXT,
    -- The server's version when the same field changed on both sides (spec 017 D16).
    theirs_object BLOB,
    theirs_etag   TEXT
);

CREATE INDEX idx_event_changes_state ON event_changes (state, id);
CREATE INDEX idx_event_changes_event ON event_changes (event_id, state);

-- An alarm's due instant for one occurrence. Not `reminders`, which is
-- mail's remind-if-no-reply.
CREATE TABLE event_reminders (
    event_id             INTEGER NOT NULL REFERENCES events(id) ON DELETE CASCADE,
    occurrence_start_utc INTEGER NOT NULL,
    due_at               INTEGER NOT NULL,
    state                TEXT    NOT NULL CHECK (state IN ('pending', 'fired', 'snoozed', 'missed')),
    PRIMARY KEY (event_id, occurrence_start_utc, due_at)
);

CREATE INDEX idx_event_reminders_due ON event_reminders (state, due_at);

INSERT INTO calendars (account_id, href, name) VALUES (NULL, NULL, 'On this computer');

CREATE TABLE public_keys (
    fingerprint  TEXT    PRIMARY KEY,
    kind         TEXT    NOT NULL CHECK (kind IN ('openpgp', 'x509')),
    keyblock     BLOB    NOT NULL,
    primary_uid  TEXT,
    revoked      INTEGER NOT NULL DEFAULT 0,
    first_seen   INTEGER NOT NULL,
    last_seen    INTEGER NOT NULL
);
-- A key with no source left and no acceptance is forgotten when a source is switched off.
CREATE TABLE public_key_sources (
    fingerprint  TEXT    NOT NULL REFERENCES public_keys(fingerprint) ON DELETE CASCADE,
    source       TEXT    NOT NULL CHECK (source IN ('autocrypt', 'attachment', 'file', 'gnupg')),
    message_id   INTEGER REFERENCES messages(id) ON DELETE SET NULL,
    seen_at      INTEGER NOT NULL,
    PRIMARY KEY (fingerprint, source)
);
CREATE TABLE public_key_addresses (
    fingerprint  TEXT    NOT NULL REFERENCES public_keys(fingerprint) ON DELETE CASCADE,
    address_id   INTEGER NOT NULL REFERENCES addresses(id),
    PRIMARY KEY (fingerprint, address_id)
);
CREATE INDEX idx_public_key_addresses_address ON public_key_addresses (address_id);
-- On the contact, where what the person decided about a correspondent lives (ADR 0048).
CREATE TABLE contact_accepted_keys (
    contact_id   INTEGER NOT NULL REFERENCES contacts(id) ON DELETE CASCADE,
    address_id   INTEGER NOT NULL REFERENCES addresses(id),
    fingerprint  TEXT    NOT NULL,
    accepted_at  INTEGER NOT NULL,
    PRIMARY KEY (contact_id, address_id)
);
CREATE INDEX idx_contact_accepted_keys_address ON contact_accepted_keys (address_id);
CREATE TABLE signature_verdicts (
    message_id   INTEGER PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE,
    format       TEXT    NOT NULL CHECK (format IN ('pgp_mime', 'inline_pgp', 'smime', 'encrypted')),
    scope        TEXT    NOT NULL CHECK (scope IN ('whole', 'part', 'inline', 'encrypted')),
    status       TEXT    NOT NULL CHECK (status IN ('good', 'bad', 'cant_check', 'not_here_yet', 'revoked')),
    reason       TEXT,
    fingerprint  TEXT,
    checked_at   INTEGER NOT NULL
);
-- Orders gathered from mail, never fetched; what an order is now is its latest event.
CREATE TABLE orders (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id    INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    domain        TEXT    NOT NULL,
    number        TEXT,
    dismissed_at  INTEGER
);
CREATE INDEX idx_orders_number ON orders (account_id, domain, number);
CREATE TABLE order_events (
    message_id    INTEGER PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE,
    order_id      INTEGER NOT NULL REFERENCES orders(id) ON DELETE CASCADE,
    status        TEXT    NOT NULL
                          CHECK (status IN ('ordered', 'shipped', 'out-for-delivery',
                                            'delivered', 'cancelled', 'returned')),
    sent_at       INTEGER NOT NULL,
    status_part   TEXT    NOT NULL CHECK (status_part IN ('subject', 'text')),
    status_start  INTEGER NOT NULL,
    status_end    INTEGER NOT NULL,
    number_part   TEXT    CHECK (number_part IN ('subject', 'text')),
    number_start  INTEGER,
    number_end    INTEGER
);
CREATE INDEX idx_order_events_latest ON order_events (order_id, sent_at DESC, message_id DESC);
-- The model's one-line reason a message needs the person, kept per model so asking twice asks once.
CREATE TABLE today_why (
    message_id   INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    model        TEXT    NOT NULL,
    why          TEXT    NOT NULL,
    quote        TEXT    NOT NULL,
    PRIMARY KEY (message_id, model)
);
-- What the model said about Today, kept per model so asking twice asks once.
CREATE TABLE today_order (
    model     TEXT NOT NULL,
    signature TEXT NOT NULL,
    ranking   TEXT NOT NULL,
    PRIMARY KEY (model, signature)
);
CREATE TABLE order_reading (
    order_id   INTEGER NOT NULL REFERENCES orders(id) ON DELETE CASCADE,
    message_id INTEGER NOT NULL,
    model      TEXT    NOT NULL,
    arrival    TEXT    NOT NULL,
    items      TEXT    NOT NULL,
    PRIMARY KEY (order_id, message_id, model)
);
-- Bills gathered from mail, never fetched; a bill is paid when its sender later says so.
CREATE TABLE bill_events (
    message_id   INTEGER PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE,
    account_id   INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    domain       TEXT    NOT NULL,
    kind         TEXT    NOT NULL CHECK (kind IN ('due', 'paid')),
    sent_at      INTEGER NOT NULL,
    due_on       TEXT,
    at_part      TEXT    NOT NULL CHECK (at_part IN ('subject', 'text')),
    at_start     INTEGER NOT NULL,
    at_end       INTEGER NOT NULL,
    dismissed_at INTEGER
);
CREATE INDEX idx_bill_events_sender ON bill_events (account_id, domain, kind, sent_at DESC);
CREATE INDEX idx_bill_events_open ON bill_events (due_on, message_id)
    WHERE kind = 'due' AND dismissed_at IS NULL;
