// Opt-in only. Run with UAW quit. Schedule a marker, never the user's app.
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";

assert.ok(["darwin", "linux"].includes(process.platform), "Needs launchd or systemd --user");
function checkQuit() {
  const { status } = spawnSync("pgrep", ["-i", "-x", "uaw"]);
  assert.equal(status, 1, "Quit UAW before running this probe (pgrep required)");
}

checkQuit();
const label = `io.n8n.uaw.probe.${randomUUID()}`;
const dir = mkdtempSync(join(tmpdir(), "uaw-schedule-"));
const marker = join(dir, "fired");
let unload;
try {
  if (process.platform === "darwin") {
    const domain = `gui/${process.getuid()}`;
    const plist = join(dir, "probe.plist");
    // Nothing is installed in LaunchAgents. Remove the in-memory job even
    // if verification fails.
    const path = marker.replaceAll("&", "&amp;").replaceAll("<", "&lt;");
    writeFileSync(
      plist,
      `<plist version="1.0"><dict>
      <key>Label</key><string>${label}</string>
      <key>ProgramArguments</key><array><string>/usr/bin/touch</string><string>${path}</string></array>
      <key>StartInterval</key><integer>3</integer>
      <key>LaunchOnlyOnce</key><true/>
    </dict></plist>`,
    );
    execFileSync("launchctl", ["bootstrap", domain, plist]);
    unload = () => {
      // LaunchOnlyOnce generally removes the job immediately (ESRCH).
      const { status } = spawnSync("launchctl", ["bootout", `${domain}/${label}`]);
      assert.ok(status === 0 || status === 3, `Could not unload ${label}`);
    };
  } else {
    execFileSync("systemd-run", [
      "--user",
      "--collect",
      "--on-active=2s",
      "--timer-property=AccuracySec=1s",
      "--timer-property=RemainAfterElapse=false",
      `--unit=${label}`,
      "/usr/bin/touch",
      marker,
    ]);
  }
  const deadline = Date.now() + 20_000;
  while (!existsSync(marker) && Date.now() < deadline) await delay(500);
  assert.ok(existsSync(marker), "Scheduled marker did not appear");
  checkQuit();
  console.log("Scheduled marker created with UAW quit");
} finally {
  try {
    unload?.();
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}
