// Probe an embedded debug app without a WebDriver,
// privileged test command, production test hook or change to the built dist.
import { spawn, spawnSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join, relative, resolve } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { setTimeout as delay } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import { build as buildFrontend } from "vite";

const workspace = fileURLToPath(new URL("../..", import.meta.url));
const windows = process.platform === "win32";
const token = randomUUID();
const root = mkdtempSync(join(tmpdir(), "uaw-artifacts-"));
const profile = join(root, "profile");
const database = join(profile, "v1", "chat.sqlite");
// Tauri can parse an absolute Windows drive letter as a URL. Always stage
// beside the crate and pass a relative path, even with TEMP on another drive.
const crate = join(workspace, "src-tauri");
const dist = join(crate, "target", "probe-" + token);
let connections = 0;
const canary = createServer((_, response) => response.writeHead(204).end());
canary.on("connection", () => connections++);
let app;

async function build() {
  await buildFrontend({ root: workspace, build: { outDir: dist }, logLevel: "warn" });
  const index = join(dist, "index.html");
  const page = readFileSync(index, "utf8");
  writeFileSync(
    index,
    page.replace("</body>", '<script type="module" src="/probe.js"></script></body>'),
  );
  const test = readFileSync(new URL("artifacts-ui.js", import.meta.url), "utf8");
  writeFileSync(
    join(dist, "probe.js"),
    test.replace("PROBE_TOKEN", token).replace("PROBE_PORT", String(canary.address().port)),
  );
  const config = JSON.parse(readFileSync(join(workspace, "src-tauri/tauri.conf.json"), "utf8"));
  const overrides = {
    identifier: "io.n8n.uaw.preview-probe",
    build: { frontendDist: relative(crate, dist) },
    app: { windows: [{ ...config.app.windows[0], incognito: true }] },
  };
  // Keep the instrumented build out of the regular debug and release profiles.
  const compiled = spawnSync(
    "cargo",
    [
      "build",
      "--locked",
      "--bin",
      "uaw",
      "--features",
      "tauri/custom-protocol",
      "--profile",
      "artifactprobe",
      "--config",
      'profile.artifactprobe.inherits="dev"',
      "--config",
      "profile.artifactprobe.debug=0",
      "--manifest-path",
      "src-tauri/Cargo.toml",
    ],
    {
      cwd: workspace,
      stdio: "inherit",
      env: {
        ...process.env,
        CARGO_PROFILE_ARTIFACTPROBE_DEBUG_ASSERTIONS: "true",
        TAURI_CONFIG: JSON.stringify(overrides),
      },
    },
  );
  if (compiled.status !== 0) throw new Error("Could not build the debug preview probe.");
  return resolve(
    workspace,
    process.env.CARGO_TARGET_DIR || "src-tauri/target",
    "artifactprobe",
    windows ? "uaw.exe" : "uaw",
  );
}

function environment() {
  const env = {};
  for (const name of [
    "PATH",
    "LANG",
    "SystemRoot",
    "SystemDrive",
    "ProgramFiles",
    "ProgramFiles(x86)",
    "WINDIR",
    "ComSpec",
    "ProgramData",
  ]) {
    if (process.env[name]) env[name] = process.env[name];
  }
  mkdirSync(profile);
  const home = join(root, "home");
  mkdirSync(home);
  return {
    ...env,
    HOME: home,
    CFFIXED_USER_HOME: home,
    USERPROFILE: home,
    LOCALAPPDATA: home,
    APPDATA: home,
    TMPDIR: root,
    TEMP: root,
    TMP: root,
    WEBVIEW2_USER_DATA_FOLDER: join(root, "webview"),
    UAW_TEST_DATA_DIR: profile,
  };
}

async function verify() {
  let authorized = false;
  let stage = "starting the embedded webview";
  for (let i = 0; i < 900; i++) {
    await delay(100);
    if (app.exitCode !== null || app.signalCode)
      throw new Error("The test app exited before completing the probe.");
    if (connections) throw new Error("A preview contacted the loopback sentinel.");
    if (!existsSync(database)) continue;
    const db = new DatabaseSync(database);
    try {
      db.exec("PRAGMA busy_timeout = 1000");
      // Arm only a freshly created disposable profile. A stray launch of the
      // probe binary cannot run the UI test against some other database.
      if (!authorized) {
        if (!db.prepare("SELECT 1 FROM sqlite_schema WHERE name='artifacts'").get()) continue;
        db.prepare("UPDATE local_profile SET new_draft_selection=?").run(token);
        authorized = true;
      }
      const result = db.prepare("SELECT new_draft FROM local_profile").get().new_draft;
      // Do not print uncontrolled text from either the webview or database.
      if (
        !/^probe:(?:failed-)?(?:open|react|isolation|stop|restart|timeout|syntax|runtime|import|markdown|code|html|svg|mermaid|passed)(?:-create|-edit|-render|-failed|-timeout|-unavailable)?$/.test(
          result,
        )
      )
        continue;
      stage = result.slice(6);
      if (stage.startsWith("failed-")) break;
      if (stage !== "passed") continue;
      const count = db
        .prepare(
          `SELECT
          (SELECT COUNT(*) FROM runs) + (SELECT COUNT(*) FROM actions) +
          (SELECT COUNT(*) FROM accounts) + (SELECT COUNT(*) FROM prompts) AS unexpected,
          (SELECT COUNT(*) FROM artifacts WHERE draft IS NOT NULL) AS recovered`,
        )
        .get();
      if (count.unexpected !== 0 || count.recovered !== 6)
        throw new Error("Unexpected native activity or missing artifact draft.");
      return;
    } finally {
      db.close();
    }
  }
  throw new Error("No successful in-app result. Last stage: " + stage);
}

try {
  await new Promise((ok, fail) => canary.once("error", fail).listen(0, "127.0.0.1", ok));
  const binary = await build();
  app = spawn(binary, [], { cwd: root, env: environment(), stdio: "ignore" });
  await new Promise((ok, fail) => app.once("error", fail).once("spawn", ok));
  await verify();
  console.log(
    `${process.platform}: six formats, React and HTML interaction, denied host access, zero loopback connections, Stop and recovery passed.`,
  );
} finally {
  if (app?.pid && app.exitCode === null && !app.signalCode) {
    const exit = new Promise((resolve) => app.once("exit", resolve));
    const force = setTimeout(() => app.kill("SIGKILL"), 3000);
    // WebView2 may keep writing to the probe's private profile after the
    // host exits. Stop only this disposable app and its descendants.
    if (
      !windows ||
      spawnSync("taskkill", ["/PID", String(app.pid), "/T", "/F"], {
        windowsHide: true,
        timeout: 10000,
      }).status !== 0
    )
      app.kill();
    await exit;
    clearTimeout(force);
  }
  canary.close();
  canary.closeAllConnections();
  rmSync(dist, { recursive: true, force: true });
  // Rescan from the root if a late profile write raced directory traversal.
  for (let attempt = 0; ; attempt++) {
    try {
      rmSync(root, { recursive: true, force: true });
      break;
    } catch (error) {
      if (!windows || !["EBUSY", "ENOTEMPTY", "EPERM"].includes(error.code) || attempt >= 20)
        throw error;
      await delay(500);
    }
  }
}
