-- A connection grants read access to github.com only. Never reuse a provider key.
CREATE TABLE github_connection (
    id INTEGER PRIMARY KEY CHECK(id = 1),
    login TEXT NOT NULL,
    key_ref TEXT NOT NULL
);
CREATE TABLE github_pulls (
    host TEXT NOT NULL CHECK(host = 'github.com'),
    repository TEXT NOT NULL COLLATE NOCASE,
    number INTEGER NOT NULL CHECK(number > 0),
    summary TEXT,
    PRIMARY KEY(host, repository, number)
);
CREATE TABLE github_links (
    chat TEXT PRIMARY KEY NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    host TEXT NOT NULL,
    repository TEXT NOT NULL COLLATE NOCASE,
    number INTEGER NOT NULL,
    FOREIGN KEY(host, repository, number) REFERENCES github_pulls(host, repository, number)
);

-- A chat keeps its association even if the checkout is missing or the branch
-- is deleted. Choosing a different checkout starts a new lookup.
CREATE TRIGGER github_checkout AFTER UPDATE OF checkout_id ON conversations
WHEN OLD.checkout_id IS NOT NEW.checkout_id
BEGIN
    DELETE FROM github_links WHERE chat=NEW.id;
END;

-- Deleting the last referencing chat or changing its link also drops private
-- cached metadata. A second chat may still need that same PR while offline.
CREATE INDEX github_link_target ON github_links(host,repository,number);
CREATE TRIGGER github_release AFTER DELETE ON github_links
BEGIN
    DELETE FROM github_pulls
    WHERE host=OLD.host AND repository=OLD.repository AND number=OLD.number
      AND NOT EXISTS (SELECT 1 FROM github_links WHERE host=OLD.host
                      AND repository=OLD.repository AND number=OLD.number);
END;
