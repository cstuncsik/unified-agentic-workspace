// Hosted runner shells may set XDG_*_HOME even if the user manager uses
// defaults. Never change the manager, touch another home or hide a prior job.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";

export function checkHomes(home, shell, manager) {
  assert.equal(shell.HOME, home, "Runner shell HOME differs from the OS account");
  assert.equal(manager.HOME ?? home, home, "User manager HOME differs from the OS account");
  const defaults = {
    XDG_DATA_HOME: path.join(home, ".local/share"),
    XDG_CONFIG_HOME: path.join(home, ".config"),
  };
  for (const [key, root] of Object.entries(defaults)) {
    assert.equal(path.resolve(manager[key] || root), root, "Nondefault user manager " + key);
    assert.ok(!shell[key] || path.isAbsolute(shell[key]), "Relative shell " + key);
    const paths =
      key === "XDG_DATA_HOME"
        ? ["io.n8n.uaw"]
        : ["systemd/user/io.n8n.uaw.v1.wake.timer", "systemd/user/io.n8n.uaw.v1.wake.service"];
    for (const parent of new Set([root, shell[key] || root])) {
      for (const name of paths) {
        const file = path.join(parent, name);
        assert.ok(
          !fs.lstatSync(file, { throwIfNoEntry: false }),
          "Refusing existing runner path " + file,
        );
      }
    }
  }
}

export function checkLinuxHome() {
  assert.equal(process.platform, "linux");
  assert.equal(process.env.GITHUB_ACTIONS, "true");
  assert.equal(process.env.RUNNER_ENVIRONMENT, "github-hosted");
  // Filter the manager output in memory. Never include environment values
  // in diagnostics, even on a nonzero exit.
  const result = spawnSync("/usr/bin/systemctl", ["--user", "show-environment"], {
    encoding: "utf8",
    timeout: 10000,
  });
  assert.equal(result.status, 0, "User systemd manager unavailable");
  const manager = {};
  for (const [, key, value] of result.stdout.matchAll(
    /^(HOME|XDG_DATA_HOME|XDG_CONFIG_HOME)=(.*)$/gm,
  )) {
    manager[key] = value;
  }
  checkHomes(os.userInfo().homedir, process.env, manager);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) checkLinuxHome();
