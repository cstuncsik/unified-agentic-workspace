-- Approval authority never lives in a transcript, an imported tool description,
-- or an IPC-supplied schema. Every configuration mutation advances this epoch.
ALTER TABLE local_profile ADD COLUMN policy INTEGER NOT NULL DEFAULT 1;
CREATE TABLE integrations (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE,
    kind TEXT NOT NULL CHECK(kind IN ('mcp','search')),
    revision INTEGER NOT NULL,
    server TEXT NOT NULL,
    key_ref TEXT UNIQUE,
    discovery TEXT
);
CREATE TABLE permissions (
    integration TEXT NOT NULL REFERENCES integrations(id) ON DELETE CASCADE,
    project TEXT REFERENCES projects(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    fingerprint TEXT NOT NULL,
    mode TEXT NOT NULL CHECK(mode IN ('ask','readOnly','preapproved')),
    arguments TEXT
);
CREATE UNIQUE INDEX tool_scope ON permissions(integration,coalesce(project,''),name);

-- References to other chats and roots in manifests are provenance only.
-- Deleting one thread must never destroy another thread's snapshots.
ALTER TABLE runs ADD COLUMN tools TEXT;
ALTER TABLE runs ADD COLUMN activity TEXT;
ALTER TABLE runs ADD COLUMN budget TEXT;
ALTER TABLE runs ADD COLUMN root_run TEXT;
CREATE INDEX run_budget ON runs(root_run);
ALTER TABLE fork_turns ADD COLUMN calls TEXT NOT NULL DEFAULT '[]';

CREATE TABLE actions (
    id TEXT PRIMARY KEY NOT NULL,
    run_id TEXT NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    proposal TEXT NOT NULL,
    decision TEXT CHECK(decision IN ('approve','deny','rule','expired')),
    status TEXT NOT NULL CHECK(status IN
        ('approval','denied','running','completed','failed','stopped','uncertain','expired')),
    result TEXT NOT NULL DEFAULT '',
    citations TEXT NOT NULL DEFAULT '[]',
    child_chat TEXT,
    child_run TEXT
);
CREATE INDEX run_actions ON actions(run_id);
CREATE TRIGGER immutable_request BEFORE UPDATE OF id,run_id,proposal ON actions
BEGIN
    SELECT RAISE(ABORT,'Immutable action');
END;
