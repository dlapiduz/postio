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
    dismissed_at INTEGER,
    amount       TEXT
);
CREATE INDEX idx_bill_events_sender ON bill_events (account_id, domain, kind, sent_at DESC);
CREATE INDEX idx_bill_events_open ON bill_events (due_on, message_id)
    WHERE kind = 'due' AND dismissed_at IS NULL;
