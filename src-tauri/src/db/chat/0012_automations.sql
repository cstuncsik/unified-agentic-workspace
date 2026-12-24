ALTER TABLE local_profile ADD COLUMN desktop_preferences TEXT;

-- Only a reviewed desktop edit can replace a grant. Targets and references
-- are deliberately not cascading foreign keys. A removed source fails closed.
CREATE TABLE schedules (
    id TEXT PRIMARY KEY NOT NULL,
    version INTEGER NOT NULL,
    plan TEXT NOT NULL,
    grant_hash TEXT NOT NULL,
    agent TEXT,
    consent INTEGER NOT NULL,
    state TEXT NOT NULL CHECK(state IN ('enabled','paused','disabled','finished')),
    next INTEGER,
    CHECK(json_extract(plan,'$.mode')!='unrestricted' OR consent=version)
);
CREATE INDEX next_wake ON schedules(next) WHERE state='enabled';

-- An occurrence is also the root run ID. History survives chat deletion.
CREATE TABLE occurrences (
    id TEXT PRIMARY KEY NOT NULL,
    schedule_id TEXT NOT NULL REFERENCES schedules(id),
    version INTEGER NOT NULL,
    mode TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('scheduled','manual','retry')),
    retry_of TEXT REFERENCES occurrences(id),
    due INTEGER NOT NULL,
    missed INTEGER NOT NULL DEFAULT 0,
    started INTEGER,
    finished INTEGER,
    owner TEXT,
    heartbeat INTEGER,
    deadline INTEGER,
    remaining INTEGER,
    stop_requested INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL CHECK(status IN
      ('waiting','running','approval','completed','failed','stopped','uncertain','skipped')),
    chat_id TEXT,
    output TEXT NOT NULL DEFAULT '',
    error TEXT,
    usage TEXT,
    actions TEXT NOT NULL DEFAULT '[]',
    continuation TEXT
);
CREATE UNIQUE INDEX scheduled_instant ON occurrences(schedule_id,due) WHERE kind='scheduled';
CREATE INDEX queue ON occurrences(status,due);
ALTER TABLE runs ADD COLUMN occurrence TEXT REFERENCES occurrences(id);
ALTER TABLE runs ADD COLUMN stop_requested INTEGER NOT NULL DEFAULT 0;
CREATE INDEX by_occurrence ON runs(occurrence);
CREATE TRIGGER inherit_worker AFTER INSERT ON runs WHEN NEW.parent_run_id IS NOT NULL
BEGIN
    UPDATE runs SET occurrence=(SELECT occurrence FROM runs WHERE id=NEW.parent_run_id)
    WHERE id=NEW.id;
END;

-- Keep a separate durable decision log. Chat deletion can remove actions.
CREATE TABLE schedule_approvals (
    id TEXT PRIMARY KEY NOT NULL,
    occurrence TEXT NOT NULL REFERENCES occurrences(id),
    proposal TEXT NOT NULL,
    decision TEXT,
    decided INTEGER
);
CREATE TRIGGER remember_proposal AFTER INSERT ON actions
WHEN (SELECT occurrence FROM runs WHERE id=NEW.run_id) IS NOT NULL
BEGIN
    INSERT INTO schedule_approvals(id,occurrence,proposal,decision,decided)
    SELECT NEW.id,occurrence,NEW.proposal,NEW.decision,
        CASE WHEN NEW.decision IS NOT NULL THEN unixepoch() END FROM runs WHERE id=NEW.run_id;
END;
CREATE TRIGGER remember_decision AFTER UPDATE OF decision ON actions WHEN OLD.decision IS NULL
BEGIN
    UPDATE schedule_approvals SET decision=NEW.decision,decided=unixepoch() WHERE id=NEW.id;
END;
