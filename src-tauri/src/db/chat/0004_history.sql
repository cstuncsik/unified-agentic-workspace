-- Conversation links organize navigation only. Deleting a chat detaches its
-- immediate children. Fork identifiers are provenance, not foreign keys.
ALTER TABLE conversations ADD COLUMN parent_id TEXT REFERENCES conversations(id) ON DELETE SET NULL;
ALTER TABLE conversations ADD COLUMN relation TEXT NOT NULL DEFAULT 'root'
    CHECK (relation IN ('root','child','fork'));
ALTER TABLE conversations ADD COLUMN fork_point TEXT
    CHECK ((relation='fork') = (fork_point IS NOT NULL));
ALTER TABLE conversations ADD COLUMN title TEXT NOT NULL DEFAULT 'New chat';
ALTER TABLE conversations ADD COLUMN manual_title INTEGER NOT NULL DEFAULT 0;
ALTER TABLE conversations ADD COLUMN starred INTEGER NOT NULL DEFAULT 0;
ALTER TABLE conversations ADD COLUMN archived INTEGER NOT NULL DEFAULT 0;
ALTER TABLE conversations ADD COLUMN expanded INTEGER NOT NULL DEFAULT 0;
ALTER TABLE conversations ADD COLUMN draft TEXT NOT NULL DEFAULT '';
ALTER TABLE conversations ADD COLUMN draft_selection TEXT NOT NULL DEFAULT '';
ALTER TABLE conversations ADD COLUMN review_draft INTEGER NOT NULL DEFAULT 0;
CREATE INDEX chat_children ON conversations(parent_id);

ALTER TABLE local_profile ADD COLUMN selected_chat TEXT REFERENCES conversations(id) ON DELETE SET NULL;
ALTER TABLE local_profile ADD COLUMN new_draft TEXT NOT NULL DEFAULT '';
ALTER TABLE local_profile ADD COLUMN new_draft_selection TEXT NOT NULL DEFAULT '';
UPDATE local_profile SET selected_chat=(SELECT id FROM conversations ORDER BY updated_at DESC,rowid DESC LIMIT 1);

-- Preserve the 0.3 title from the selected path, even if the first prompt
-- has been edited and other variants exist.
WITH RECURSIVE path(chat,run) AS (
    SELECT id,head FROM conversations
    UNION ALL
    SELECT chat,r.parent FROM path JOIN runs r ON r.id=run WHERE r.parent IS NOT NULL
)
UPDATE conversations AS c SET title=substr(m.body,1,80)
FROM path JOIN runs r ON path.run=r.id AND r.parent IS NULL
JOIN message_parts m ON m.run_id=r.id AND m.role='user' AND m.position=0
WHERE path.chat=c.id;

-- Test on insert as well as update. A deferred FK alone cannot rule out a
-- cycle formed when the last node of a group is inserted.
CREATE TRIGGER conversation_insert AFTER INSERT ON conversations WHEN NEW.parent_id IS NOT NULL
BEGIN
    SELECT RAISE(ABORT,'Invalid parent') WHERE NEW.id=NEW.parent_id
        OR NOT EXISTS (SELECT 1 FROM conversations WHERE id=NEW.parent_id);
END;
CREATE TRIGGER conversation_parent BEFORE UPDATE OF parent_id ON conversations WHEN NEW.parent_id IS NOT NULL
BEGIN
    SELECT RAISE(ABORT,'Invalid parent') WHERE NOT EXISTS (SELECT 1 FROM conversations WHERE id=NEW.parent_id);
    SELECT RAISE(ABORT,'Conversation cycle') WHERE NEW.id IN (
        WITH RECURSIVE ancestors(id) AS (
            SELECT NEW.parent_id
            UNION
            SELECT c.parent_id FROM conversations c JOIN ancestors a ON c.id=a.id
        ) SELECT id FROM ancestors
    );
END;

-- Only visible, immutable text and public attribution are copied. This is
-- not a run, does not contribute to usage and survives deleting the source.
CREATE TABLE fork_turns (
    conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    position        INTEGER NOT NULL,
    source_run      TEXT NOT NULL,
    destination     TEXT NOT NULL,
    prompt          TEXT NOT NULL,
    reply           TEXT NOT NULL,
    status          TEXT NOT NULL CHECK(status IN ('completed','stopped','failed','interrupted')),
    error           TEXT,
    usage           TEXT NOT NULL,
    prompt_only     INTEGER NOT NULL,
    prompt_excluded INTEGER NOT NULL,
    reply_excluded  INTEGER NOT NULL,
    PRIMARY KEY(conversation_id,position),
    UNIQUE(conversation_id,source_run)
);
CREATE TRIGGER immutable_fork BEFORE UPDATE ON fork_turns
BEGIN
    SELECT RAISE(ABORT,'Immutable fork');
END;

-- runs.parent remains the same-chat predecessor for 0.3 variants. A future
-- delegate's caller is a separate execution edge, never a navigation edge.
ALTER TABLE runs ADD COLUMN parent_run_id TEXT REFERENCES runs(id) ON DELETE SET NULL;
ALTER TABLE runs ADD COLUMN actor TEXT NOT NULL DEFAULT 'user';
CREATE INDEX child_runs ON runs(parent_run_id);
