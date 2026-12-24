// The model, search and MCP share a loopback listener. Every assertion reads
// what reached the corresponding route. No timer releases a pending stream.
import { once } from "node:events";
import { createServer, type ServerResponse } from "node:http";
import type { AddressInfo } from "node:net";

export const source = "https://island.example/park";
export const hours = "09:00–18:00";
export const pier = "Pier 6 at 07:15";
const protocol = "2026-07-28";
const timetable = {
  name: "timetable",
  description: "Look up the next island ferry departure for a pier.",
  annotations: { readOnlyHint: true, destructiveHint: false },
  inputSchema: {
    type: "object",
    properties: { pier: { type: "integer", minimum: 1 } },
    required: ["pier"],
    additionalProperties: false,
  },
};

interface Request {
  model: string;
  messages: { role: string; content: string; tool_call_id?: string }[];
  tools?: { function: { name: string } }[];
}
interface Call {
  name: string;
  arguments: object;
}

function model(request: Request, res: ServerResponse, stopped: () => void) {
  const { messages, tools } = request;
  const last = messages.map((m) => m.role).lastIndexOf("user");
  const prompt = messages[last].content;
  const results = messages.slice(last + 1).filter((m) => m.role === "tool");
  const data = results.map((m) => m.content).join("\n");
  res.writeHead(200, { "Content-Type": "text/event-stream" });
  const send = (delta: object, finish_reason: string | null = null) =>
    res.write(
      "data: " + JSON.stringify({ choices: [{ index: 0, delta, finish_reason }] }) + "\n\n",
    );
  const finish = (reason: string) => {
    send({}, reason);
    const usage = { prompt_tokens: 84, completion_tokens: 22 };
    res.end("data: " + JSON.stringify({ choices: [], usage }) + "\n\ndata: [DONE]\n\n");
  };
  function answer(content: string) {
    send({ content });
    finish("stop");
  }
  function propose(...calls: Call[]) {
    // Interleave fragments to exercise reconstruction by call index.
    send({
      tool_calls: calls.map(({ name }, index) => ({
        index,
        type: "function",
        id: "remote-id-" + index,
        function: { name, arguments: "{" },
      })),
    });
    send({
      tool_calls: calls.map((call, index) => ({
        index,
        function: { arguments: JSON.stringify(call.arguments).slice(1) },
      })),
    });
    finish("tool_calls");
  }
  send({ reasoning_content: "private-reasoning" });
  if (prompt === "Update the harbor guide") {
    if (!results.length)
      return propose({
        name: "patch_file",
        arguments: { path: "harbor.txt", before: "Pier 4", after: "Pier 6" },
      });
    if (results.length === 1)
      return propose({
        name: "delegate",
        arguments: {
          goal: "Review the wording “Departure from Pier 6”",
          context: [0],
          checkout: "current",
          agent: "custom",
          tools: [],
          requests: 1,
          seconds: 45,
        },
      });
    return answer(
      data.includes("verified")
        ? "The harbor guide now lists **Pier 6**. The local agent checked the change."
        : "Review pending.",
    );
  }
  if (prompt === "Test and commit the change") {
    if (!results.length)
      return propose({ name: "run_tests", arguments: { program: "/bin/sh", args: ["verify.sh"] } });
    if (results.length === 1)
      return propose({
        name: "git_commit",
        arguments: { paths: ["harbor.txt"], message: "Update the departure pier" },
      });
    return answer("The route check passed. The guide is committed.");
  }
  if (prompt === "Wait for the tide" || prompt === "Queue a second writer") {
    if (!results.length)
      return propose({
        name: "run_command",
        arguments: { program: "/bin/sleep", args: [prompt === "Wait for the tide" ? "90" : "0"] },
      });
    return answer("Checkout available.");
  }
  if (prompt.includes("Check the night ferry")) {
    res.once("close", stopped);
    send({ content: "Reading the timetable" });
    return;
  }
  if (prompt.includes("Check ferry departures")) {
    if (!results.length)
      return propose({ name: "web_search", arguments: { query: "Island ferry departures" } });
    if (results.length === 1)
      return propose({
        name: "delegate",
        arguments: { goal: "Check the night ferry", tools: [], seconds: 120, requests: 1 },
      });
    return answer("Ferry times are still unconfirmed. Check the timetable before leaving.");
  }
  if (prompt.includes("Find the park hours")) {
    if (!results.length)
      return propose({ name: "web_search", arguments: { query: "Island park hours" } });
    return answer(
      data.includes(source) && data.includes(hours)
        ? "Island Park is open **" + hours + "** daily. See the [visitor guide](" + source + ")."
        : "Park hours could not be verified.",
    );
  }
  if (prompt.includes("Plan an island visit")) {
    if (!results.length)
      return propose(
        {
          name: "delegate",
          arguments: {
            goal: "Check ferry departures",
            tools: ["delegate"],
            seconds: 180,
            requests: 4,
          },
        },
        {
          name: "delegate",
          arguments: {
            goal: "Find the park hours",
            tools: ["web_search"],
            account: "Studio",
            model: "mistral",
            seconds: 180,
            requests: 3,
          },
        },
      );
    return answer(
      data.includes(hours)
        ? "Visit **Island Park** between **" + hours + "**. Check the return ferry before boarding."
        : "The researchers could not confirm the opening hours.",
    );
  }
  if (prompt.includes("Check the pier")) {
    const name = tools?.find((t) => t.function.name.endsWith("_timetable"))?.function.name;
    if (name && !results.length) return propose({ name, arguments: { pier: 6 } });
    return answer(
      data.includes(pier) ? "The ferry leaves **" + pier + "**." : "No departure confirmed.",
    );
  }
  answer("I can help plan the next part of your visit.");
}

export async function toolsFixture() {
  const requests: Request[] = [];
  const toolCalls: Call[] = [];
  const queries: string[] = [];
  let stopped = false;
  let holdQuery = false;
  const server = createServer(async (req, res) => {
    const url = new URL(req.url!, "http://127.0.0.1");
    const json = (value: object) => {
      res.writeHead(200, { "Content-Type": "application/json" });
      res.end(JSON.stringify(value));
    };
    if (req.method === "GET" && url.pathname === "/search") {
      queries.push(url.searchParams.get("q") ?? "");
      // Simulate an observable external action followed by a worker crash
      // before the client can receive a response.
      if (holdQuery) {
        holdQuery = false;
        return;
      }
      const result = {
        url: source,
        title: "Island Park visitor guide",
        content: "The park is open daily from " + hours + ".",
      };
      if (req.headers["x-subscription-token"])
        return json({ web: { results: [{ ...result, description: result.content }] } });
      return json({ results: [result] });
    }
    if (req.method !== "POST") return res.writeHead(405).end();
    let body = "";
    for await (const chunk of req) body += chunk;
    if (url.pathname === "/v1/chat/completions") {
      const request: Request = JSON.parse(body);
      requests.push(request);
      return model(request, res, () => {
        stopped = true;
      });
    }
    if (url.pathname !== "/mcp") return res.writeHead(404).end();
    const { id, method, params } = JSON.parse(body);
    const tool = { name: params.name, arguments: params.arguments };
    if (method === "tools/call") toolCalls.push(tool);
    if (req.headers["mcp-method"] !== method || req.headers["mcp-protocol-version"] !== protocol)
      return res.writeHead(400).end();
    const done = (data: object) =>
      json({ jsonrpc: "2.0", id, result: { resultType: "complete", ...data } });
    if (method === "server/discover")
      return done({
        supportedVersions: [protocol],
        capabilities: { tools: {} },
        _meta: { "io.modelcontextprotocol/serverInfo": { name: "River transit", version: "1.0" } },
      });
    if (method === "tools/list") return done({ tools: [timetable] });
    if (method === "tools/call" && tool.name === timetable.name && tool.arguments.pier === 6)
      return done({ content: [{ type: "text", text: pier }] });
    return json({ jsonrpc: "2.0", id, error: { code: -32602, message: "Unexpected call" } });
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  const origin = "http://127.0.0.1:" + (server.address() as AddressInfo).port;
  return {
    base: origin + "/v1",
    mcp: origin + "/mcp",
    search: origin + "/search",
    requests,
    toolCalls,
    queries,
    holdNextQuery() {
      holdQuery = true;
    },
    get stopped() {
      return stopped;
    },
    close() {
      server.close();
      server.closeAllConnections();
    },
  };
}
