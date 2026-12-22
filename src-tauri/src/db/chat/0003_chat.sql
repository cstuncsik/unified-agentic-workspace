-- A head points at the selected path. Replacing a turn appends a sibling
-- with its own descendants. Neither editing nor retrying rewrites history.
CREATE TABLE conversations (
    id          TEXT PRIMARY KEY NOT NULL,
    head        TEXT REFERENCES runs(id) DEFERRABLE INITIALLY DEFERRED,
    updated_at  TEXT NOT NULL
);

CREATE TABLE runs (
    id              TEXT PRIMARY KEY NOT NULL,
    conversation_id TEXT NOT NULL REFERENCES conversations(id),
    parent          TEXT REFERENCES runs(id),
    destination     TEXT NOT NULL, -- immutable public identity, independent of accounts
    context         TEXT NOT NULL, -- ordered ids of portable message parts shared
    status          TEXT NOT NULL CHECK(status IN
        ('pending','streaming','completed','stopped','failed','interrupted')),
    checkpoint      TEXT NOT NULL DEFAULT '',
    usage           TEXT NOT NULL,
    error           TEXT,
    created_at      TEXT NOT NULL
);
CREATE INDEX variants ON runs(conversation_id, parent);
CREATE UNIQUE INDEX one_active_run ON runs(conversation_id)
    WHERE status IN ('pending','streaming');

-- Only the text part at position zero is supported in 0.3.
CREATE TABLE message_parts (
    id       TEXT PRIMARY KEY NOT NULL,
    run_id   TEXT NOT NULL REFERENCES runs(id),
    role     TEXT NOT NULL CHECK(role IN ('user','assistant')),
    position INTEGER NOT NULL DEFAULT 0,
    body     TEXT NOT NULL,
    UNIQUE(run_id,role,position)
);

-- Durable lifecycle only. Deltas coalesce on the run until the reply is sealed.
CREATE TABLE run_events (
    run_id TEXT NOT NULL REFERENCES runs(id),
    seq    INTEGER NOT NULL,
    status TEXT NOT NULL,
    at     TEXT NOT NULL,
    PRIMARY KEY(run_id, seq)
);
