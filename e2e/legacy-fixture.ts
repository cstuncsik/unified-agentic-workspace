import { createHash } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";

export function legacyFixture(base: string) {
  const file = (name: string) => path.join(base, name);
  const legacyDirs = ["worktrees", "transcripts", "keystore"];

  function seedLegacy() {
    for (const dir of legacyDirs) fs.mkdirSync(file(dir));
    fs.writeFileSync(file("worktrees/notes.md"), "Uncommitted work");
    fs.writeFileSync(file("transcripts/run.jsonl"), '{"type":"result","summary":"Edited"}\n');
    fs.writeFileSync(file("keystore/reference"), "fixture");
    fs.writeFileSync(file("config.json"), '{"terminal":{"fontSize":33}}');

    const db = new DatabaseSync(file("uaw.sqlite"));
    const migrations = path.resolve("src-tauri/src/db/migrations");
    db.exec(
      "CREATE TABLE schema_migrations(version INTEGER PRIMARY KEY, name TEXT, applied_at TEXT)",
    );
    for (const sql of fs
      .readdirSync(migrations)
      .filter((f) => f.endsWith(".sql"))
      .sort()) {
      db.exec(fs.readFileSync(path.join(migrations, sql), "utf8"));
      const version = Number(sql.slice(0, 4));
      const name = version === 1 ? "init_workspaces" : sql.slice(5, -4);
      db.prepare("INSERT INTO schema_migrations VALUES (?, ?, CURRENT_TIMESTAMP)").run(
        version,
        name,
      );
    }
    db.exec(`
    INSERT INTO workspaces VALUES ('w','Legacy','code','{}','old','old');
    INSERT INTO events VALUES ('e','w','agent.exited','{"status":"exited"}','old');
    INSERT INTO provider_accounts VALUES ('a','w','anthropic','api-key','Fixture','reference','old','old');
  `);
    db.prepare("INSERT INTO projects VALUES ('p','w','Legacy','code',?,'old','old')").run(
      JSON.stringify({ test_command: 'echo check > "$UAW_TEST_DATA_DIR/command-ran"' }),
    );
    const tree = file("worktrees");
    db.prepare(
      "INSERT INTO repository_sources VALUES ('r','w','p','Fixture',?,'main',1,'old','old')",
    ).run(file("missing-repo"));
    db.prepare(
      `INSERT INTO coding_workspaces VALUES
      ('tree','w','p','r',NULL,?,?,'feature','main','agent-running','old','old')`,
    ).run(file("missing-repo"), tree);
    db.prepare(
      `INSERT INTO agent_sessions VALUES
      ('run','w','tree','claude-agent-sdk','fixture','exited',0,?,'old','old','a',NULL,'sdk','edit')`,
    ).run(file("transcripts/run.jsonl"));
    db.close();
  }

  function snapshotLegacy() {
    const files = ["uaw.sqlite", "config.json"];
    for (const dir of legacyDirs) {
      for (const entry of fs.readdirSync(file(dir))) files.push(path.join(dir, entry));
    }
    return files.map((name) => ({
      name,
      modified: fs.statSync(file(name)).mtimeMs,
      digest: createHash("sha256")
        .update(fs.readFileSync(file(name)))
        .digest("hex"),
    }));
  }

  return { seedLegacy, snapshotLegacy, file };
}
