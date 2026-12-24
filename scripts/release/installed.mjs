// Only for fresh, single-use GitHub-hosted VMs. Release builds intentionally
// ignore UAW_TEST_DATA_DIR, so a temporary directory alone is insufficient.
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import fs from "node:fs";
import { createServer } from "node:http";
import os from "node:os";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import { setTimeout as delay } from "node:timers/promises";
import { legacyFixture } from "../../e2e/legacy-fixture.ts";
import { assets, config, verify, version } from "./manifest.mjs";
import { populate, snapshot } from "./fixtures.mjs";
import { checkLinuxHome } from "./linux-home.mjs";
import { install, inspectImage, linux, mac, powershell, run, windows } from "./packages.mjs";
import { probe, rehearsal } from "./rehearsal.mjs";

assert.equal(process.env.GITHUB_ACTIONS, "true");
assert.equal(process.env.RUNNER_ENVIRONMENT, "github-hosted");
const home = os.homedir();
const data = mac
  ? path.join(home, "Library/Application Support")
  : windows
    ? process.env.APPDATA
    : path.join(home, ".local/share");
const base = path.join(data, config.identifier);
const { seedLegacy, snapshotLegacy, file } = legacyFixture(base);
const database = file("v1/chat.sqlite");
const job = config.identifier + ".v1.wake";
const plist = path.join(home, "Library/LaunchAgents", job + ".plist");
const unit = path.join(home, ".config/systemd/user", job);
const psTask = `
  $name = '${job}.' + [System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value
  $task = Get-ScheduledTask -TaskPath '\\' | Where-Object { $_.TaskName -eq $name }
`;
const absent = (p) => !fs.lstatSync(p, { throwIfNoEntry: false });

function registered() {
  if (windows)
    return powershell(
      psTask +
        `
    if ($task) {
      if ($task.Triggers[0].Repetition.Interval -ne 'PT1M' -or $task.Actions[0].Arguments -ne '--run-due') { throw 'Unexpected task' }
      $task.Actions[0].Execute
    }
  `,
    );
  if (mac) {
    const state = spawnSync("launchctl", ["print", "gui/" + process.getuid() + "/" + job], {
      timeout: 5000,
    });
    if (state.status === 113 && absent(plist)) return "";
    if (state.status !== 0 || absent(plist)) return "transition";
    const wake = JSON.parse(run("plutil", ["-convert", "json", "-o", "-", plist]));
    assert.equal(wake.StartInterval, 60);
    assert.equal(wake.ProgramArguments[1], "--run-due");
    return wake.ProgramArguments[0];
  }
  const status = (name, field) =>
    run("systemctl", ["--user", "show", job + name, "--property=" + field, "--value"]);
  if (
    absent(unit + ".timer") &&
    absent(unit + ".service") &&
    !status(".timer", "FragmentPath") &&
    !status(".service", "FragmentPath")
  )
    return "";
  if (absent(unit + ".service") || status(".timer", "ActiveState") !== "active")
    return "transition";
  const service = fs.readFileSync(unit + ".service", "utf8");
  return service.match(/^ExecStart=":(.*)" --run-due$/m)?.[1] ?? "unexpected";
}

if (linux) {
  assert.ok(absent("/usr/bin/uaw"), "Refusing to replace an existing /usr/bin/uaw");
  checkLinuxHome();
  delete process.env.XDG_DATA_HOME;
  delete process.env.XDG_CONFIG_HOME;
}
if (windows)
  assert.ok(absent(path.join(process.env.LOCALAPPDATA, "UAW")), "Existing Windows installation");
assert.ok(absent(base), "Refusing to touch an existing profile");
assert.equal(registered(), "", "Refusing to touch an existing registration");
const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "uaw-install-")));
let exe;
let calls = 0;
let requestBody = "";
const server = createServer((req, res) => {
  calls++;
  req.on("data", (chunk) => (requestBody += chunk));
  req.on("end", () => {
    res.writeHead(200, { "Content-Type": "text/event-stream" });
    res.end('data: {"choices":[{"delta":{"content":"Morning report"}}]}\n\ndata: [DONE]\n\n');
  });
});

async function until(check, label, timeout = 35_000) {
  const deadline = Date.now() + timeout;
  while (!check()) {
    if (Date.now() >= deadline) throw new Error("Timed out: " + label);
    await delay(500);
  }
}

async function boot(state) {
  const decoy = path.join(root, "decoy");
  const child = spawn(exe, [], {
    stdio: "inherit",
    env: { ...process.env, UAW_TEST_DATA_DIR: decoy },
  });
  const exited = once(child, "exit");
  try {
    await until(() => {
      assert.equal(child.exitCode, null, "Installed app exited during boot");
      return (
        fs.existsSync(database) &&
        fs.existsSync(file("v1/desktop.lock")) &&
        (state === undefined || registered() === state)
      );
    }, "desktop startup and registration");
    await delay(1800);
    assert.equal(child.exitCode, null);
    assert.ok(absent(decoy), "Release app honored a debug data override");
  } finally {
    child.kill();
    await exited;
  }
  // Termination simulates interruption. The Linux journey suite separately
  // exercises Quit via the UI.
}

let db;
try {
  if (linux) inspectImage(root);
  exe = install("1.0.0-rc.0", root);
  run(exe, ["--run-due"]);
  assert.ok(absent(database));
  await boot();
  assert.ok(fs.existsSync(database));
  fs.renameSync(file("v1"), file("clean-v1"));
  seedLegacy();
  const legacy = snapshotLegacy();
  await boot();
  assert.deepEqual(snapshotLegacy(), legacy);
  console.log("Clean boot and populated 0.1.8 profile preservation passed");
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  run(probe, ["seed", database, String(server.address().port)]);
  db = new DatabaseSync(database);
  db.exec("PRAGMA busy_timeout=5000");
  await boot(exe);
  db.exec("UPDATE schedules SET next=unixepoch()-90");
  const occurrence = db.prepare(
    "SELECT status,output,error FROM occurrences WHERE kind='scheduled'",
  );
  await until(
    () => {
      const row = occurrence.get();
      if (row && !["waiting", "running", "completed"].includes(row.status))
        throw new Error(JSON.stringify(row));
      return row?.status === "completed";
    },
    "recurring wake after GUI exit",
    135_000,
  );
  assert.equal(occurrence.get().output, "Morning report");
  await until(
    () => !fs.readdirSync(file("v1")).some((f) => f.startsWith("worker-")),
    "worker exit",
  );
  run(exe, ["--run-due"]);
  assert.equal(occurrence.all().length, 1);
  assert.equal(calls, 1);
  assert.match(requestBody, /Brief me/);
  console.log(
    "Recurring OS wake with no GUI produced one completed result and one loopback effect",
  );

  const moved = path.join(root, "Moved UAW");
  fs.mkdirSync(moved);
  if (mac) {
    fs.renameSync(path.join(root, "UAW.app"), path.join(moved, "UAW.app"));
    exe = path.join(moved, "UAW.app/Contents/MacOS/uaw");
  } else {
    fs.copyFileSync(exe, path.join(moved, path.basename(exe)));
    exe = path.join(moved, path.basename(exe));
  }
  await boot(exe);
  populate(db, file);
  const saved = snapshot(db, file);
  const source = path.join(
    rehearsal,
    version,
    assets(version)[process.platform].find(([, labels]) => labels.length)[0],
  );
  const damaged = path.join(root, "damaged");
  fs.copyFileSync(source + ".sig", damaged + ".sig");
  fs.writeFileSync(damaged, "interrupted transfer");
  const key = path.join(rehearsal, "fixture.pub");
  assert.throws(() => verify(probe, key, damaged));
  verify(probe, key, source);
  await boot(exe);
  assert.deepEqual(snapshot(db, file), saved);
  db.close();
  db = null;
  const oldCopy = exe;
  exe = install(version, root);
  await boot(exe);
  const stale = spawnSync(oldCopy, ["--remove-scheduler"], { timeout: 30_000 });
  assert.equal(stale.status, 1, "An old copy must refuse to unregister the new worker");
  assert.equal(registered(), exe);
  db = new DatabaseSync(database);
  assert.deepEqual(snapshot(db, file), saved);
  assert.deepEqual(snapshotLegacy(), legacy);
  assert.equal(calls, 1);
  console.log(
    "Move, damaged-update rejection, recovery and preview installer upgrade preserved both profiles",
  );

  db.exec("UPDATE schedules SET state='disabled'");
  await boot("");
  db.exec("UPDATE schedules SET state='enabled'");
  await boot(exe);
  db.close();
  db = null;
  if (windows) {
    run(path.join(path.dirname(exe), "uninstall.exe"), ["/S"]);
    await until(() => absent(exe), "NSIS removal");
  } else {
    run(exe, ["--remove-scheduler"]);
    if (linux) run("sudo", ["dpkg", "--remove", "uaw"]);
    else fs.rmSync(path.join(root, "UAW.app"), { recursive: true });
  }
  assert.ok(absent(exe));
  assert.equal(registered(), "");
  assert.deepEqual(snapshotLegacy(), legacy);
  db = new DatabaseSync(database, { readOnly: true });
  assert.deepEqual(snapshot(db, file), saved);
  assert.ok(!fs.readdirSync(file("v1")).some((f) => f.startsWith("worker-")));
  console.log(
    "Disable, re-enable, uninstall, retained v1 and legacy state and scheduler cleanup passed",
  );
} finally {
  server.close();
  db?.close();
  if (exe && fs.existsSync(exe)) spawnSync(exe, ["--remove-scheduler"], { timeout: 30_000 });
  assert.equal(registered(), "");
  fs.rmSync(base, { recursive: true, force: true, maxRetries: 4 });
  fs.rmSync(root, { recursive: true, force: true, maxRetries: 4 });
}
