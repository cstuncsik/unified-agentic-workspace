-- This profile has no workspace membership or installed-agent identities.
-- The discovered catalog belongs to this account at this endpoint. Changing
-- the endpoint or credential clears it atomically as the revision advances.
CREATE TABLE accounts (
    id                TEXT PRIMARY KEY NOT NULL,
    provider          TEXT NOT NULL,
    name              TEXT NOT NULL,
    endpoint          TEXT NOT NULL,
    revision          INTEGER NOT NULL CHECK (revision > 0),
    key_ref           TEXT UNIQUE,
    manual_models     TEXT NOT NULL DEFAULT '[]',
    discovered_models TEXT NOT NULL DEFAULT '[]'
);
