import { browser, expect, $ } from "@wdio/globals";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { capture, control, row, test } from "../chat";

const base = process.env.UAW_TEST_DATA_DIR!;
const repo = path.join(base, "harbor");
const executable = path.join(base, "local-cli");
const marker = executable + ".launches";

async function policy(mode: string) {
  await control("Open project Harbor").click();
  await test("project-coding").waitForEnabled();
  await test("project-coding").selectByAttribute("value", mode);
  await control("Close project").waitForEnabled();
  await control("Close project").click();
}

async function showAgent() {
  await control("Open Git and agents").click();
  await test("agent-select").waitForDisplayed({ timeout: 15000 });
  await test("agent-select").selectByAttribute("value", "codex");
}

// A CLI fixture that only handles harmless metadata and terminal I/O. Never
// resolve an installed binary or read an actual CLI login in desktop tests.
describe("Manual agent terminal", () => {
  before(async function () {
    if (process.platform === "win32") this.skip();
    await browser.setWindowSize(1260, 970);
    await control("New project").waitForDisplayed({ timeout: 30000 });
    fs.mkdirSync(repo);
    const git = (...args: string[]) =>
      execFileSync("git", args, {
        cwd: repo,
        env: {
          PATH: process.env.PATH,
          HOME: base,
          GIT_CONFIG_NOSYSTEM: "1",
          GIT_CONFIG_GLOBAL: "/dev/null",
          GIT_AUTHOR_NAME: "Alex",
          GIT_AUTHOR_EMAIL: "alex@example.test",
          GIT_COMMITTER_NAME: "Alex",
          GIT_COMMITTER_EMAIL: "alex@example.test",
        },
      });
    git("init", "-b", "main");
    git("commit", "--allow-empty", "-m", "Initial");
    fs.mkdirSync(path.join(repo, ".codex"));
    fs.writeFileSync(
      executable,
      `#!/bin/sh
set -eu
[ -z "\${UAW_TEST_DATA_DIR-}\${UAW_DB_PATH-}\${OPENAI_API_KEY-}\${ANTHROPIC_API_KEY-}" ] || exit 2
printf '%s\\n' "$*" >> "$0.launches"
case "$*" in
  --version) echo "codex-cli 0.173.0";;
  'exec --help') echo 'codex exec --json resume';;
  'login status') echo 'ChatGPT CLI fixture';;
  'two words')
    [ "$#" = 1 ] && [ -d .codex ] && [ -t 0 ] || exit 3
    echo "$$" > "$0.pid"
    printf '\\033[1;36mHarbor guide\\033[0m\\r\\n'
    printf 'Local terminal fixture\\r\\n'
    printf 'Branch  main\\r\\n\\r\\n'
    printf '> '
    while IFS= read -r answer; do
      echo "$answer" > "$0.answer"
      printf 'Ready for inspection.\\r\\n> '
    done;;
  *) exit 4;;
esac
`,
      { mode: 0o700 },
    );
    fs.writeFileSync(
      path.join(base, "v1", "config.json"),
      JSON.stringify({ agents: { codex: { bin: executable, args: ["two words"] } } }),
    );
    await control("New project").click();
    await control("Project name").setValue("Harbor");
    await control("Create project").click();
    await expect(row("New chat")).toHaveAttribute("aria-current", "page");
    await control("Open Git and agents").click();
    await test("checkout-path").setValue(repo);
    await test("checkout-attach").click();
    await test("checkout-active").waitForDisplayed({ timeout: 15000 });
    await control("Close chat details").click();
  });
  afterEach(async function () {
    if (this.currentTest?.state === "failed") await capture("terminal-failure");
  });

  it("does not probe or launch an executable with inspection-only access", async () => {
    await policy("inspect");
    await showAgent();
    await $(".agents [role='alert']").waitForDisplayed();
    expect(fs.existsSync(marker)).toBe(false);
    await expect(test("agent-trust")).not.toExist();
    await control("Close chat details").click();
  });

  it("separately reviews login and terminal launch, preserves input and stops the PTY", async () => {
    await policy("ask");
    await showAgent();
    await test("agent-trust").waitForDisplayed({ timeout: 10000 });
    expect(fs.existsSync(marker)).toBe(false);
    await test("agent-trust").click();
    await test("agent-probe").click();
    await test("agent-ready").waitForDisplayed({ timeout: 15000 });
    await expect(test("agent-ready")).toHaveText(expect.stringContaining("ChatGPT CLI login"));
    await expect(test("agent-ready")).toHaveText(expect.stringContaining("Blocked"));
    const runs = () => fs.readFileSync(marker, "utf8").trim().split("\n");
    expect(runs()).toEqual(["--version", "exec --help", "login status"]);
    await $(".agents summary").click();
    await expect($(".agents details")).toHaveText(expect.stringContaining(".codex"));
    await expect(test("terminal-start")).toBeDisabled();
    await test("terminal-consent").click();
    await test("terminal-start").click();
    await test("agent-terminal").waitForDisplayed({ timeout: 15000 });
    await browser.waitUntil(() => fs.existsSync(executable + ".pid"));
    const pid = Number(fs.readFileSync(executable + ".pid", "utf8"));
    expect(runs()).toHaveLength(4);
    await browser.execute(() =>
      document.querySelector('[data-testid="terminal-stop"]')!.scrollIntoView({ block: "center" }),
    );
    await test("agent-terminal").click();
    await browser.keys(["status", "Enter"]);
    await browser.waitUntil(() => fs.existsSync(executable + ".answer"));
    expect(fs.readFileSync(executable + ".answer", "utf8").trim()).toBe("status");
    await capture("terminal");
    await control("Close chat details").click();
    await control("Open Git and agents").click();
    await test("terminal-stop").waitForDisplayed();
    await test("terminal-stop").click();
    await test("terminal-stop").waitForExist({ reverse: true });
    expect(() => process.kill(pid, 0)).toThrow();
    expect(runs()).toHaveLength(4);
    await expect($(".agents [role='alert']")).not.toExist();
  });
});
