// Local assembly only. Neither this module nor the rehearsal has a publish path.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

export const read = (file) => fs.readFileSync(file, "utf8").trim();
export const sha256 = (file) => createHash("sha256").update(fs.readFileSync(file)).digest("hex");
export const config = JSON.parse(read("src-tauri/tauri.conf.json"));
export const { version } = config;
export const all = ["darwin", "win32", "linux"];
export const resources = ["LICENSE", "THIRD_PARTY_NOTICES.txt"];

export function channelFor(release) {
  const match = /^1\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-rc\.(0|[1-9]\d*))?$/.exec(release);
  assert.ok(match, "Expected a 1.x release or numbered release candidate");
  if (match[3]) assert.ok(Number(match[3]) <= 0xffffffff, "Unsupported release candidate number");
  return release.includes("-") ? "preview" : "stable";
}

export function assets(release) {
  const base = "UAW_" + release;
  return {
    darwin: [
      [base + "_universal.dmg", []],
      ["UAW.app.tar.gz", ["darwin-aarch64", "darwin-x86_64"]],
    ],
    win32: [[base + "_x64-setup.exe", ["windows-x86_64"]]],
    linux: [
      [base + "_amd64.AppImage", ["linux-x86_64-appimage"]],
      [base + "_amd64.deb", ["linux-x86_64-deb"]],
    ],
  };
}

export function checkProject() {
  channelFor(version);
  assert.equal(config.productName, "UAW");
  assert.equal(config.identifier, "io.n8n.uaw");
  assert.equal(JSON.parse(read("package.json")).version, version);
  assert.equal(read("src-tauri/Cargo.toml").match(/^version = "([^"]+)"/m)?.[1], version);
  assert.equal(
    read("src-tauri/Cargo.lock").match(/^name = "uaw"\r?\nversion = "([^"]+)"/m)?.[1],
    version,
  );
  assert.equal(config.bundle.createUpdaterArtifacts, false);
  assert.equal(config.plugins?.updater, undefined);
  assert.equal(config.bundle.externalBin, undefined);
  assert.deepEqual(
    config.bundle.resources,
    Object.fromEntries(resources.map((f) => ["../" + f, f])),
  );
  for (const resource of resources) assert.ok(read(resource).length > 1000, resource);
  for (const icon of config.bundle.icon) assert.ok(fs.statSync(path.join("src-tauri", icon)).size);
}

export function verify(probe, key, file) {
  execFileSync(probe, ["verify", key, file, file + ".sig"], { timeout: 45_000, stdio: "pipe" });
}

export function assemble({ dir, key, probe, notes, targets = all, release = version }) {
  const channel = channelFor(release);
  assert.ok(notes.trim().length > 0, "Missing release notes");
  assert.ok(targets.length && new Set(targets).size === targets.length);
  const platforms = {};
  const files = [];
  for (const target of targets) {
    for (const [name, labels] of assets(release)[target]) {
      const file = path.join(dir, name);
      assert.ok(fs.lstatSync(file).isFile() && fs.statSync(file).size > 0, name);
      files.push(name);
      if (!labels.length) continue;
      verify(probe, key, file);
      const signature = read(file + ".sig");
      files.push(name + ".sig");
      const url =
        "https://github.com/cstuncsik/unified-agentic-workspace/releases/download/v" +
        release +
        "/" +
        encodeURIComponent(name);
      for (const label of labels) platforms[label] = { url, signature };
    }
  }
  const name = (targets.length === all.length ? "" : "rehearsal-") + "v1-" + channel + ".json";
  return {
    name,
    files,
    contents: JSON.stringify({ version: release, channel, notes, platforms }, null, 2) + "\n",
  };
}

export function checkStaging(dir, manifest, key, probe) {
  const file = path.join(dir, manifest.name);
  assert.equal(fs.readFileSync(file, "utf8"), manifest.contents);
  verify(probe, key, file);
  const files = [...manifest.files, manifest.name, manifest.name + ".sig"].sort();
  assert.deepEqual(fs.readdirSync(dir).sort(), files, "Unexpected or missing release files");
  return files.map((f) => sha256(path.join(dir, f)) + "  " + f + "\n").join("");
}

// Generate a complete unsigned feed from signed artifacts. After explicit
// offline signing, check the staged files against the trusted public key.
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [mode, dir, key, probe] = process.argv.slice(2);
  assert.ok(
    ["prepare", "verify"].includes(mode) && dir && key && probe,
    "Expected prepare|verify <asset-dir> <trusted-public-key> <probe>",
  );
  checkProject();
  assert.doesNotMatch(
    read("LICENSE"),
    /DRAFT|\[COPYRIGHT HOLDER\]/,
    "Confirm attribution before release",
  );
  // Compare the actual minisign key material, independent of its comment.
  assert.notEqual(
    Buffer.from(read(key), "base64").toString().split(/\r?\n/)[1],
    "RWTr9V0j/jyU/zAWjiopdKKlHEwl1/w/7LsDNfQlE6Rv0z1gKN3VnkSJ",
    "Reserved legacy key",
  );
  const notes = read("docs/v1/RELEASE_NOTES_1_0.md");
  const manifest = assemble({ dir, key, probe, notes });
  if (mode === "prepare") {
    assert.deepEqual(fs.readdirSync(dir).sort(), manifest.files.sort());
    fs.writeFileSync(path.join(dir, manifest.name), manifest.contents, { flag: "wx" });
  } else {
    process.stdout.write(checkStaging(dir, manifest, key, probe));
  }
}
