import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";
import {
  assets,
  assemble,
  checkProject,
  checkStaging,
  channelFor,
  read,
  version,
} from "./manifest.mjs";
import { populate, snapshot } from "./fixtures.mjs";
import { probe as releaseProbe, withTestKey } from "./rehearsal.mjs";
import { debianVersion } from "./debian.mjs";
import { rustNotices, withRustNotices } from "./rust-notices.mjs";

const probe = fs.existsSync(releaseProbe)
  ? releaseProbe
  : path.resolve(
      "src-tauri/target/debug/examples",
      process.platform === "win32" ? "release_probe.exe" : "release_probe",
    );

test("release rehearsal is read-only, pinned and detached from tags, secrets and uploads", () => {
  const workflow = read(".github/workflows/release.yml");
  assert.doesNotMatch(
    workflow,
    /secrets\.|pull_request_target|\bpush:|\bwrite\b|gh release|upload-artifact|tauri-action/,
  );
  assert.match(workflow, /permissions:\s+contents: read/);
  const actions = workflow.split("\n").filter((line) => line.includes("uses:"));
  assert.ok(actions.length > 0);
  for (const action of actions) assert.match(action, /@[a-f\d]{40}\b/);
  assert.match(workflow, /persist-credentials: false/);
  assert.match(workflow, /cache-targets: false/);
  assert.match(workflow, /cache-bin: false/);
  checkProject();
});

test("Rust notices use local portable paths and clean up on both success and failure", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "uaw-notice-test-"));
  const source = path.join(root, "src-tauri");
  fs.mkdirSync(source);
  try {
    const originals = Object.entries(rustNotices());
    withRustNotices(root, (resources) => {
      assert.equal(Object.keys(resources).length, originals.length);
      for (const [original, target] of originals) {
        const [relative] = Object.keys(resources).filter((key) => resources[key] === target);
        assert.match(relative, /^rust-notices-\w+\/rust\//);
        assert.doesNotMatch(relative, /[:\\]|\.\./);
        assert.deepEqual(fs.readFileSync(path.join(source, relative)), fs.readFileSync(original));
      }
    });
    assert.deepEqual(fs.readdirSync(source), []);
    assert.throws(
      () =>
        withRustNotices(root, () => {
          throw new Error("bundle failed");
        }),
      /bundle failed/,
    );
    assert.deepEqual(fs.readdirSync(source), []);
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test("reject unsupported channels and order Debian previews before stable", () => {
  for (const release of [
    "0.1.8",
    "1.0.0-dev.0",
    "1.0.0-rc",
    "1.0.0-rc.01",
    "1.0.0-rc.4294967296",
    "1.0.01",
    "1.0.0+42",
    "1.0.0-rc.1/latest.json",
  ])
    assert.throws(() => channelFor(release));
  assert.equal(channelFor("1.0.0"), "stable");
  assert.equal(channelFor("1.0.0-rc.1"), "preview");
  assert.equal(debianVersion("1.0.0-rc.1"), "1.0.0~rc.1");
  assert.equal(debianVersion("1.0.0"), "1.0.0");
});

test("all five platforms require signed assets, a complete signed manifest and release notes", () => {
  assert.ok(fs.existsSync(probe), "Build the release_probe example first");
  withTestKey(({ key, sign }) => {
    const dir = path.join(path.dirname(key), "assets");
    fs.mkdirSync(dir);
    const file = (name) => path.join(dir, name);
    for (const [name, labels] of Object.values(assets(version)).flat()) {
      fs.writeFileSync(file(name), name);
      if (labels.length) sign(file(name));
    }
    const options = { dir, key, probe, notes: read("docs/v1/RELEASE_NOTES_1_0.md") };
    assert.throws(() => assemble({ ...options, notes: "" }));
    const manifest = assemble(options);
    assert.equal(manifest.name, "v1-" + channelFor(version) + ".json");
    const data = JSON.parse(manifest.contents);
    assert.deepEqual(Object.keys(data.platforms).sort(), [
      "darwin-aarch64",
      "darwin-x86_64",
      "linux-x86_64-appimage",
      "linux-x86_64-deb",
      "windows-x86_64",
    ]);
    assert.deepEqual(data.platforms["darwin-aarch64"], data.platforms["darwin-x86_64"]);
    assert.doesNotMatch(manifest.contents, /latest\.json|releases\/latest/);
    const check = () => checkStaging(dir, manifest, key, probe);
    assert.throws(check);
    fs.writeFileSync(file(manifest.name), manifest.contents);
    assert.throws(check);
    sign(file(manifest.name));
    assert.equal(check().trim().split("\n").length, 11);
    fs.appendFileSync(file(manifest.name), " ");
    assert.throws(check);
    fs.writeFileSync(file(manifest.name), manifest.contents);
    fs.writeFileSync(file("latest.json"), "unexpected");
    assert.throws(check);
    fs.appendFileSync(file("UAW.app.tar.gz"), "corruption");
    assert.throws(() => assemble(options));
    fs.unlinkSync(file("UAW.app.tar.gz"));
    assert.throws(() => assemble(options));
  });
});

test("restoring a closed profile recovers data and approvals after database damage", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "uaw-lifecycle-"));
  const file = (name) => path.join(root, name);
  const profile = file("v1");
  const database = file("v1/chat.sqlite");
  fs.mkdirSync(profile);
  let db = new DatabaseSync(database);
  try {
    db.exec("PRAGMA journal_mode=WAL");
    const chat = "src-tauri/src/db/chat";
    for (const name of fs
      .readdirSync(chat)
      .filter((n) => n.endsWith(".sql"))
      .sort())
      db.exec(read(path.join(chat, name)));
    db.exec("INSERT INTO schedules VALUES('s',1,'{}','hash',NULL,1,'enabled',100)");
    populate(db, file);
    const expected = snapshot(db, file);
    db.close();
    fs.cpSync(profile, file("backup"), { recursive: true });
    fs.writeFileSync(database, "damaged");
    fs.writeFileSync(file("v1/config.json"), "{}");
    db = new DatabaseSync(database);
    assert.throws(() => snapshot(db, file), /not a database/);
    db.close();
    fs.renameSync(profile, file("damaged"));
    fs.cpSync(file("backup"), profile, { recursive: true });
    db = new DatabaseSync(database);
    assert.deepEqual(snapshot(db, file), expected);
    assert.equal(fs.readFileSync(file("damaged/chat.sqlite"), "utf8"), "damaged");
    assert.equal(
      db.prepare("SELECT status FROM occurrences WHERE id='ask'").get().status,
      "approval",
    );
  } finally {
    if (db.isOpen) db.close();
    fs.rmSync(root, { recursive: true, force: true });
  }
});
