import { $, $$, browser, expect } from "@wdio/globals";
import fs from "node:fs";
import path from "node:path";
import { once } from "node:events";
import { createServer } from "node:http";
import { DatabaseSync } from "node:sqlite";
import {
  action,
  addAccount,
  capture,
  control,
  input,
  model,
  quitOnXvfb,
  review,
  row,
  saved,
  submit,
  test,
} from "../chat";

const base = process.env.UAW_TEST_DATA_DIR!;
const database = path.join(base, "v1", "chat.sqlite");
const root = "Plan a launch for our field guide.";
const follow = "Which assumption should we check first?";
const pricing = "Is €24 a sound launch price?";
const nested = "What do 100 copies earn after an €8 unit cost?";
const margin = "Each copy contributes €16. At 100 copies that leaves €1,600 before fixed costs.";
const recommendation = "Test €24 with 100 preorders before committing to the full print run.";
const calls: { model: string; messages: { role: string; content: string }[] }[] = [];
const replies = [
  "Start with **100 preorders**, then use the first print run to measure demand.",
  "Check whether a **€24** launch price covers printing and fulfillment.",
  "At €24, check the contribution per copy and the cost of a limited print run.",
  margin,
  recommendation,
  "I’ll add a **100-copy preorder** at €24 to the launch plan.",
];
const server = createServer(async (request, response) => {
  if (request.headers.authorization || request.url !== "/v1/chat/completions") {
    response.writeHead(400).end();
    return;
  }
  let body = "";
  for await (const chunk of request) body += chunk;
  calls.push(JSON.parse(body));
  const delta = { content: replies[calls.length - 1], reasoning_content: "private-notes" };
  response.writeHead(200, { "Content-Type": "text/event-stream" });
  response.end("data: " + JSON.stringify({ choices: [{ delta }] }) + "\n\ndata: [DONE]\n\n");
});

async function inspectUpdates(theme: string) {
  await browser.keys(["Control", ","]);
  const tab = test("updates-tab");
  await tab.waitForDisplayed();
  for (let step = 0; step < 10 && !(await tab.isFocused()); step++) await browser.keys("Tab");
  await expect(tab).toBeFocused();
  await browser.keys("Enter");
  const panel = control("Software updates");
  await expect(panel).toHaveText(expect.stringContaining(base));
  await expect(panel).toHaveText(expect.stringContaining("Update checks are off"));
  await expect(panel).toHaveText(
    expect.stringContaining(JSON.parse(fs.readFileSync("package.json", "utf8")).version),
  );
  await expect(test("check-update")).not.toExist();
  await capture("updates-" + theme);
  const sample = await browser.execute(() => {
    const tab = document.querySelector<HTMLElement>('[data-testid="updates-tab"]')!;
    const element = document.querySelector<HTMLElement>(
      '[aria-label="Software updates"] .profile p',
    )!;
    const styles = getComputedStyle(tab);
    let container: HTMLElement | null = element;
    while (container && getComputedStyle(container).backgroundColor === "rgba(0, 0, 0, 0)")
      container = container.parentElement;
    return {
      focus: styles.outlineStyle !== "none" || styles.boxShadow !== "none",
      foreground: getComputedStyle(element).color,
      background: container ? getComputedStyle(container).backgroundColor : "",
    };
  });
  const luminance = (color: string) => {
    const rgb = color.match(/^rgb\((\d+), (\d+), (\d+)\)$/);
    if (!rgb) throw new Error("Expected opaque color: " + color);
    return rgb.slice(1).reduce((sum, channel, i) => {
      const value = Number(channel) / 255;
      return (
        sum +
        [0.2126, 0.7152, 0.0722][i] *
          (value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4)
      );
    }, 0);
  };
  const values = [sample.foreground, sample.background].map(luminance);
  const ratio = (Math.max(...values) + 0.05) / (Math.min(...values) + 0.05);
  console.log("Updates profile copy", theme, sample, "ratio", ratio.toFixed(2));
  expect(ratio).toBeGreaterThanOrEqual(4.5);
  expect(sample.focus).toBe(true);
  await browser.keys("Tab");
  const offline = panel.$('[aria-labelledby="updates-off"]');
  await expect(offline).toBeFocused();
  await expect(offline).toHaveAttribute("aria-describedby", "updates-off-help");
  await expect($("#updates-off-help")).toHaveText(expect.stringContaining("verified installer"));
  await browser.setWindowSize(580, 800);
  await browser.execute(() => document.documentElement.style.setProperty("zoom", "125%"));
  await capture("updates-scaled-" + theme);
  expect(
    await browser.execute(() => {
      const body = document.querySelector<HTMLElement>("dialog[open] .re-dialog__body")!;
      return body.scrollWidth <= body.clientWidth + 1;
    }),
  ).toBe(true);
  await browser.execute(() => document.documentElement.style.removeProperty("zoom"));
  await browser.setWindowSize(1180, 900);
  await browser.keys("Escape");
  await test("settings-view").waitForExist({ reverse: true });
}

async function sendReviewed(prompt: string) {
  const count = calls.length;
  await review().waitForDisplayed();
  await expect(review()).toHaveText(expect.stringContaining(prompt));
  expect(calls).toHaveLength(count);
  await review().$("button=Send selected").click();
  await saved(prompt);
  expect(calls).toHaveLength(count + 1);
  expect(JSON.stringify(calls.at(-1))).not.toContain("private-notes");
}

describe("Installed desktop without optional executables", function () {
  this.bail(true);
  let endpoint: string;
  before(async () => {
    server.listen(0, "127.0.0.1");
    await once(server, "listening");
    const address = server.address();
    if (!address || typeof address === "string") throw new Error("Expected a local HTTP port");
    endpoint = "http://127.0.0.1:" + address.port + "/v1";
    await browser.setWindowSize(1180, 900);
    await control("Connect a provider").waitForDisplayed({ timeout: 30000 });
    expect(fs.existsSync(database)).toBe(true);
    expect(fs.existsSync(path.resolve(base, "../../unused"))).toBe(false);
  });
  after(() => {
    server.close();
    server.closeAllConnections();
  });
  afterEach(async function () {
    if (this.currentTest?.state === "failed") await capture("launch-failure");
  });

  it("reports an unavailable keychain, clears the key and starts keyless chat", async () => {
    await control("Connect a provider").click();
    await test("add-account").click();
    await test("account-provider").selectByAttribute("value", "compatible");
    await test("account-name").setValue("Missing keychain");
    await test("account-endpoint").setValue(endpoint);
    await test("account-key").setValue("disposable-test-value");
    await test("save-account").click();
    await expect($('form [role="alert"]')).toHaveText(expect.stringContaining("OS keychain"));
    await expect(test("account-key")).toHaveValue("");
    await capture("keychain-unavailable");
    await $("button=Cancel").click();
    await expect(test("provider-row")).not.toExist();
    await addAccount(endpoint, "ollama", "Home", "qwen3");
    await addAccount(endpoint, "lmStudio", "Studio", "gemma3");
    await control("Close settings").click();
    await model().selectByVisibleText("qwen3 · Home");
    await submit(root);
    await saved(root);
    expect(calls).toHaveLength(1);
    expect(calls[0].model).toBe("qwen3");
    await capture("first-chat");
    await inspectUpdates("dark");
    await quitOnXvfb();
  });

  it("reopens a standalone chat, cancels a transfer, then sends the reviewed history", async () => {
    await browser.reloadSession();
    await model().waitForEnabled({ timeout: 30000 });
    await browser.setWindowSize(1180, 900);
    await expect(row(root)).toHaveAttribute("aria-current", "page");
    expect(calls).toHaveLength(1);
    await model().selectByVisibleText("gemma3 · Studio");
    await submit(follow);
    await expect(review()).toHaveText(expect.stringContaining(endpoint));
    await expect(review()).toHaveText(expect.stringContaining(root));
    await capture("destination-review");
    await review().$("button=Cancel").click();
    expect(calls).toHaveLength(1);
    await control("Send message").click();
    await sendReviewed(follow);
    expect(calls[1].model).toBe("gemma3");
    expect(calls[1].messages.map((m) => m.content)).toEqual([root, replies[0], follow]);
    expect(fs.existsSync(path.join(base, "command-ran"))).toBe(false);
  });

  it("forks pricing to a second model, checks margin separately and returns one conclusion", async () => {
    await (await $$('[aria-label="Fork at response"]'))[1].click();
    const fork = "Fork of " + root;
    await expect(row(fork)).toHaveAttribute("aria-current", "page");
    await model().waitForEnabled();
    await model().selectByVisibleText("qwen3 · Home");
    await submit(pricing);
    await sendReviewed(pricing);
    expect(calls[2].model).toBe("qwen3");
    await action(fork, "Rename");
    await control("Chat title").setValue("Pricing check");
    await browser.keys("Enter");
    await action("Pricing check", "New child chat");
    await expect(row("New chat")).toHaveAttribute("aria-current", "page");
    await model().selectByVisibleText("gemma3 · Studio");
    await submit(nested);
    await saved(nested);
    expect(calls[3].messages).toEqual([{ role: "user", content: nested }]);
    await capture("margin");
    await control("Return to parent").click();
    await expect(input()).toHaveValue(margin);
    await control("Send message").click();
    await sendReviewed(margin);
    await $("article:last-of-type").$('[aria-label="Return to parent"]').click();
    await expect(row(root)).toHaveAttribute("aria-current", "page");
    await expect(input()).toHaveValue(recommendation);
    await control("Send message").click();
    await sendReviewed(recommendation);
    expect(calls[5].messages.map((m) => m.content)).toEqual([
      root,
      replies[0],
      follow,
      replies[1],
      recommendation,
    ]);
    await expect($$("article")).toBeElementsArrayOfSize(3);
    await $("button*=Settings").click();
    await test("theme-light").click();
    await control("Close settings").click();
    await $("main > header").moveTo();
    await capture("launch-plan");
    await inspectUpdates("light");
    await browser.setWindowSize(452, 800);
    await control("Expand sidebar").waitForDisplayed();
    await capture("launch-narrow");
    await browser.setWindowSize(1180, 900);
    await control("Collapse sidebar").waitForDisplayed();
  });

  it("reopens a populated profile and finds a Unicode title from the keyboard", async () => {
    await quitOnXvfb();
    const db = new DatabaseSync(database);
    try {
      db.exec(`
        BEGIN;
        WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<500)
        INSERT INTO conversations(id,title,updated_at)
          SELECT 'sample-'||i, 'Részletek 東京 '||i, datetime('now','-1 day') FROM n;
        WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<200)
        INSERT INTO runs(id,conversation_id,parent,destination,context,status,usage,created_at)
          SELECT 'turn-'||i,'sample-423',CASE WHEN i>1 THEN 'turn-'||(i-1) END,
            r.destination,'[]','completed',r.usage,r.created_at
          FROM n CROSS JOIN (SELECT * FROM runs LIMIT 1) AS r;
        INSERT INTO message_parts(id,run_id,role,body)
          SELECT 'q-'||id,id,'user','Verify the departure time for '||id FROM runs
          WHERE conversation_id='sample-423';
        INSERT INTO message_parts(id,run_id,role,body)
          SELECT 'a-'||id,id,'assistant','The ferry leaves at **07:30**. Arrive fifteen minutes early.' FROM runs
          WHERE conversation_id='sample-423';
        UPDATE conversations SET head='turn-200' WHERE id='sample-423';
        COMMIT;
      `);
    } finally {
      db.close();
    }
    const start = performance.now();
    await browser.reloadSession();
    await model().waitForEnabled({ timeout: 30000, interval: 50 });
    const ready = performance.now();
    await browser.keys(["Control", "k"]);
    const search = control("Search chats");
    await expect(search).toBeFocused();
    await search.setValue("東京 423");
    await test("search-result").waitForDisplayed({ timeout: 15000, interval: 50 });
    const found = performance.now();
    await browser.keys("Enter");
    await $("article:nth-of-type(200)").waitForExist({ timeout: 30000, interval: 50 });
    const opened = performance.now();
    console.log("500 chats + 200 turns, milliseconds", {
      restart: Math.round(ready - start),
      keyboardSearch: Math.round(found - ready),
      open: Math.round(opened - found),
    });
    expect(calls).toHaveLength(6);
    await capture("history");
  });
});
