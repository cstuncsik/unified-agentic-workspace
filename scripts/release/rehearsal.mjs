import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { read } from "./manifest.mjs";

export const targetDir = path.resolve(process.env.CARGO_TARGET_DIR ?? "src-tauri/target");
// Keep signed test assets outside CI dependency caches.
export const rehearsal = path.join(process.env.RUNNER_TEMP ?? targetDir, "rehearsal");
export const macTarget = process.arch === "arm64" ? "aarch64-apple-darwin" : "x86_64-apple-darwin";
export const probe = path.join(
  targetDir,
  process.platform === "darwin" ? macTarget : "",
  "release",
  "examples",
  process.platform === "win32" ? "release_probe.exe" : "release_probe",
);

export function tauri(args, extra = {}, stdio = "pipe", cwd = process.cwd()) {
  execFileSync(process.execPath, [path.resolve("node_modules/@tauri-apps/cli/tauri.js"), ...args], {
    cwd,
    stdio,
    env: { ...process.env, ...extra },
  });
}

export function withTestKey(operation) {
  for (const name of Object.keys(process.env)) {
    assert.doesNotMatch(
      name,
      /^(TAURI_SIGNING_|APPLE_|AZURE_SIGNING_|UAW_RELEASE_CHANNEL)/i,
      "Use a clean environment without signing or publishing credentials",
    );
  }
  const temp = fs.mkdtempSync(path.join(os.tmpdir(), "uaw-sign-"));
  try {
    const password = randomUUID();
    const key = path.join(temp, "fixture.key");
    tauri(["signer", "generate", "--ci", "--password", password, "--write-keys", key]);
    const env = {
      TAURI_SIGNING_PRIVATE_KEY: read(key),
      TAURI_SIGNING_PRIVATE_KEY_PASSWORD: password,
    };
    const sign = (file) => tauri(["signer", "sign", file], env);
    return operation({ key: key + ".pub", env, sign });
  } finally {
    fs.rmSync(temp, { recursive: true, force: true });
  }
}
