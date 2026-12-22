import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { fileURLToPath } from "node:url";
import { createInterface } from "node:readline";
import { test } from "node:test";

const windows = process.platform === "win32";
const options = {
  env: windows ? { SystemRoot: process.env.SystemRoot } : {},
  stdio: ["pipe", "pipe", "inherit"],
};

test("initialize, discover and call a local MCP stdio tool", { timeout: 5000 }, async (t) => {
  const server = spawn(
    process.execPath,
    [fileURLToPath(new URL("mcp-fixture.mjs", import.meta.url))],
    options,
  );
  t.after(() => server.kill());
  const closed = once(server, "close");
  const lines = createInterface({ input: server.stdout })[Symbol.asyncIterator]();

  async function rpc(id, method, params = {}) {
    server.stdin.write(JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n");
    if (!id) return;
    const response = JSON.parse((await lines.next()).value);
    assert.equal(response.jsonrpc, "2.0");
    assert.equal(response.id, id);
    return response.result;
  }

  const protocolVersion = "2025-06-18";
  const init = await rpc(1, "initialize", {
    protocolVersion,
    capabilities: {},
    clientInfo: { name: "probe", version: "1" },
  });
  assert.equal(init.protocolVersion, protocolVersion);
  assert.ok(init.capabilities.tools);
  await rpc(undefined, "notifications/initialized");
  const { tools } = await rpc(2, "tools/list");
  assert.equal(tools[0].name, "ping");
  const { content } = await rpc(3, "tools/call", { name: tools[0].name, arguments: {} });
  assert.deepEqual(content, [{ type: "text", text: "pong" }]);
  server.stdin.end();
  assert.deepEqual(await closed, [0, null]);
});

test("stop a dummy process and its descendant", { timeout: 5000 }, async (t) => {
  // The group leader waits for its child so a PID 1 without a reaper (e.g.
  // a container) does not inherit zombies. The child exits after 10s if orphaned.
  const leader = spawn(
    process.execPath,
    [
      "-e",
      `
    require('node:child_process').spawn(process.execPath,
      ['-e', 'console.log(process.pid); setTimeout(() => {}, 10000)'], { stdio: 'inherit' });
    process.on('SIGTERM', () => {});
  `,
    ],
    { ...options, detached: !windows },
  );
  const closed = once(leader, "close");
  function stop(signal) {
    if (windows) execFileSync("taskkill", ["/PID", String(leader.pid), "/T", "/F"]);
    else process.kill(-leader.pid, signal);
  }
  t.after(() => {
    if (leader.exitCode === null && leader.signalCode === null) stop("SIGKILL");
  });
  const [pid] = await once(createInterface({ input: leader.stdout }), "line");
  assert.match(pid, /^\d+$/);
  process.kill(Number(pid), 0);
  stop("SIGTERM");
  await closed;
  for (const exited of [leader.pid, Number(pid)]) {
    assert.throws(() => process.kill(exited, 0), { code: "ESRCH" });
  }
});
