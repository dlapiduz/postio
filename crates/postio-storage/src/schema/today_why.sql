-- The model's one-line reason a message needs the person, kept per model so asking twice asks once.
CREATE TABLE today_why (
    message_id   INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    model        TEXT    NOT NULL,
    why          TEXT    NOT NULL,
    quote        TEXT    NOT NULL,
    PRIMARY KEY (message_id, model)
);
