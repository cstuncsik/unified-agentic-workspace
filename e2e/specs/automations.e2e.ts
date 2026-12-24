import { execFile, execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import fs from "node:fs";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import { $, browser, expect } from "@wdio/globals";
import {
  addAccount,
  capture,
  control,
  input,
  model,
  open,
  saved,
  submit,
  test,
  quitOnXvfb,
  xvfb,
  review,
} from "../chat";
import { attach } from "../files";
import { toolsFixture } from "../tools";

const title = "Weekday briefing";
const source = "River notes";
const prompt = "Find the park hours for this morning’s briefing.";
const selectedText = "Use the east entrance near Pier 6.";
const privateText = "Personal note for later";
const draft = "Still drafting the weekend plan";
const base = process.env.UAW_TEST_DATA_DIR!;
const dbPath = path.join(base, "v1", "chat.sqlite");
const exe = path.resolve(process.env.UAW_BIN ?? "src-tauri/target/debug/uaw");
const desktop = () => browser.setWindowSize(1220, 990);
const runs = () => control("Run history");
const latest = () => runs().$('[data-testid="occurrence"]');
const currentAction = () => latest().$('[data-testid="tool-call"]');
async function state(status: string, count: number) {
  // The old row survives when the worker prepends a new occurrence. Read the
  // first row afresh and check the count even for consecutive completions.
  await browser.waitUntil(
    async () => {
      const rows = await runs().$$('[data-testid="occurrence"]');
      return (await rows.length) === count && (await rows[0].getAttribute("data-state")) === status;
    },
    { timeout: 20000, timeoutMsg: `Expected ${count} runs, newest ${status}.` },
  );
}
async function next() {
  await test("automation-next").waitForEnabled();
  await test("automation-next").click();
}
async function save() {
  await next();
  await runs().waitForDisplayed();
}
async function click(name: string) {
  const button = control(name);
  await button.waitForEnabled();
  await button.click();
}
async function details() {
  await click("Automations");
  await click("View " + title);
  await runs().waitForDisplayed();
}
async function center(selector: string) {
  await browser.execute((target) => {
    document.querySelector(target)?.scrollIntoView({ block: "center" });
  }, selector);
}
async function narrow(name: string, focus?: string) {
  await browser.setWindowSize(452, 975);
  await control("Expand sidebar").waitForExist();
  if (focus) await center(focus);
  await capture(name);
  expect(
    await browser.execute(() =>
      Array.from(
        document.querySelectorAll(
          '[data-testid="automations"],[data-testid="automations"] .re-dialog__body',
        ),
      ).every((el) => el.scrollWidth <= el.clientWidth + 1),
    ),
  ).toBe(true);
  await desktop();
  await control("Collapse sidebar").waitForExist();
}

// Never drive the user's installed binary or a default profile. WebDriver
// supplies this unique directory and removes it after the spec exits.
function profile() {
  if (
    !base ||
    !path.isAbsolute(base) ||
    !path.basename(path.resolve(base, "../..")).startsWith("uaw-e2e-automations-") ||
    !fs.existsSync(dbPath)
  )
    throw new Error("Needs the disposable WebDriver profile.");
  return base;
}
function due(age: number, name = title) {
  profile();
  const db = new DatabaseSync(dbPath);
  try {
    db.exec("PRAGMA busy_timeout=5000");
    const update = db
      .prepare(
        "UPDATE schedules SET next=unixepoch()-? WHERE state='enabled' AND json_extract(plan,'$.name')=?",
      )
      .run(age, name);
    expect(update.changes).toBe(1);
  } finally {
    db.close();
  }
}
function worker(bus?: string) {
  const home = profile();
  return execFile(exe, ["--run-due"], {
    env: {
      HOME: home,
      UAW_TEST_DATA_DIR: home,
      XDG_DATA_HOME: path.dirname(home),
      DBUS_SESSION_BUS_ADDRESS: bus,
      PATH: process.env.PATH,
    },
    cwd: home,
    timeout: 60000,
  });
}

describe("Background automations", function () {
  this.bail(true);
  let fixture: Awaited<ReturnType<typeof toolsFixture>>;
  before(async function () {
    if (process.platform !== "linux") this.skip();
    fixture = await toolsFixture();
    await desktop();
    await control("Connect a provider").waitForDisplayed({ timeout: 30000 });
    await click("Connect a provider");
    await addAccount(fixture.base, "ollama", "Studio", "qwen3");
    await test("tools-tab").click();
    await test("add-integration").click();
    await test("integration-kind").selectByAttribute("value", "searxng");
    await test("integration-name").setValue("Island index");
    await test("integration-endpoint").setValue(fixture.search);
    await test("save-integration").click();
    await test("integration-row").waitForDisplayed();
    await click("Close settings");
    await model().selectByVisibleText("qwen3 · Studio");
    await submit(source);
    await saved(source);
    for (const [name, body] of [
      ["Route.txt", selectedText],
      ["Personal.txt", privateText],
    ]) {
      await attach('[data-testid="composer"]', "drop", name, "text/plain", Buffer.from(body));
      await control("Remove " + name).waitForExist();
    }
    await input().setValue(draft);
  });
  after(() => fixture?.close());
  afterEach(async function () {
    if (this.currentTest?.state === "failed") await capture("automation-failure");
  });

  it("reviews selected weekday sources and races two real workers with the GUI open", async () => {
    await click("Automations");
    await click("New automation");
    await control("Automation name").setValue(title);
    await control("Automation prompt").setValue(prompt);
    await control("Time zone").setValue("Europe/Budapest");
    await control("Automation name").click();
    await capture("schedule-dark");
    await narrow("schedule-narrow");
    await next();
    await control("Source chat").selectByVisibleText(source);
    await control("Automation search").waitForEnabled();
    await center('[aria-label="Automation search"]');
    await control("Automation search").selectByVisibleText("Island index");
    await expect(control("Read-only")).toBeSelected();
    await center('[data-testid="limit-requests"]');
    await capture("permissions-dark");
    await next();
    const route = $('[aria-label^="Include This chat · Route.txt"]');
    await route.waitForExist();
    await expect(route).not.toBeSelected();
    await route.click();
    await capture("sources-dark");
    await save();
    const before = fixture.requests.length;
    due(60);
    const exits = await Promise.all([once(worker(), "exit"), once(worker(), "exit")]);
    expect(exits).toEqual([
      [0, null],
      [0, null],
    ]);
    await state("completed", 1);
    await expect(latest()).toHaveText(expect.stringContaining("09:00–18:00"));
    expect(fixture.queries).toEqual(["Island park hours"]);
    expect(fixture.requests.length - before).toBe(2);
    const body = JSON.stringify(fixture.requests.slice(before));
    expect(body).toContain(selectedText);
    for (const excluded of [privateText, draft, source, "private-reasoning"])
      expect(body).not.toContain(excluded);
    await capture("result-dark");
    await narrow("result-narrow");
    await latest().$('[data-testid="open-result"]').click();
    await saved(prompt);
    await open(source);
    await expect(input()).toHaveValue(draft);
  });

  it("persists an exact decision across restart and resumes without a second proposal", async () => {
    await $("button*=Settings").click();
    await test("theme-light").click();
    await click("Close settings");
    await details();
    await test("automation-edit").click();
    await next();
    await click("Ask");
    await next();
    await save();
    await test("automation-run").click();
    await state("approval", 2);
    expect(fixture.queries).toHaveLength(1);
    const before = fixture.requests.length;
    await browser.reloadSession();
    await desktop();
    await control("Automations").waitForDisplayed({ timeout: 30000 });
    await details();
    await state("approval", 2);
    await expect(currentAction()).toHaveText(expect.stringContaining("Island park hours"));
    const approve = currentAction().$('[data-testid="approve-tool"]');
    await capture("approval-light");
    await narrow("approval-narrow", '[aria-label="Run history"] [data-testid="approve-tool"]');
    expect(fixture.queries).toHaveLength(1);
    expect(fixture.requests).toHaveLength(before);
    await approve.click();
    await state("completed", 2);
    expect(fixture.queries).toHaveLength(2);
    expect(fixture.requests).toHaveLength(before + 1);
    await latest().scrollIntoView({ block: "center" });
    await capture("result-light");
  });

  it("uses an exact preapproval, appends without consuming a draft and pauses on demand", async () => {
    await test("automation-edit").click();
    await next();
    await click("Preapproved");
    await control("Save results").selectByVisibleText("Append to source chat");
    await next();
    await $("button*=Add rule").click();
    const exactArgs = '{"query":"Island park hours"}';
    await $("#automation-editor textarea").setValue(exactArgs);
    await center("#automation-editor textarea");
    await capture("preapproved-light");
    await expect($("#automation-editor textarea")).toHaveValue(exactArgs);
    await save();
    await test("automation-run").click();
    await state("completed", 3);
    expect(fixture.queries).toHaveLength(3);
    await test("automation-pause").click();
    await expect(test("schedule")).toHaveAttribute("data-state", "paused");
    await test("automation-pause").click();
    await expect(test("schedule")).toHaveAttribute("data-state", "enabled");
    await latest().$('[data-testid="open-result"]').click();
    await saved(prompt);
    await expect(input()).toHaveValue(draft);
    await details();
  });

  it("surfaces a crash after the external effect without repeating it on the next wake", async () => {
    fixture.holdNextQuery();
    due(240);
    const child = worker();
    const exited = once(child, "exit");
    try {
      await browser.waitUntil(() => fixture.queries.length === 4, { timeout: 14000 });
    } finally {
      child.kill("SIGKILL");
      await exited;
    }
    expect(await once(worker(), "exit")).toEqual([0, null]);
    await state("uncertain", 4);
    await capture("recovery-light");
    await expect(latest().$('[data-testid="retry-occurrence"]')).toBeEnabled();
    expect(fixture.queries).toHaveLength(4);
    await latest().$('[data-testid="retry-occurrence"]').click();
    await test("confirm-dialog").waitForDisplayed();
    expect(fixture.queries).toHaveLength(4);
    await test("confirm-dialog").$('button[data-variant="danger"]').click();
    await state("completed", 5);
    expect(fixture.queries).toHaveLength(5);
    await test("automation-disable").click();
    await expect(test("schedule")).toHaveAttribute("data-state", "disabled");
    await click("Close automations");
  });

  it("stops an unrestricted command in a disposable checkout and disables its schedule", async () => {
    const repo = path.join(profile(), "harbor");
    fs.mkdirSync(repo);
    const git = (...args: string[]) =>
      execFileSync("git", args, {
        cwd: repo,
        env: {
          PATH: process.env.PATH,
          HOME: base,
          GIT_CONFIG_NOSYSTEM: "1",
          GIT_CONFIG_GLOBAL: "/dev/null",
        },
      });
    git("init", "-b", "main");
    git(
      "-c",
      "user.email=test@example.test",
      "-c",
      "user.name=Fixture",
      "commit",
      "--allow-empty",
      "-m",
      "Fixture",
    );
    await click("Open Git and agents");
    await test("checkout-path").setValue(repo);
    await test("checkout-attach").click();
    await test("checkout-active").waitForDisplayed();
    await click("Close chat details");
    await click("Automations");
    await click("New automation");
    await control("Automation name").setValue("Test departure monitor");
    await control("Automation prompt").setValue("Wait for the tide");
    await next();
    await control("Source chat").selectByVisibleText(source);
    await click("Unrestricted");
    await control("Automation coding").selectByAttribute("value", "execute");
    await next();
    await expect(test("automation-next")).toBeDisabled();
    await center('[data-testid="automation-consent"]');
    await test("automation-consent").waitForDisplayed({ withinViewport: true });
    await capture("unrestricted-light");
    await test("automation-consent").click();
    await save();
    await test("automation-run").click();
    await expect(currentAction()).toHaveAttribute("data-status", "running", { wait: 15000 });
    await currentAction().$("summary").click();
    await capture("stop-light");
    await narrow("stop-narrow");
    await latest().$('[data-testid="stop-occurrence"]').click();
    await state("stopped", 1);
    await test("automation-disable").click();
    await expect(test("schedule")).toHaveAttribute("data-state", "disabled");
    await click("Close automations");
  });

  it("rejoins a live worker after GUI restart and stops it from the source chat", async () => {
    const name = "Morning crossing watch";
    const partial = "Reading the timetable";
    await click("Automations");
    await click("New automation");
    await control("Automation name").setValue(name);
    await control("Automation prompt").setValue("Check the night ferry");
    await next();
    await control("Source chat").selectByVisibleText(source);
    await control("Save results").selectByVisibleText("Append to source chat");
    await next();
    await save();
    const before = fixture.requests.length;
    due(60, name);
    const child = worker();
    const exited = once(child, "exit");
    try {
      await state("running", 1);
      await expect(latest()).toHaveText(expect.stringContaining(partial));
      await browser.reloadSession();
      await desktop();
      await control("Stop response").waitForDisplayed({ timeout: 30000 });
      await expect($("article:last-of-type .reply")).toHaveText(expect.stringContaining(partial));
      await expect(input()).toHaveValue(draft);
      expect(fixture.requests).toHaveLength(before + 1);
      await capture("worker-reopened");
      await click("Stop response");
      expect(await exited).toEqual([0, null]);
      await browser.waitUntil(() => fixture.stopped);
      await $('article:last-of-type[data-status="stopped"]').waitForDisplayed();
      await expect(input()).toHaveValue(draft);
      await click("Automations");
      await click("View " + name);
      await state("stopped", 1);
      await expect(latest()).toHaveText(expect.stringContaining(partial));
      await test("automation-disable").click();
      await expect(test("schedule")).toHaveAttribute("data-state", "disabled");
      await click("Close automations");
    } finally {
      if (child.exitCode === null && child.signalCode === null) {
        child.kill("SIGKILL");
        await exited;
      }
    }
  });

  if (process.env.UAW_INSTALLED === "isolated") {
    it("sends only a generic private notification and suppresses it during quiet hours", async () => {
      const name = "Private alerts";
      const daemon = spawn("dbus-daemon", ["--session", "--nofork", "--print-address"]);
      try {
        const [line] = await once(daemon.stdout, "data", { signal: AbortSignal.timeout(5000) });
        const bus = line.toString().trim();
        const monitor = spawn("stdbuf", [
          "-oL",
          "dbus-monitor",
          "--address",
          bus,
          "type='method_call',interface='org.freedesktop.Notifications',member='Notify'",
        ]);
        try {
          let messages = "";
          monitor.stdout.on("data", (data) => (messages += data));
          await browser.waitUntil(() => messages.length > 0);
          await click("Automations");
          await click("New automation");
          await control("Automation name").setValue(name);
          await control("Automation prompt").setValue("Private reminder");
          await control("Time zone").setValue("UTC");
          await $("label*=Send private desktop notifications").click();
          await next();
          await control("Source chat").selectByVisibleText(source);
          await next();
          await save();
          due(90, name);
          expect(await once(worker(bus), "exit")).toEqual([0, null]);
          await state("completed", 1);
          await browser.waitUntil(() =>
            messages.includes("An automation has an update. Open UAW to review."),
          );
          for (const excluded of [name, "Private reminder", draft, source, "I can help"])
            expect(messages).not.toContain(excluded);
          await test("automation-edit").click();
          await $("label*=Silence alerts during quiet hours").click();
          await browser.execute(() => {
            const fields = document.querySelectorAll<HTMLInputElement>(
              "#automation-editor input[type=time]",
            );
            for (const [index, hours] of [
              [1, -1],
              [2, 1],
            ]) {
              fields[index].value = new Date(Date.now() + hours * 3600000)
                .toISOString()
                .slice(11, 16);
              fields[index].dispatchEvent(new Event("input", { bubbles: true }));
            }
          });
          await next();
          await next();
          await save();
          due(30, name);
          expect(await once(worker(bus), "exit")).toEqual([0, null]);
          await state("completed", 2);
          await test("automation-disable").click();
          await expect(test("schedule")).toHaveAttribute("data-state", "disabled");
          await click("Close automations");
          expect(monitor.exitCode).toBe(null);
          expect(messages.match(/member=Notify/g)).toHaveLength(1);
        } finally {
          monitor.kill();
        }
      } finally {
        daemon.kill();
      }
    });
  }

  it("runs a selected-source briefing entirely after Quit and continues it on reopen", async function () {
    if (!xvfb) this.skip();
    const name = "Sunrise briefing";
    await click("Automations");
    await click("New automation");
    await control("Automation name").setValue(name);
    await control("Automation prompt").setValue(prompt);
    await next();
    await control("Source chat").selectByVisibleText(source);
    await control("Automation search").waitForEnabled();
    await center('[aria-label="Automation search"]');
    await control("Automation search").selectByVisibleText("Island index");
    await next();
    await $('[aria-label^="Include This chat · Route.txt"]').click();
    await save();
    const timed = process.env.UAW_INSTALLED === "systemd";
    const job = "io.n8n.uaw.v1.wake";
    if (timed) {
      // No explicit worker invocation or timer start is permitted here.
      const registration = execFileSync("systemctl", ["--user", "cat", job + ".service"], {
        encoding: "utf8",
      });
      expect(registration).toContain("/usr/bin/uaw");
      expect(registration).toContain("--run-due");
      execFileSync("systemctl", ["--user", "is-active", "--quiet", job + ".timer"]);
    } else if (process.env.UAW_INSTALLED) {
      await expect(test("automations")).toHaveText(expect.stringContaining("systemctl --user"));
    }
    await click("Close automations");
    const queries = fixture.queries.length;
    const before = fixture.requests.length;
    await quitOnXvfb();
    // Check that the desktop has released the exclusive profile lock.
    execFileSync("flock", ["-w", "5", path.join(profile(), "v1", "desktop.lock"), "true"]);
    due(60, name);
    if (timed) {
      const db = new DatabaseSync(dbPath, { readOnly: true });
      try {
        db.exec("PRAGMA busy_timeout=5000");
        const completed = db.prepare(
          "SELECT id FROM occurrences WHERE kind='scheduled' AND status='completed'",
        );
        // WebDriver's native window is closed. Poll SQLite independently.
        const deadline = Date.now() + 80_000;
        while (!completed.get() && Date.now() < deadline) {
          await new Promise((resolve) => setTimeout(resolve, 300));
        }
        expect(completed.all()).toHaveLength(1);
        console.log("Observed one completed scheduled occurrence after Quit via systemd.");
      } finally {
        db.close();
      }
    } else {
      expect(await once(worker(), "exit")).toEqual([0, null]);
    }
    expect(fixture.queries).toHaveLength(queries + 1);
    const body = JSON.stringify(fixture.requests.slice(before));
    expect(body).toContain(selectedText);
    expect(body).not.toContain(privateText);
    expect(body).not.toContain(draft);

    await browser.reloadSession();
    await desktop();
    await control("Automations").waitForDisplayed({ timeout: 30000 });
    await click("Automations");
    await click("View " + name);
    await state("completed", 1);
    await latest().$('[data-testid="open-result"]').click();
    await saved(prompt);
    const followUp = "What should I pack for the visit?";
    await submit(followUp);
    await review().waitForDisplayed();
    await review().$("button=Send selected").click();
    await saved(followUp);
    expect(fixture.requests).toHaveLength(before + 3);
    const sent = JSON.stringify(fixture.requests.at(-1));
    expect(sent).toContain(prompt);
    expect(sent).toContain("Island Park is open");
    expect(sent).toContain(followUp);
    expect(fixture.queries).toHaveLength(queries + 1);
    await capture("continued-briefing");
    if (process.env.UAW_INSTALLED) {
      await click("Automations");
      await click("View " + name);
      await state("completed", 1);
      await test("automation-disable").click();
      await expect(test("schedule")).toHaveAttribute("data-state", "disabled");
      await click("Close automations");
      await quitOnXvfb();
    }
  });
});
