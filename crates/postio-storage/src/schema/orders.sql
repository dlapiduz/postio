-- Orders gathered from mail, never fetched; what an order is now is its latest event.
CREATE TABLE orders (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id        INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    domain            TEXT    NOT NULL,
    number            TEXT,
    dismissed_at      INTEGER,
    latest_message_id INTEGER,
    latest_status     TEXT,
    latest_sent_at    INTEGER,
    latest_arrival    TEXT
);
CREATE INDEX idx_orders_number ON orders (account_id, domain, number);
-- Whole index leading with dismissed_at because Turso's planner does not read partial indexes.
CREATE INDEX idx_orders_open ON orders (dismissed_at, latest_sent_at DESC, id DESC);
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
    number_end    INTEGER,
    arrival       TEXT
);
CREATE INDEX idx_order_events_latest ON order_events (order_id, sent_at DESC, message_id DESC);
CREATE TRIGGER trg_orders_latest_before_message_delete BEFORE DELETE ON messages
BEGIN
    UPDATE orders
       SET latest_message_id = (SELECT e.message_id FROM order_events e
                                 WHERE e.order_id = orders.id AND e.message_id != OLD.id
                                 ORDER BY e.sent_at DESC, e.message_id DESC LIMIT 1),
           latest_status = (SELECT e.status FROM order_events e
                             WHERE e.order_id = orders.id AND e.message_id != OLD.id
                             ORDER BY e.sent_at DESC, e.message_id DESC LIMIT 1),
           latest_sent_at = (SELECT e.sent_at FROM order_events e
                              WHERE e.order_id = orders.id AND e.message_id != OLD.id
                              ORDER BY e.sent_at DESC, e.message_id DESC LIMIT 1),
           latest_arrival = (SELECT e.arrival FROM order_events e
                              WHERE e.order_id = orders.id AND e.message_id != OLD.id
                              ORDER BY e.sent_at DESC, e.message_id DESC LIMIT 1)
     WHERE id = (SELECT order_id FROM order_events WHERE message_id = OLD.id);
END;
