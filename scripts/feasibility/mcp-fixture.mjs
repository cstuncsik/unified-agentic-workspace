// Local stdio peer with one deterministic tool and no external resources.
import assert from "node:assert/strict";
import { createInterface } from "node:readline";

let ready = false;
for await (const line of createInterface({ input: process.stdin })) {
  const { id, method, params } = JSON.parse(line);
  function reply(result) {
    console.log(JSON.stringify({ jsonrpc: "2.0", id, result }));
  }
  switch (method) {
    case "server/discover":
      console.log(
        JSON.stringify({
          jsonrpc: "2.0",
          id,
          error: { code: -32601, message: "Method not found" },
        }),
      );
      break;
    case "initialize":
      reply({
        protocolVersion: "2025-06-18",
        capabilities: { tools: {} },
        serverInfo: { name: "fixture", version: "1" },
      });
      break;
    case "notifications/initialized":
      ready = true;
      break;
    case "tools/list":
      assert.ok(ready);
      reply({ tools: [{ name: "ping", inputSchema: { type: "object", properties: {} } }] });
      break;
    case "tools/call":
      assert.ok(ready);
      assert.equal(params.name, "ping");
      reply({ content: [{ type: "text", text: "pong" }] });
      break;
    default:
      throw new Error("Unsupported fixture request");
  }
}
