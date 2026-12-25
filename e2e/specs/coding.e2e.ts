import fs from "node:fs";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import { execFileSync } from "node:child_process";
import { $, browser, expect } from "@wdio/globals";
import {
  action,
  addAccount,
  capture,
  control,
  model,
  open,
  review,
  row,
  saved,
  submit,
  test,
} from "../chat";
import { toolsFixture } from "../tools";

const parent = "Harbor connections";
const child = "Update the harbor guide";
const branch = "guide/departures";
const base = process.env.UAW_TEST_DATA_DIR!;
const repo = path.join(base, "harbor");
const git = (cwd: string, ...args: string[]) =>
  execFileSync("git", args, {
    cwd,
    encoding: "utf8",
    env: {
      PATH: process.env.PATH,
      HOME: base,
      GIT_CONFIG_NOSYSTEM: "1",
      GIT_CONFIG_GLOBAL: "/dev/null",
    },
  }).trim();
const pending = (name: string) =>
  $('[data-testid="tool-call"][data-status="approval"][data-name="' + name + '"]');
const desktop = () => browser.setWindowSize(1260, 970);

async function request(prompt: string, delegate = false) {
  await control("Tools and limits").click();
  await test("coding-mode").waitForDisplayed({ timeout: 10000 });
  await test("coding-mode").selectByAttribute("value", delegate ? "edit" : "execute");
  if (delegate) {
    await test("use-delegation").click();
    await test("allow-agent").click();
  }
  await test("apply-tools").waitForEnabled();
  await test("apply-tools").click();
  await submit(prompt);
  await review().waitForDisplayed();
  await review().$("button=Send selected").click();
}
async function approve(name: string, screenshot?: string) {
  await pending(name).waitForDisplayed({ timeout: 20000 });
  const decision = pending(name).$('[data-testid="approve-tool"]');
  await decision.waitForEnabled();
  await decision.scrollIntoView({ block: "center" });
  if (screenshot) await capture(screenshot);
  await decision.click();
}
async function showGit() {
  await control("Open Git and agents").click();
  await test("checkout-active").waitForDisplayed();
}

describe("Coding in a shared checkout", () => {
  let fixture: Awaited<ReturnType<typeof toolsFixture>>;
  let worktree: string;
  before(async () => {
    fixture = await toolsFixture();
    fs.mkdirSync(repo);
    git(repo, "init", "-b", "main");
    git(repo, "config", "user.email", "author@example.test");
    git(repo, "config", "user.name", "Jordan Lee");
    fs.writeFileSync(
      path.join(repo, "harbor.txt"),
      "Island ferry · 07:15\nDeparture from Pier 4\n",
    );
    fs.writeFileSync(
      path.join(repo, "verify.sh"),
      'set -eu\ngrep -q "Pier 6" harbor.txt\necho passed >> .checks\necho "Departure verified"\n',
    );
    fs.writeFileSync(path.join(repo, ".gitignore"), ".checks\n");
    git(repo, "add", ".");
    git(repo, "commit", "-m", "Add harbor guide");
    await desktop();
    await control("Connect a provider").waitForDisplayed({ timeout: 30000 });
    await control("Connect a provider").click();
    await addAccount(fixture.base, "ollama", "Studio", "qwen3");
    await control("Close settings").click();
    await model().selectByVisibleText("qwen3 · Studio");
  });
  after(() => fixture.close());
  afterEach(async function () {
    if (this.currentTest?.state === "failed") await capture("coding-failure");
  });
  it("attaches a repository, creates an isolated checkout and shares it with a child", async () => {
    await submit(parent);
    await saved(parent);
    await control("Open Git and agents").click();
    await test("checkout-path").setValue(repo);
    await capture("repository");
    await test("checkout-attach").click();
    await test("worktree-branch").waitForDisplayed({ timeout: 10000 });
    await test("worktree-branch").setValue(branch);
    await test("worktree-create").waitForEnabled();
    await capture("worktree");
    await test("worktree-create").click();
    await expect(test("checkout-active")).toHaveText(expect.stringContaining(branch), {
      wait: 15000,
    });
    worktree = await test("checkout-active").$("bdi").getText();
    expect(git(worktree, "branch", "--show-current")).toBe(branch);
    await action(parent, "New child chat");
    await expect(row("New chat")).toHaveAttribute("aria-current", "page");
    await showGit();
    await expect(test("checkout-active")).toHaveText(expect.stringContaining(worktree));
    await test("worktree-manage").$("summary").click();
    await expect(test("worktree-remove")).toBeDisabled();
    await browser.execute(() =>
      document
        .querySelector('[data-testid="worktree-remove"]')!
        .scrollIntoView({ block: "center" }),
    );
    await capture("cleanup");
    await test("agent-select").selectByAttribute("value", "custom");
    await test("agent-trust").waitForDisplayed({ timeout: 10000 });
    await browser.execute(() =>
      document.querySelector('[data-testid="agent-trust"]')!.scrollIntoView({ block: "center" }),
    );
    await test("agent-trust").click();
    await test("agent-probe").click();
    await test("agent-ready").waitForDisplayed({ timeout: 15000 });
    await expect(test("agent-ready")).toHaveText(expect.stringContaining("Harbor · local fixture"));
    await browser.execute(() =>
      document.querySelector('[data-testid="agent-ready"]')!.scrollIntoView({ block: "center" }),
    );
    await capture("capabilities");
    await control("Close chat details").click();
  });
  it("reviews an edit and a bounded installed-agent handoff, then inspects the diff", async () => {
    await request(child, true);
    await pending("patch_file").waitForDisplayed({ timeout: 10000 });
    const guide = () => fs.readFileSync(path.join(worktree, "harbor.txt"), "utf8");
    expect(guide()).toContain("Pier 4");
    await approve("patch_file", "patch");
    await pending("delegate").waitForDisplayed({ timeout: 10000 });
    expect(guide()).toContain("Pier 6");
    await approve("delegate", "agent-review");
    await $('[data-name="delegate"][data-status="running"]').waitForExist({ timeout: 10000 });
    await capture("agent-progress");
    await approve("handoff", "return");
    await saved(child);
    expect(fixture.requests.at(-1)?.messages.at(-1)?.content).toContain("fixture verified");
    await showGit();
    await test("checkout-diff").waitForEnabled();
    await test("checkout-diff").click();
    await expect(test("checkout-patch")).toHaveText(
      expect.stringContaining("+Departure from Pier 6"),
    );
    await capture("diff");
    await control("Close chat details").click();
    expect(git(repo, "status", "--porcelain")).toBe("");
  });
  it("tests and commits only the reviewed bytes, with no replay", async () => {
    await $("button*=Settings").click();
    await test("theme-light").click();
    await control("Close settings").click();
    fs.writeFileSync(path.join(worktree, "notes"), "Still drafting");
    git(worktree, "add", "notes");
    const prompt = "Test and commit the change";
    await request(prompt);
    await approve("run_tests", "tests");
    await pending("git_commit").waitForDisplayed({ timeout: 15000 });
    await browser.setWindowSize(452, 940);
    await approve("git_commit", "commit-narrow");
    await saved(prompt);
    await desktop();
    expect(git(worktree, "log", "-1", "--pretty=%s")).toBe("Update the departure pier");
    expect(git(worktree, "diff", "--cached", "--name-only")).toBe("notes");
    expect(git(worktree, "ls-tree", "--name-only", "HEAD")).not.toContain("notes");
    const count = fixture.requests.length;
    await open(parent);
    await open(child);
    await $('[data-name="git_commit"][data-status="completed"]').waitForExist();
    expect(fixture.requests).toHaveLength(count);
    expect(fs.readFileSync(path.join(worktree, ".checks"), "utf8")).toBe("passed\n");
  });
  if (process.env.UAW_INSTALLED) {
    it("reopens the committed branch and hands the cached PR to an offline opener", async () => {
      // The release app always uses GitHub's real origin. Recreate a saved
      // association locally without an API token or a mock origin override.
      const head = git(worktree, "rev-parse", "HEAD");
      const summary = {
        repository: "harbor/guide",
        number: 68,
        title: "Update the departure pier",
        state: "draft",
        head,
        updated: new Date().toISOString(),
      };
      const db = new DatabaseSync(path.join(base, "v1", "chat.sqlite"));
      try {
        db.exec("PRAGMA busy_timeout=5000");
        db.exec("INSERT INTO github_connection VALUES(1, 'fixture', 'absent-key')");
        db.prepare("INSERT INTO github_pulls VALUES('github.com', 'harbor/guide', 68, ?)").run(
          JSON.stringify(summary),
        );
        expect(
          db
            .prepare(
              "INSERT INTO github_links SELECT id,'github.com','harbor/guide',68 FROM conversations WHERE title=?",
            )
            .run(child).changes,
        ).toBe(1);
      } finally {
        db.close();
      }
      const before = fixture.requests.length;
      await browser.reloadSession();
      await desktop();
      const badge = test("pr-badge");
      await badge.waitForDisplayed({ timeout: 30000 });
      await badge.moveTo();
      for (const label of ["#68", summary.title, "Cached", head.slice(0, 8)]) {
        await expect($('[role="tooltip"]')).toHaveText(expect.stringContaining(label));
      }
      await capture("pull-request");
      await badge.click();
      const opened = path.resolve(base, "../../pr-opened");
      await browser.waitUntil(() => fs.existsSync(opened));
      expect(fs.readFileSync(opened, "utf8").trim()).toBe(
        "https://github.com/harbor/guide/pull/68",
      );
      expect(fixture.requests).toHaveLength(before);
      expect(fs.readFileSync(path.join(worktree, ".checks"), "utf8")).toBe("passed\n");
    });
  }
  it("queues a writer, stops the first and archives both chats without removing work", async () => {
    await open(parent);
    await request("Wait for the tide");
    await approve("run_command");
    await $('[data-name="run_command"][data-status="running"]').waitForExist();
    await open(child);
    await request("Queue a second writer");
    await approve("run_command");
    await expect($("article:last-of-type .stream")).toHaveText(
      expect.stringContaining("Waiting for checkout access"),
    );
    await capture("queued");
    await open(parent);
    await control("Stop response").click();
    await $('article[data-status="stopped"]').waitForDisplayed();
    await capture("stopped");
    await open(child);
    await saved("Queue a second writer");
    await action(child, "Archive");
    await open(parent);
    await action(parent, "Archive");
    await expect(row(parent)).not.toExist();
    expect(git(worktree, "branch", "--show-current")).toBe(branch);
    expect(git(worktree, "rev-list", "--count", "HEAD")).toBe("2");
    const count = fixture.requests.length;
    await browser.reloadSession();
    await model().waitForDisplayed({ timeout: 30000 });
    expect(fixture.requests).toHaveLength(count);
    expect(fs.readFileSync(path.join(worktree, ".checks"), "utf8")).toBe("passed\n");
  });
});
