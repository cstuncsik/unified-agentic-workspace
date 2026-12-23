-- A ceiling on per-message permissions. No mode grants automatic execution.
ALTER TABLE projects ADD COLUMN coding TEXT NOT NULL DEFAULT 'ask'
    CHECK(coding IN ('off','inspect','ask'));
CREATE TRIGGER coding_policy_change AFTER UPDATE OF coding,checkout_id ON projects
WHEN OLD.coding IS NOT NEW.coding OR OLD.checkout_id IS NOT NEW.checkout_id
BEGIN
    UPDATE local_profile SET policy=policy+1;
END;
