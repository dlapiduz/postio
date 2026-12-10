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
CREATE TABLE today_coming (
    message_id INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    model      TEXT    NOT NULL,
    kind       TEXT,
    title      TEXT,
    start_at   INTEGER,
    place      TEXT,
    detail     TEXT,
    PRIMARY KEY (message_id, model)
);
