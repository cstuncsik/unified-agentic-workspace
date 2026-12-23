-- v1 projects have no workspace, repository, execution or credential requirements.
CREATE TABLE projects (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    instructions TEXT NOT NULL,
    memory_enabled INTEGER NOT NULL DEFAULT 0,
    revision INTEGER NOT NULL DEFAULT 1
);
ALTER TABLE conversations ADD COLUMN project_id TEXT REFERENCES projects(id) ON DELETE SET NULL;
ALTER TABLE conversations ADD COLUMN temporary INTEGER NOT NULL DEFAULT 0;
ALTER TABLE conversations ADD COLUMN scope_revision INTEGER NOT NULL DEFAULT 0;
CREATE INDEX project_chats ON conversations(project_id);
CREATE TRIGGER membership_change AFTER UPDATE OF project_id ON conversations
WHEN OLD.project_id IS NOT NEW.project_id
BEGIN
    UPDATE conversations SET scope_revision = scope_revision + 1 WHERE id=NEW.id;
END;

CREATE TABLE prompts (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    body TEXT NOT NULL
);
ALTER TABLE local_profile ADD COLUMN personal_enabled INTEGER NOT NULL DEFAULT 0;
ALTER TABLE local_profile ADD COLUMN memory_revision INTEGER NOT NULL DEFAULT 0;
CREATE TABLE memories (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT REFERENCES projects(id) ON DELETE CASCADE,
    body TEXT NOT NULL,
    provenance TEXT NOT NULL,
    revision INTEGER NOT NULL DEFAULT 1
);
CREATE INDEX memory_scope ON memories(project_id);

-- runs.context remains the ordered 0.4 text history. Supplement it with
-- versioned references, never extra copies of memory or document bodies.
ALTER TABLE runs ADD COLUMN sources TEXT NOT NULL DEFAULT '[]';
ALTER TABLE fork_turns ADD COLUMN sources TEXT NOT NULL DEFAULT '[]';

-- Choices survive a variant change, an edit of an earlier turn and restart.
-- Store opaque identities only. Labels come from the currently eligible data.
CREATE TABLE exclusions (
    chat_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    part_id TEXT NOT NULL,
    PRIMARY KEY (chat_id, part_id)
);

-- A 0.4 manifest lists only the parts that were shared. Recover omissions
-- at every edge, including alternatives off the selected path. Comparing a
-- predecessor's manifest plus its new pair avoids walking the whole tree.
WITH offered(chat, run, part) AS (
    SELECT r.conversation_id, r.id, j.value
      FROM runs r JOIN runs prev ON prev.id=r.parent, json_each(prev.context) j
    UNION ALL
    SELECT r.conversation_id, r.id, m.id
      FROM runs r JOIN message_parts m ON m.run_id=r.parent
     WHERE m.body<>''
    UNION ALL
    SELECT r.conversation_id, r.id, f.source_run || '/user'
      FROM runs r JOIN fork_turns f ON f.conversation_id=r.conversation_id
     WHERE r.parent IS NULL
    UNION ALL
    SELECT r.conversation_id, r.id, f.source_run || '/assistant'
      FROM runs r JOIN fork_turns f ON f.conversation_id=r.conversation_id
     WHERE r.parent IS NULL AND f.reply<>''
), omitted AS (
    SELECT * FROM offered
    EXCEPT
    SELECT r.conversation_id, r.id, j.value FROM runs r, json_each(r.context) j
)
INSERT OR IGNORE INTO exclusions(chat_id,part_id)
    SELECT chat,part FROM omitted
    UNION ALL
    SELECT conversation_id,source_run || '/user' FROM fork_turns WHERE prompt_excluded
    UNION ALL
    SELECT conversation_id,source_run || '/assistant' FROM fork_turns WHERE reply_excluded;
