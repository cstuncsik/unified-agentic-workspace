import { spawn, type ChildProcess } from "node:child_process";
import { fileURLToPath } from "node:url";
import path from "node:path";
import os from "node:os";
import fs from "node:fs";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const windows = process.platform === "win32";

// The test data override and file keystore require a debug build.
const application = path.resolve(
  process.env.UAW_BIN ??
    path.join(__dirname, "src-tauri/target/debug", windows ? "uaw.exe" : "uaw"),
);

let tauriDriver: ChildProcess | undefined;
let sessionDir: string | undefined;

export const config: WebdriverIO.Config = {
  hostname: "127.0.0.1",
  port: 4444,
  specs: ["./e2e/specs/**/*.e2e.ts"],
  // tauri-driver proxies a single native WebDriver session; parallel windows are not supported.
  maxInstances: 1,
  capabilities: [
    {
      // Consumed by tauri-driver, not part of the standard capability set.
      "tauri:options": { application },
    } as unknown as WebdriverIO.Capabilities,
  ],
  // Avoid logging message and dummy key values from WebDriver commands.
  logLevel: "warn",
  framework: "mocha",
  reporters: ["spec"],
  mochaOpts: {
    ui: "bdd",
    // The app cold-starts a real window and SQLite db, so allow generous time.
    timeout: 120_000,
  },

  onPrepare: () => {
    if (!fs.existsSync(application)) {
      throw new Error(
        `Tauri binary not found at ${application}. Build it first with "pnpm e2e:build".`,
      );
    }
  },

  // This hook runs once per spec worker before Mocha loads the test module.
  // Keep the same disposable profile and webview storage across reloadSession().
  beforeSession: (config, capabilities, specs: string[], cid) => {
    const specName = path.basename(specs?.[0] ?? "spec").replace(/[^a-z0-9]+/gi, "-");
    sessionDir = fs.mkdtempSync(path.join(os.tmpdir(), `uaw-e2e-${specName}-`));
    const data = path.join(sessionDir, "data");
    const base = path.join(data, "io.n8n.uaw");
    fs.mkdirSync(base, { recursive: true });
    process.env.UAW_TEST_DATA_DIR = base;

    // Only forward the environment needed by the desktop and driver. In
    // particular, don't pass provider keys or the user's home to the app.
    const env: NodeJS.ProcessEnv = {
      PATH: process.env.PATH,
      DISPLAY: process.env.DISPLAY,
      XAUTHORITY: process.env.XAUTHORITY,
      LANG: process.env.LANG,
      WEBKIT_DISABLE_COMPOSITING_MODE: process.env.WEBKIT_DISABLE_COMPOSITING_MODE,
      WEBKIT_DISABLE_DMABUF_RENDERER: process.env.WEBKIT_DISABLE_DMABUF_RENDERER,
      HOME: sessionDir,
      XDG_DATA_HOME: data,
      XDG_CONFIG_HOME: path.join(sessionDir, "config"),
      XDG_CACHE_HOME: path.join(sessionDir, "cache"),
      XDG_RUNTIME_DIR: sessionDir,
      UAW_TEST_DATA_DIR: base,
      // Simulate stale 0.1 overrides. New code must ignore all five.
      UAW_DB_PATH: path.join(base, "uaw.sqlite"),
      UAW_CONFIG_PATH: path.join(base, "config.json"),
      UAW_WORKTREES_DIR: path.join(base, "worktrees"),
      UAW_TRANSCRIPTS_DIR: path.join(base, "transcripts"),
      UAW_KEYSTORE_DIR: path.join(base, "keystore"),
    };

    if (specs.some((file) => file.endsWith("artifacts.e2e.ts"))) env.UAW_E2E_EXPORT = "1";
    if (specs.some((file) => file.endsWith("github.e2e.ts"))) env.UAW_TEST_GITHUB_PORT = "18793";
    if (specs.some((file) => file.endsWith("coding.e2e.ts"))) {
      fs.mkdirSync(path.join(base, "v1"), { recursive: true });
      fs.writeFileSync(
        path.join(base, "v1", "config.json"),
        JSON.stringify({
          agents: {
            custom: {
              bin: path.resolve(__dirname, "scripts/feasibility/agent-fixture.sh"),
              args: [],
            },
          },
        }),
      );
    }
    if (!windows && specs.some((file) => file.endsWith("chat.e2e.ts"))) {
      // Simulate available, logged-in CLIs. Even a version/login probe or
      // fallback after a rejected API key is a regression for ordinary chat.
      const bin = path.join(sessionDir, "bin");
      fs.mkdirSync(bin);
      for (const name of ["claude", "codex", "gemini"]) {
        fs.writeFileSync(
          path.join(bin, name),
          '#!/bin/sh\necho invoked >> "$UAW_TEST_DATA_DIR/cli-ran"\necho "Logged in"\n',
          { mode: 0o700 },
        );
      }
      env.PATH = bin + path.delimiter + env.PATH;
    }

    if (windows) {
      Object.assign(env, {
        SystemRoot: process.env.SystemRoot,
        TEMP: sessionDir,
        TMP: sessionDir,
        USERPROFILE: sessionDir,
        APPDATA: data,
        LOCALAPPDATA: path.join(sessionDir, "local"),
        WEBVIEW2_USER_DATA_FOLDER: path.join(sessionDir, "webview2"),
      });
    }
    if (process.platform === "linux" && specs.some((file) => file.endsWith("restart.e2e.ts"))) {
      // tauri-driver needs WebKitWebDriver on PATH. Give only the actual app
      // an empty search path, no checkout, and a tripwire for login discovery.
      env.SHELL = path.join(sessionDir, "sh");
      env.UAW_BINARY = application;
      fs.writeFileSync(env.SHELL, '#!/bin/sh\necho login > "$UAW_TEST_DATA_DIR/command-ran"\n', {
        mode: 0o700,
      });
      const launcher = path.join(sessionDir, "launch");
      fs.writeFileSync(
        launcher,
        `#!/bin/sh
set -eu
cd "$HOME"
export PATH="$HOME/empty"
echo $$ >> "$UAW_TEST_DATA_DIR/launches"
exec "$UAW_BINARY" "$@"
`,
        { mode: 0o700 },
      );
      Object.assign(capabilities, { "tauri:options": { application: launcher } });
    }

    // A failed test can leave the previous WebKit process shutting down.
    // Never attach a new spec to the previous worker's disposable profile.
    const worker = Number(cid.split("-").at(-1));
    const port = 4444 + 2 * worker;
    config.port = port;
    tauriDriver = spawn(
      "tauri-driver",
      ["--port", String(port), "--native-port", String(port + 1)],
      {
        env,
        stdio: [null, process.stdout, process.stderr],
      },
    );
  },

  afterSession: () => {
    tauriDriver?.kill();
    if (sessionDir) {
      try {
        fs.rmSync(sessionDir, { recursive: true, force: true });
      } catch {
        // best-effort; the dir is in the OS temp space
      }
    }
  },
};
