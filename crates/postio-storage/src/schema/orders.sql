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
