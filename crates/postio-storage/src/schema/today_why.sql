-- The model's one-line reason a message needs the person, kept per model so asking twice asks once.
CREATE TABLE today_why (
    message_id   INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    model        TEXT    NOT NULL,
    why          TEXT    NOT NULL,
    quote_start  INTEGER NOT NULL,
    quote_end    INTEGER NOT NULL,
    PRIMARY KEY (message_id, model)
);
