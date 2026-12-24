import assert from "node:assert/strict";
import fs from "node:fs";
import { sha256 } from "./manifest.mjs";

export function populate(db, file) {
  db.exec(`
    BEGIN;
    INSERT INTO conversations(id,updated_at,title,draft) VALUES('c','now','Earlier chat','private draft');
    INSERT INTO file_blobs VALUES(1,X'4142','hash');
    INSERT INTO file_sources(id,lineage,chat_id,name,size,version,hash,mime,mode,status,blob_id)
      VALUES('f','f','c','file.txt',2,1,'hash','text/plain','direct','ready',1);
    INSERT INTO artifacts(chat_id,id,title,selected,updated_at) VALUES('c','a','Notes','v','now');
    INSERT INTO artifact_revisions VALUES('c','a','v',1,'markdown','Saved',NULL,'user','now',NULL,NULL,0);
    INSERT INTO occurrences(id,schedule_id,version,mode,kind,due,status)
      SELECT 'ask',id,version,'ask','manual',unixepoch(),'approval' FROM schedules;
    INSERT INTO schedule_approvals(id,occurrence,proposal) VALUES('hold','ask','{}');
    COMMIT;
  `);
  fs.writeFileSync(file("v1/config.json"), '{"terminal":{"fontSize":17}}');
}

export function snapshot(db, file) {
  const rows = [
    "conversations",
    "runs",
    "message_parts",
    "file_sources",
    "file_blobs",
    "artifacts",
    "artifact_revisions",
    "occurrences",
    "schedule_approvals",
    "accounts",
    "schedules",
  ];
  assert.equal(db.prepare("PRAGMA integrity_check").get().integrity_check, "ok");
  assert.deepEqual(db.prepare("PRAGMA foreign_key_check").all(), []);
  return [
    sha256(file("v1/config.json")),
    ...rows.map((t) => db.prepare("SELECT * FROM " + t + " ORDER BY rowid").all()),
  ];
}
