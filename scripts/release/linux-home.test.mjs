import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { checkHomes } from "./linux-home.mjs";

test("hosted Linux preflight compares user-manager and shell roots and rejects prior jobs", () => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "uaw-homes-"));
  const data = path.join(home, ".local/share");
  const shell = { HOME: home, XDG_DATA_HOME: data, XDG_CONFIG_HOME: path.join(home, "alternate") };
  try {
    checkHomes(home, shell, {});
    checkHomes(home, shell, { HOME: home, XDG_DATA_HOME: data + "/" });
    assert.throws(() => checkHomes(home, shell, { HOME: home + "/other" }), /manager HOME/);
    assert.throws(
      () => checkHomes(home, shell, { XDG_CONFIG_HOME: shell.XDG_CONFIG_HOME }),
      /manager XDG_CONFIG_HOME/,
    );
    const units = path.join(shell.XDG_CONFIG_HOME, "systemd/user");
    fs.mkdirSync(units, { recursive: true });
    fs.writeFileSync(path.join(units, "io.n8n.uaw.v1.wake.timer"), "other");
    assert.throws(() => checkHomes(home, shell, {}), /existing runner path/);
    fs.mkdirSync(path.join(data, "io.n8n.uaw"), { recursive: true });
    assert.throws(() => checkHomes(home, { HOME: home }, {}), /existing runner path/);
  } finally {
    fs.rmSync(home, { recursive: true, force: true });
  }
});
