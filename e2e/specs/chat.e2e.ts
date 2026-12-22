import { browser, $, $$, expect } from "@wdio/globals";
import fs from "node:fs";
import { execFileSync } from "node:child_process";
import path from "node:path";
import { createServer } from "node:http";
import { once } from "node:events";
import type { AddressInfo } from "node:net";

const prompt = "How should I plan a weekend photo walk in Budapest?";
const followUp = "Suggest a starting point for the first hour.";
const partial = [
  "## Start with the light",
  "",
  "For a **two-hour walk**, pick a short route along the Danube. You’ll have time to wait for a frame instead of rushing to the next bridge.",
  "",
  "1. **Blue hour** · Look for reflections along the river.",
  "2. **Sunrise** · Cross the bridge and follow the light into the side streets.",
  "",
  "Pack one lens and leave room to improvise.",
].join("\n");
const hidden = "private-reasoning";
const key = "dummy-fixture-only";
const calls: { url: string; body: string }[] = [];
let base: string;
let closed = false;
const fixture = createServer(async (req, res) => {
  const url = req.url!;
  if (url === "/v1/models") {
    res.setHeader("Content-Type", "application/json");
    res.end(JSON.stringify({ data: [{ id: "claude-sonnet-4-6" }] }));
    return;
  }
  let body = "";
  for await (const chunk of req) body += chunk;
  calls.push({ url, body });
  if (req.headers["x-api-key"] === "invalid-key") {
    res.writeHead(401);
    res.end("do not display this body or invalid-key");
    return;
  }
  res.writeHead(200, { "Content-Type": "text/event-stream" });
  const send = (data: unknown) => res.write("data: " + JSON.stringify(data) + "\n\n");
  if (url === "/v1/messages") {
    send({
      type: "message_start",
      message: { id: "private-message-id", usage: { input_tokens: 18 } },
    });
    send({ type: "content_block_delta", delta: { type: "thinking_delta", thinking: hidden } });
    send({ type: "content_block_delta", delta: { type: "text_delta", text: partial } });
    // Stall until the real Stop action closes the socket.
    res.once("close", () => {
      closed = true;
    });
  } else if (url === "/v1/responses") {
    send({
      type: "response.output_text.delta",
      delta:
        "Start at **Batthyány tér**. Walk south towards the Chain Bridge for a clear view across the river.",
    });
    send({
      type: "response.completed",
      response: { usage: { input_tokens: 23, output_tokens: 19 } },
    });
    res.end();
  } else {
    send({
      choices: [
        {
          delta: {
            reasoning_content: hidden,
            content:
              "Save this checklist locally.\n\n~~~js\nconst bag = ['camera', 'lens', 'water'];\n~~~",
          },
        },
      ],
    });
    res.end("data: [DONE]\n\n");
  }
});

const test = (name: string) => $('[data-testid="' + name + '"]');
const control = (name: string) => $('[aria-label="' + name + '"]');
const model = () => control("Chat model");
const input = () => control("Message");
const review = () => test("destination-review");
const completed = () => $('article:last-child[data-status="completed"]');

async function capture(name: string) {
  const dir = process.env.UAW_SCREENSHOTS;
  if (!dir) return;
  // Let WebKit paint the changed dialog/viewport before taking its snapshot.
  await browser.executeAsync((done: () => void) => {
    requestAnimationFrame(() => requestAnimationFrame(() => done()));
  });
  fs.mkdirSync(dir, { recursive: true });
  // WebKitGTK's WebDriver screenshot endpoint can hang on a modal after
  // reloadSession. In Docker, capture the app rectangle on the isolated Xvfb
  // display instead. Do not read from a developer's desktop.
  if (process.env.UAW_XVFB_CAPTURE !== "1")
    throw new Error("Use the isolated Docker test image for screenshots.");
  const { width, height, x, y } = await browser.getWindowRect();
  execFileSync(
    "import",
    [
      "-window",
      "root",
      "-crop",
      width + "x" + height + "+" + x + "+" + y,
      "-strip",
      path.join(dir, name + ".png"),
    ],
    { timeout: 5000 },
  );
}

async function add(provider: string, name: string, models?: string, secret?: string) {
  await test("add-account").click();
  await test("account-provider").selectByAttribute("value", provider);
  await test("account-name").setValue(name);
  await test("account-endpoint").setValue(base);
  if (secret) await test("account-key").setValue(secret);
  if (models) await test("account-models").setValue(models);
  if (name === "Studio") await capture("account-setup");
  await test("save-account").click();
  await test("add-account").waitForDisplayed();
}

async function submit(text: string) {
  await input().setValue(text);
  await control("Send message").waitForEnabled();
  await control("Send message").click();
}

describe("multi-provider conversation", () => {
  before(async () => {
    fixture.listen(0, "127.0.0.1");
    await once(fixture, "listening");
    base = "http://127.0.0.1:" + (fixture.address() as AddressInfo).port + "/v1";
    await browser.setWindowSize(1180, 780);
    await control("Connect a provider").waitForDisplayed({ timeout: 30000 });
  });
  after(() => {
    fixture.close();
    fixture.closeAllConnections();
  });
  afterEach(async function () {
    if (this.currentTest?.state === "failed") await capture("failure");
  });

  it("discovers models, accepts manual IDs and stops a stalled Anthropic stream", async () => {
    await control("Connect a provider").click();
    await add("anthropic", "Field notes", undefined, key);
    await test("refresh-models").click();
    await expect(test("provider-row")).toHaveText(expect.stringContaining("Connected"));
    await add("openAi", "Studio", "gpt-5.4", key);
    await add("ollama", "Home", "qwen3");
    await control("Close settings").click();
    await model().selectByVisibleText("claude-sonnet-4-6 · Field notes");
    await control("Reasoning effort").selectByVisibleText("medium");
    await input().setValue(prompt);
    await browser.keys("Enter");
    await $('article[data-status="streaming"] .reply').waitForDisplayed();
    await capture("streaming");
    await control("Stop response").click();
    await $('article[data-status="stopped"]').waitForDisplayed();
    await browser.waitUntil(() => closed);
    expect(calls.length).toBe(1);
    expect(calls[0].url).toBe("/v1/messages");
    expect(JSON.parse(calls[0].body).output_config.effort).toBe("medium");
  });

  it("reopens without replay, cancels sharing, then sends only the reviewed text to OpenAI", async () => {
    await browser.reloadSession();
    await $('article[data-status="stopped"]').waitForDisplayed({ timeout: 30000 });
    await expect($(".reply")).toHaveText(expect.stringContaining("Start with the light"));
    await $("button*=Settings").click();
    await test("theme-light").click();
    await control("Close settings").click();
    await model().selectByVisibleText("gpt-5.4 · Studio");
    await submit(followUp);
    await review().waitForDisplayed();
    const content = await review().getText();
    expect(content).toContain(base);
    expect(content).toContain(prompt);
    expect(content).toContain(followUp);
    expect(content).toContain("Start with the light");
    expect(content).not.toContain(hidden);
    await $("button=Cancel").click();
    await expect(input()).toHaveValue(followUp);
    expect(calls.length).toBe(1);
    await control("Send message").click();
    await review().waitForDisplayed();
    await (await $$('dialog input[type="checkbox"]'))[1].click();
    await capture("destination-review");
    await $("button=Send selected").click();
    await completed().waitForDisplayed();
    expect(calls.length).toBe(2);
    expect(calls[1].url).toBe("/v1/responses");
    expect(JSON.parse(calls[1].body).input).toEqual([
      { role: "user", content: prompt },
      { role: "user", content: followUp },
    ]);
    await expect(completed()).toHaveText(expect.stringContaining("42 tokens reported"));
    await expect($("article:first-child")).toHaveText(expect.stringContaining("Field notes"));
  });

  it("finishes via loopback with no cloud fallback, remembers exclusions and handles narrow windows", async () => {
    await model().selectByVisibleText("qwen3 · Home");
    await expect(control("Reasoning effort")).not.toExist();
    await browser.setWindowSize(440, 620);
    await submit("What should I pack?");
    await review().waitForDisplayed();
    expect(await review().getText()).not.toContain("Start with the light");
    await $("button=Send selected").click();
    await $(".hljs-keyword").waitForExist();
    await expect(completed()).toHaveText(expect.stringContaining("Cost unavailable"));
    expect(calls.length).toBe(3);
    expect(calls[2].url).toBe("/v1/chat/completions");
    expect(calls[2].body).not.toMatch(/Start with the light|private-reasoning|private-message-id/);
    expect(
      await browser.execute(() =>
        Array.from(document.querySelectorAll("main,.conversation,article,textarea")).every(
          (el) => el.scrollWidth <= el.clientWidth + 1,
        ),
      ),
    ).toBe(true);
    await browser.waitUntil(() =>
      browser.execute(() => {
        const view = document.querySelector('[aria-label="Conversation"]')!;
        return view.scrollHeight - view.scrollTop - view.clientHeight < 4;
      }),
    );
    await capture("narrow");
    await browser.setWindowSize(1180, 780);
    await control("Open chat details").click();
    await capture("local-chat");
    await control("Close chat details").click();
    await $(".code-block button").click();
    await expect($(".code-block button")).toHaveText("Copied");
  });

  it("never invokes a CLI or leaks server diagnostics when an API key fails", async () => {
    await $("button*=Settings").click();
    await test("providers-tab").click();
    await add("anthropic", "Other", "claude-haiku-4-5", "invalid-key");
    await control("Close settings").click();
    await model().selectByVisibleText("claude-haiku-4-5 · Other");
    await submit("Test a fresh request");
    await $("button=Send in new chat").click();
    await $('article[data-status="failed"]').waitForDisplayed();
    expect(calls.length).toBe(4);
    expect(JSON.parse(calls[3].body).messages).toEqual([
      { role: "user", content: "Test a fresh request" },
    ]);
    const text = await $("body").getText();
    expect(text).toContain("401");
    expect(text).not.toMatch(/invalid-key|do not display|dummy-fixture-only/);
    const profile = process.env.UAW_TEST_DATA_DIR!;
    expect(fs.existsSync(path.join(profile, "cli-ran"))).toBe(false);
    for (const name of ["chat.sqlite", "chat.sqlite-wal"]) {
      const bytes = fs.readFileSync(path.join(profile, "v1", name));
      for (const value of [key, "invalid-key", hidden, "private-message-id"])
        expect(bytes.includes(value)).toBe(false);
    }
  });

  it("recovers an active checkpoint without resending and keeps edit and retry variants", async () => {
    await $("button*=New chat").click();
    await model().selectByVisibleText("claude-sonnet-4-6 · Field notes");
    await submit("Try a different walking route");
    await $('article[data-status="streaming"] .reply').waitForDisplayed();
    const count = calls.length;
    await browser.reloadSession();
    await $('article[data-status="interrupted"]').waitForDisplayed({ timeout: 30000 });
    await expect($(".reply")).toHaveText(expect.stringContaining("Start with the light"));
    expect(calls.length).toBe(count);
    await model().selectByVisibleText("qwen3 · Home");
    await control("Retry response").click();
    await review().waitForDisplayed();
    await $("button=Send selected").click();
    await completed().waitForDisplayed();
    await expect(control("Response variants")).toHaveText("2 of 2");
    await control("Regenerate response").click();
    await expect(control("Response variants")).toHaveText("3 of 3");
    await control("Edit message").click();
    await expect(input()).toHaveValue("Try a different walking route");
    await submit("A shorter walk");
    await expect(control("Response variants")).toHaveText("4 of 4");
    await control("Previous variant").click();
    await expect($(".prompt")).toHaveText("Try a different walking route");
    await control("Previous variant").click();
    await expect(control("Response variants")).toHaveText("2 of 4");
    await control("Previous variant").click();
    await $('article[data-status="interrupted"]').waitForDisplayed();
    await expect($(".reply")).toHaveText(expect.stringContaining("Start with the light"));
    expect(calls.length).toBe(count + 3);
  });
});
