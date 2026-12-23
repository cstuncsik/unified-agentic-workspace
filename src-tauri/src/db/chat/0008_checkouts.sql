-- Paths can disappear or be reused. A new filesystem object at an old
-- location must never inherit the old attachment or ownership.
CREATE TABLE repositories (
    id TEXT PRIMARY KEY NOT NULL,
    common TEXT NOT NULL,
    identity TEXT NOT NULL,
    UNIQUE(common,identity)
);
CREATE TABLE checkouts (
    id TEXT PRIMARY KEY NOT NULL,
    repository TEXT NOT NULL REFERENCES repositories(id),
    path TEXT NOT NULL,
    git_dir TEXT NOT NULL,
    identity TEXT NOT NULL,
    branch TEXT,
    kind TEXT NOT NULL CHECK(kind IN ('primary','user','managed')),
    retiring INTEGER NOT NULL DEFAULT 0,
    UNIQUE(repository,identity)
);
ALTER TABLE conversations ADD COLUMN checkout_id TEXT REFERENCES checkouts(id);
ALTER TABLE projects ADD COLUMN checkout_id TEXT REFERENCES checkouts(id);
CREATE INDEX checkout_chats ON conversations(checkout_id);
CREATE INDEX checkout_projects ON projects(checkout_id);

-- Removing a reference (including deleting its owner) has no filesystem
-- effect. Only explicit cleanup of an unreferenced checkout can retire it.
CREATE TRIGGER checkout_change AFTER UPDATE OF checkout_id ON conversations
WHEN OLD.checkout_id IS NOT NEW.checkout_id
BEGIN
    UPDATE conversations SET scope_revision=scope_revision+1 WHERE id=NEW.id;
END;
CREATE TRIGGER project_checkout_change AFTER UPDATE OF checkout_id ON projects
WHEN OLD.checkout_id IS NOT NEW.checkout_id
BEGIN
    UPDATE projects SET revision=revision+1 WHERE id=NEW.id;
END;

-- Another process can open a chat while an explicit cleanup runs Git.
-- Reject new references during that window even on inherited selections.
CREATE TRIGGER chat_checkout_available BEFORE INSERT ON conversations
WHEN NEW.checkout_id IS NOT NULL
BEGIN
    SELECT RAISE(ABORT,'Checkout retiring') WHERE EXISTS(
        SELECT 1 FROM checkouts WHERE id=NEW.checkout_id AND retiring);
END;
CREATE TRIGGER chat_checkout_selected BEFORE UPDATE OF checkout_id ON conversations
WHEN NEW.checkout_id IS NOT NULL
BEGIN
    SELECT RAISE(ABORT,'Checkout retiring') WHERE EXISTS(
        SELECT 1 FROM checkouts WHERE id=NEW.checkout_id AND retiring);
END;
CREATE TRIGGER project_checkout_selected BEFORE UPDATE OF checkout_id ON projects
WHEN NEW.checkout_id IS NOT NULL
BEGIN
    SELECT RAISE(ABORT,'Checkout retiring') WHERE EXISTS(
        SELECT 1 FROM checkouts WHERE id=NEW.checkout_id AND retiring);
END;
