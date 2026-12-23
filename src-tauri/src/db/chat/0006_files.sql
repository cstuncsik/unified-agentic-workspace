-- SQLite owns the bytes and all references together. No file paths from
-- uploads are ever opened and a rolled-back import cannot leave loose files.
CREATE TABLE file_blobs (
    id INTEGER PRIMARY KEY,
    content BLOB NOT NULL,
    hash TEXT NOT NULL
);

-- Each fork gets its own handle and lifetime. Lineage is the stable identity
-- for exclusions carried across forks, never an access grant.
CREATE TABLE file_sources (
    id TEXT PRIMARY KEY NOT NULL,
    lineage TEXT NOT NULL,
    chat_id TEXT REFERENCES conversations(id) ON DELETE CASCADE,
    project_id TEXT REFERENCES projects(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    size INTEGER NOT NULL,
    version INTEGER NOT NULL,
    hash TEXT NOT NULL,
    mime TEXT NOT NULL,
    mode TEXT NOT NULL CHECK (mode IN ('direct','search')),
    status TEXT NOT NULL CHECK (status IN ('processing','ready','failed')),
    error TEXT,
    blob_id INTEGER REFERENCES file_blobs(id),
    CHECK ((chat_id IS NULL) != (project_id IS NULL)),
    CHECK ((status='ready') = (blob_id IS NOT NULL)),
    CHECK ((status='failed') = (error IS NOT NULL)),
    UNIQUE (chat_id,lineage)
);
CREATE INDEX project_files ON file_sources(project_id);
CREATE INDEX active_files ON file_sources(blob_id);

-- Historical references can outlive the source run, just like fork_turns.
-- They preserve immutable chat attachments, never project access.
CREATE TABLE file_refs (
    chat_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    run_id TEXT NOT NULL,
    lineage TEXT NOT NULL,
    version INTEGER NOT NULL,
    name TEXT NOT NULL,
    blob_id INTEGER NOT NULL REFERENCES file_blobs(id),
    PRIMARY KEY (chat_id,run_id,lineage)
);
CREATE INDEX saved_files ON file_refs(blob_id);

CREATE TABLE file_passages (
    id INTEGER PRIMARY KEY,
    blob_id INTEGER NOT NULL REFERENCES file_blobs(id) ON DELETE CASCADE,
    location TEXT NOT NULL,
    body TEXT NOT NULL
);
CREATE INDEX passages_by_blob ON file_passages(blob_id);
CREATE VIRTUAL TABLE file_index USING fts5(
    body, content='file_passages', content_rowid='id', tokenize='porter unicode61'
);
CREATE TRIGGER index_passage AFTER INSERT ON file_passages BEGIN
    INSERT INTO file_index(rowid,body) VALUES (NEW.id,NEW.body);
END;
CREATE TRIGGER unindex_passage AFTER DELETE ON file_passages BEGIN
    INSERT INTO file_index(file_index,rowid,body) VALUES ('delete',OLD.id,OLD.body);
END;

-- Only live sources keep passages searchable. Sent copies retain bytes
-- until the last referring chat or fork is deleted.
CREATE VIEW inactive_blobs AS SELECT id FROM file_blobs b
    WHERE NOT EXISTS (SELECT 1 FROM file_sources WHERE blob_id=b.id);
CREATE VIEW unused_blobs AS SELECT id FROM inactive_blobs b
    WHERE NOT EXISTS (SELECT 1 FROM file_refs WHERE blob_id=b.id);

CREATE TRIGGER release_file AFTER DELETE ON file_sources BEGIN
    DELETE FROM file_passages WHERE blob_id=OLD.blob_id AND EXISTS (SELECT 1 FROM inactive_blobs WHERE id=OLD.blob_id);
    DELETE FROM file_blobs WHERE id=OLD.blob_id AND EXISTS (SELECT 1 FROM unused_blobs WHERE id=OLD.blob_id);
END;
CREATE TRIGGER replace_file AFTER UPDATE OF blob_id ON file_sources WHEN OLD.blob_id IS NOT NULL BEGIN
    DELETE FROM file_passages WHERE blob_id=OLD.blob_id AND EXISTS (SELECT 1 FROM inactive_blobs WHERE id=OLD.blob_id);
    DELETE FROM file_blobs WHERE id=OLD.blob_id AND EXISTS (SELECT 1 FROM unused_blobs WHERE id=OLD.blob_id);
END;
CREATE TRIGGER release_ref AFTER DELETE ON file_refs BEGIN
    DELETE FROM file_blobs WHERE id=OLD.blob_id AND EXISTS (SELECT 1 FROM unused_blobs WHERE id=OLD.blob_id);
END;
