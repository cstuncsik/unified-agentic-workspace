import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  appendFileSync,
  copyFileSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  symlinkSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";

const notices = readFileSync("THIRD_PARTY_NOTICES.txt", "utf8").replaceAll("\r\n", "\n");
const [index, ...parts] = notices.split(/^----- ([a-f0-9]{12}) -----\n\n/m);

test("every package points to intact, deduplicated, bundled notices", () => {
  const references = new Set();
  for (let i = 0; i < parts.length; i += 2) {
    const hash = createHash("sha256")
      .update(parts[i + 1].trim())
      .digest("hex")
      .slice(0, 12);
    assert.equal(hash, parts[i]);
    assert.ok(!references.has(hash));
    references.add(hash);
  }
  for (const line of index.split("\n").filter((row) => /^(crate|npm) /.test(row))) {
    const [id, license, scope, refs] = line.split(" | ");
    assert.ok(id.includes("@") && license && scope && refs);
    for (const ref of refs.split(", ")) assert.ok(references.has(ref), id);
  }
  assert.ok(references.size > 0);
  const { bundle } = JSON.parse(readFileSync("src-tauri/tauri.conf.json"));
  for (const file of ["LICENSE", "THIRD_PARTY_NOTICES.txt"]) {
    assert.equal(bundle.resources["../" + file], file);
  }
});

test("target-specific libraries, source offers and renderer components remain visible", () => {
  for (const [id, scope] of [
    ["crate webview2-com-sys@", "x86_64-pc-windows-msvc"],
    ["crate objc2@", "aarch64-apple-darwin, x86_64-apple-darwin"],
    ["crate alsa@", "x86_64-unknown-linux-gnu"],
    ["npm @jitl/quickjs-singlefile-browser-release-sync@", "worker"],
    ["npm @fontsource-variable/inter@", "ui"],
    ["npm @fontsource-variable/newsreader@", "ui"],
    ["npm @lucide/vue@", "ui"],
    ["npm react-dom@", "guest"],
    ["npm elkjs@0.11.1", "diagram"],
  ]) {
    assert.ok(
      index.split("\n").some((line) => line.startsWith(id) && line.includes(scope)),
      id,
    );
  }
  assert.match(index, /option-ext-0\.2\.0\.crate/);
  assert.match(index, /github\.com\/kieler\/elkjs\/tree\/[a-f0-9]{40}/);
  assert.doesNotMatch(index, /claude-agent-sdk/);
});

if (process.platform === "linux") {
  test("AppImage inspection distinguishes exact, changed and unknown files without following symlinks", (t) => {
    const dir = mkdtempSync(join(tmpdir(), "uaw-notices-"));
    t.after(() => rmSync(dir, { recursive: true, force: true }));
    const bin = join(dir, "usr/bin");
    mkdirSync(bin, { recursive: true });
    copyFileSync("/usr/bin/true", join(bin, "uaw"));
    copyFileSync("/usr/bin/false", join(bin, "false"));
    copyFileSync("/usr/bin/sort", join(bin, "sort"));
    appendFileSync(join(bin, "sort"), "modified");
    symlinkSync("/usr/bin/cat", join(bin, "cat"));
    const result = execFileSync(process.execPath, ["scripts/appimage-notices.mjs", dir], {
      encoding: "utf8",
    });
    const rows = result
      .split("\n")
      .filter((row) => row.startsWith("{"))
      .map((row) => JSON.parse(row));
    assert.equal(rows.length, 3);
    const find = (name) => rows.find((row) => row.file === "usr/bin/" + name);
    assert.equal(find("false").review, false);
    assert.equal(find("sort").review, true);
    assert.equal(find("uaw").review, true);
  });
}
