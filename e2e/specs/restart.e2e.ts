import { $, browser, expect } from "@wdio/globals";
import { createHash } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";

// WDIO imports specs after beforeSession creates the empty test directory and
// before the driver starts the application. A Mocha before() would be too late.
const base = process.env.UAW_TEST_DATA_DIR!;
if (!base || fs.readdirSync(base).length) throw new Error("Expected a fresh WDIO profile");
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
    db.prepare("INSERT INTO schema_migrations VALUES (?, ?, CURRENT_TIMESTAMP)").run(version, name);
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

seedLegacy();
const original = snapshotLegacy();

async function expectShell(theme: string, launches: number) {
  const message = await $('textarea[aria-label="Message"]');
  await message.waitForDisplayed({ timeout: 30_000 });
  expect(await message.getValue()).toBe("");
  expect(await browser.execute(() => document.documentElement.className)).toBe(
    `theme-renascent-${theme}`,
  );
  expect(await browser.execute(() => localStorage.getItem("uaw.v1.theme"))).toBe(theme);
  expect(snapshotLegacy()).toEqual(original);
  expect(fs.readdirSync(base).filter((name) => name.startsWith("uaw.sqlite-"))).toEqual([]);
  expect(fs.existsSync(file("command-ran"))).toBe(false);
  expect(fs.existsSync(file("v1/keystore"))).toBe(false);
  for (const dir of ["attachments", "worktrees", "transcripts"]) {
    expect(fs.readdirSync(file(`v1/${dir}`))).toEqual([]);
  }
  if (process.platform === "linux") {
    const pids = fs.readFileSync(file("launches"), "utf8").trim().split("\n");
    expect(new Set(pids).size).toBe(launches);
  }
  const db = new DatabaseSync(file("v1/chat.sqlite"), { readOnly: true });
  try {
    expect(db.prepare("SELECT id FROM local_profile").all()).toEqual([{ id: 1 }]);
    expect(db.prepare("SELECT name FROM sqlite_master WHERE name = 'workspaces'").all()).toEqual(
      [],
    );
  } finally {
    db.close();
  }
}

describe("isolated desktop profile", () => {
  it("restarts beside a populated 0.1 profile and preserves the new settings", async () => {
    await expectShell("dark", 1);
    await browser.execute(() => localStorage.setItem("uaw.theme", "system"));
    await $("button*=Settings").click();
    const font = await $('[data-testid="font-size"]');
    await font.waitForExist();
    expect(await font.getValue()).toBe("13");
    await $('[data-testid="theme-light"]').click();
    await font.setValue("16");
    await $('[data-testid="settings-save"]').click();
    await browser.waitUntil(() => fs.existsSync(file("v1/config.json")));

    await browser.reloadSession();
    await expectShell("light", 2);
    await $("button*=Settings").click();
    await expect($('[data-testid="font-size"]')).toHaveValue("16");

    // Losing the new preference must fall back to the new default without
    // reading, overwriting or clearing the 0.1 theme.
    await browser.execute(() => localStorage.removeItem("uaw.v1.theme"));
    await browser.reloadSession();
    await expectShell("dark", 3);
    expect(await browser.execute(() => localStorage.getItem("uaw.theme"))).toBe("system");
  });
});
