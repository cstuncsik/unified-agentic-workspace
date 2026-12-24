// Isolated repository with a real fork-shaped remote configuration. Neither
// remote is contacted. Only the debug app's GitHub REST origin is loopback.
import { execFileSync } from "node:child_process";
import { once } from "node:events";
import fs from "node:fs";
import { createServer } from "node:http";
import path from "node:path";

const branch = "fix/empty-search";
const base = "harbor/atlas";
const head = "lena/atlas";
const port = 18793;
export const githubToken = "fixture-github-token";
export const githubTitle = "Show a useful empty state in search";
export const pullUrl = "https://github.com/harbor/atlas/pull/68";
export const question = "Review the search update";
type State =
  | "draft"
  | "open"
  | "closed"
  | "merged"
  | "offline"
  | "unauthorized"
  | "missing"
  | "ambiguous";

export async function githubFixture() {
  const root = path.join(process.env.UAW_TEST_DATA_DIR!, "..", "atlas");
  fs.mkdirSync(root);
  function git(...args: string[]) {
    execFileSync("git", args, {
      cwd: root,
      stdio: "pipe",
      env: {
        PATH: process.env.PATH,
        SystemRoot: process.env.SystemRoot,
        GIT_CONFIG_GLOBAL: process.platform === "win32" ? "NUL" : "/dev/null",
        GIT_CONFIG_NOSYSTEM: "1",
        HOME: root,
      },
    });
  }
  git("init", "-b", branch);
  git("remote", "add", "origin", "git@github.com:" + head + ".git");
  git("remote", "add", "upstream", "https://github.com/" + base);
  fs.writeFileSync(path.join(root, "search.md"), "No matching places. Try another name.\n");
  git("add", "search.md");
  git(
    "-c",
    "user.name=Fixture",
    "-c",
    "user.email=fixture@example.test",
    "commit",
    "-m",
    "Add empty state",
  );
  const session = {
    state: "draft" as State,
    requests: [] as string[],
    rejected: 0,
    prompts: 0,
    checks: 3,
  };
  const server = createServer((req, res) => {
    const url = new URL(req.url!, "http://127.0.0.1");
    const reject = () => {
      ++session.rejected;
      res.writeHead(400).end();
    };
    if (req.method === "POST" && url.pathname === "/v1/chat/completions") {
      if (req.headers.authorization) return reject();
      req.resume();
      session.prompts++;
      const content = [
        "The empty state should help people try another search without losing their filters.",
        "",
        "- **No results** — suggest a shorter place name.",
        "- **No connection** — offer to try again.",
        "- **Keyboard** — keep focus in the search field.",
        "",
        "Check the two messages at a narrow width before merging.",
      ].join("\n");
      res.writeHead(200, { "Content-Type": "text/event-stream" });
      res.end(
        "data: " + JSON.stringify({ choices: [{ delta: { content } }] }) + "\n\ndata: [DONE]\n\n",
      );
      return;
    }
    if (
      req.method !== "GET" ||
      req.headers.authorization !== "Bearer " + githubToken ||
      req.headers["x-github-api-version"] !== "2026-03-10"
    )
      return reject();
    const json = (value: unknown) => {
      res.writeHead(200, { "Content-Type": "application/json" }).end(JSON.stringify(value));
    };
    if (url.pathname === "/user") return json({ login: "lena" });
    session.requests.push(url.pathname);
    const state = session.state;
    if (state === "offline") return res.destroy();
    if (state === "unauthorized") return res.writeHead(401).end();
    const sha = state === "draft" ? "bc40fb99".repeat(5) : "ef513cb7".repeat(5);
    const pr = {
      number: 68,
      title: githubTitle,
      state: state === "closed" || state === "merged" ? "closed" : "open",
      merged_at: state === "merged" ? "2026-12-12T11:24:30Z" : null,
      draft: state === "draft",
      base: { repo: { full_name: base } },
      head: { repo: state === "merged" ? null : { full_name: head }, ref: branch, sha },
      html_url: "file:///invalid",
    };
    switch (url.pathname) {
      case "/repos/" + base + "/pulls":
        if (
          url.searchParams.get("head") !== "lena:" + branch ||
          url.searchParams.get("state") !== "all"
        )
          return reject();
        return json(
          state === "missing" ? [] : state === "ambiguous" ? [pr, { ...pr, number: 69 }] : [pr],
        );
      case "/repos/" + base + "/pulls/68":
        return json(pr);
      case "/repos/" + base + "/pulls/68/reviews":
        return json([{ state: "APPROVED", user: { id: 9 }, commit_id: sha }]);
      case "/repos/" + base + "/commits/" + sha + "/check-runs":
        return json({
          total_count: session.checks,
          check_runs: Array.from({ length: session.checks }, () => ({
            head_sha: sha,
            status: "completed",
            conclusion: "success",
          })),
        });
      default:
        return reject();
    }
  });
  server.listen(port, "127.0.0.1");
  await once(server, "listening");
  return {
    session,
    root,
    endpoint: "http://127.0.0.1:" + port + "/v1",
    removeBranch() {
      git("checkout", "--detach");
      git("branch", "-d", branch);
    },
    close() {
      server.close();
      server.closeAllConnections();
    },
  };
}
