-- One implicit local profile. The conversation schema starts in 0.3.
CREATE TABLE local_profile (
    id         INTEGER PRIMARY KEY CHECK (id = 1),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);
INSERT INTO local_profile (id) VALUES (1);
