// Never use production credentials here. Build both installers from this
// checkout, with a lower-version copy for the upgrade rehearsal.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import {
  assets,
  assemble,
  checkProject,
  checkStaging,
  config,
  read,
  resources,
  verify,
  version,
} from "./manifest.mjs";
import { macTarget, probe, rehearsal, targetDir, tauri, withTestKey } from "./rehearsal.mjs";
import { prepareDeb } from "./debian.mjs";
import { withRustNotices } from "./rust-notices.mjs";

const platform = process.platform;
const mac = platform === "darwin";
const triple = mac ? "universal-apple-darwin" : "";
const bundles = { darwin: "app,dmg", linux: "deb,appimage", win32: "nsis" }[platform];
const bundleRoot = path.join(targetDir, triple, "release/bundle");
const run = (cmd, args) => execFileSync(cmd, args, { stdio: "inherit" });
const notes = read("docs/v1/RELEASE_NOTES_1_0.md");
checkProject();
assert.ok(mac || process.arch === "x64");
assert.ok(
  !fs.existsSync(rehearsal),
  "Choose a fresh CARGO_TARGET_DIR or move the previous rehearsal",
);
const previous = "1.0.0-rc.0";
assert.notEqual(version, previous);
fs.mkdirSync(rehearsal, { recursive: true });

// Isolate the lower-version build so src-tauri, the lockfile and npm package
// version always agree. Share dependency caches, never code or data directories.
function previousSource(root) {
  for (const file of ["package.json", "dist", "src-tauri", ...resources]) {
    fs.cpSync(file, path.join(root, file), {
      recursive: true,
      filter: (entry) => !["target", "gen"].includes(path.basename(entry)),
    });
  }
  for (const file of [
    "package.json",
    "src-tauri/tauri.conf.json",
    "src-tauri/Cargo.toml",
    "src-tauri/Cargo.lock",
  ]) {
    const output = path.join(root, file);
    const original = fs.readFileSync(output, "utf8");
    assert.equal(original.split('"' + version + '"').length, 2);
    fs.writeFileSync(output, original.replace('"' + version + '"', '"' + previous + '"'));
  }
}

function bundle(cwd, release, signing, notices) {
  const overlay = {
    build: { beforeBuildCommand: null },
    bundle: {
      createUpdaterArtifacts: true,
      resources: { ...config.bundle.resources, ...notices },
      ...(mac
        ? {
            macOS: {
              signingIdentity: "-",
              bundleVersion: release === previous ? "1.0.0" : config.bundle.macOS.bundleVersion,
            },
          }
        : {}),
    },
    plugins: { updater: { pubkey: read(signing.key) } },
  };
  tauri(
    [
      "build",
      "--ci",
      "--bundles",
      bundles,
      ...(mac ? ["--target", triple] : []),
      "--config",
      JSON.stringify(overlay),
      "--",
      "--locked",
    ],
    { ...signing.env, CI: "true", CARGO_TARGET_DIR: targetDir },
    "inherit",
    cwd,
  );
}

function build(cwd, release, signing) {
  const out = path.join(rehearsal, release);
  fs.mkdirSync(out);
  withRustNotices(cwd, (notices) => bundle(cwd, release, signing, notices));
  for (const [name, labels] of assets(release)[platform]) {
    const directory = name.endsWith(".tar.gz")
      ? "macos"
      : name.endsWith(".dmg")
        ? "dmg"
        : name.endsWith(".exe")
          ? "nsis"
          : name.endsWith(".deb")
            ? "deb"
            : "appimage";
    const raw = path.join(bundleRoot, directory, name);
    const file = path.join(out, name);
    if (labels.length) verify(probe, signing.key, raw);
    if (name.endsWith(".deb")) {
      prepareDeb(raw, release, file);
      signing.sign(file);
    } else {
      fs.copyFileSync(raw, file);
      if (labels.length) fs.copyFileSync(raw + ".sig", file + ".sig");
    }
  }
  const options = { dir: out, key: signing.key, probe, notes, targets: [platform], release };
  const manifest = assemble(options);
  const file = path.join(out, manifest.name);
  fs.writeFileSync(file, manifest.contents);
  signing.sign(file);
  const checksums = checkStaging(out, manifest, signing.key, probe);
  const checks = path.join(rehearsal, release + ".sha256");
  fs.writeFileSync(checks, checksums);
  assert.equal(
    checkStaging(out, assemble(options), signing.key, probe),
    fs.readFileSync(checks, "utf8"),
  );
  console.log(
    "Verified updater signatures, signed rehearsal manifest and SHA-256 for",
    release,
    "\n" + checksums,
  );
}

withTestKey((signing) => {
  fs.copyFileSync(signing.key, path.join(rehearsal, "fixture.pub"));
  // Run the configured frontend build once and reuse its actual output.
  tauri(["--version"], {}, "inherit");
  run(process.execPath, ["node_modules/vue-tsc/bin/vue-tsc.js", "--noEmit"]);
  run(process.execPath, ["node_modules/vite/bin/vite.js", "build"]);
  run("cargo", [
    "build",
    "--locked",
    "--release",
    "--manifest-path",
    "src-tauri/Cargo.toml",
    "--features",
    "tauri/custom-protocol",
    "--example",
    "release_probe",
    ...(mac ? ["--target", macTarget] : []),
  ]);
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "uaw-previous-"));
  try {
    previousSource(root);
    build(root, previous, signing);
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
  build(process.cwd(), version, signing);
});
