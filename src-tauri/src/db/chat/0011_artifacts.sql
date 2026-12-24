-- One owner per working copy. Moving a conversation changes no permissions
-- on other chats' documents. A fork gets its own copy of exactly the pinned
-- revisions, with the same stable IDs and no inherited draft.
CREATE TABLE artifacts (
    chat_id       TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    id            TEXT NOT NULL,
    title         TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 100),
    selected      TEXT NOT NULL,
    updated_at    TEXT NOT NULL,
    draft         TEXT CHECK(length(CAST(draft AS BLOB)) <= 262144),
    draft_base    TEXT,
    draft_version INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY(chat_id,id),
    CHECK((draft IS NULL) = (draft_base IS NULL)),
    FOREIGN KEY(chat_id,id,selected) REFERENCES artifact_revisions(chat_id,artifact_id,id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY(chat_id,id,draft_base) REFERENCES artifact_revisions(chat_id,artifact_id,id)
);

-- A base or origin may lie beyond a fork's visible prefix. These are
-- provenance, never authority to look up a different conversation.
CREATE TABLE artifact_revisions (
    chat_id     TEXT NOT NULL,
    artifact_id TEXT NOT NULL,
    id          TEXT NOT NULL,
    number      INTEGER NOT NULL CHECK(number > 0),
    format      TEXT NOT NULL CHECK(format IN ('markdown','code','html','react','svg','mermaid')),
    source      TEXT NOT NULL CHECK(length(CAST(source AS BLOB)) <= 262144),
    base        TEXT,
    kind        TEXT NOT NULL CHECK(kind IN ('user','model','restore')),
    created_at  TEXT NOT NULL,
    run_id      TEXT,
    destination TEXT,
    conflict    INTEGER NOT NULL CHECK(conflict IN (0,1)),
    PRIMARY KEY(chat_id,artifact_id,id),
    UNIQUE(chat_id,artifact_id,number),
    CHECK((kind='model') = (run_id IS NOT NULL)),
    CHECK((kind='model') = (destination IS NOT NULL)),
    FOREIGN KEY(chat_id,artifact_id) REFERENCES artifacts(chat_id,id) ON DELETE CASCADE
);
CREATE INDEX artifact_origins ON artifact_revisions(chat_id,run_id);
CREATE TRIGGER immutable_revision BEFORE UPDATE ON artifact_revisions
BEGIN
    SELECT RAISE(ABORT,'Immutable artifact revision');
END;
CREATE TRIGGER retain_revision BEFORE DELETE ON artifact_revisions
WHEN EXISTS(SELECT 1 FROM artifacts WHERE chat_id=OLD.chat_id AND id=OLD.artifact_id)
BEGIN
    SELECT RAISE(ABORT,'Immutable artifact revision');
END;
