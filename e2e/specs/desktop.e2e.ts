import { $, browser, expect } from "@wdio/globals";
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import path from "node:path";
import { addAccount, capture, control, input, model, test } from "../chat";

const transcript = "Summarize the notes from yesterday’s ferry crossing.";
const prompt = "Summarize the notes from yesterday’s crossing and suggest a departure time.";
const followUp = "Include the last ferry home.";
const xvfb =
  process.platform === "linux" &&
  process.env.DISPLAY === ":99" &&
  (process.env.UAW_XVFB_SHORTCUTS === "1" || process.env.UAW_XVFB_CAPTURE === "1");
let base: string;
let helper: string;
const uploads: string[] = [];
const messages: string[] = [];
let cancelled = false;
const server = createServer(async (req, res) => {
  const chunks: Buffer[] = [];
  for await (const chunk of req) chunks.push(chunk);
  const body = Buffer.concat(chunks).toString("latin1");
  if (req.url === "/v1/audio/transcriptions") {
    uploads.push(body);
    if (uploads.length === 1) {
      res.once("close", () => (cancelled = true));
      return;
    }
    res.writeHead(200, { "Content-Type": "application/json" });
    res.end(JSON.stringify({ text: transcript }));
  } else if (req.url === "/v1/chat/completions") {
    messages.push(Buffer.concat(chunks).toString());
    res.writeHead(200, { "Content-Type": "text/event-stream" });
    res.write(
      "data: " +
        JSON.stringify({
          choices: [
            {
              delta: {
                content:
                  "The first ferry leaves at **07:30**. Arrive fifteen minutes early for the quieter crossing.",
              },
            },
          ],
        }) +
        "\n\n",
    );
  } else {
    res.writeHead(404);
    res.end();
  }
});

const enter = async () => {
  await control("Voice input").click();
  await $("button=Start recording").waitForEnabled();
  await expect(control("Transcription destination")).toHaveText(
    expect.stringContaining(base + "/audio/transcriptions"),
  );
  await $("button=Start recording").click();
  await $("button=Stop and transcribe").waitForDisplayed();
};
async function save() {
  await $("button=Save preferences").waitForEnabled();
  await $("button=Save preferences").click();
}
const expand = () => $("button=Open in main window");

describe("voice input and quick chat", () => {
  let interrupted = false;
  beforeEach(function () {
    if (interrupted) this.skip();
  });
  before(async () => {
    server.listen(0, "127.0.0.1");
    await once(server, "listening");
    base = "http://127.0.0.1:" + (server.address() as AddressInfo).port + "/v1";
    await control("Connect a provider").waitForDisplayed({ timeout: 30_000 });
    if (xvfb) {
      helper = path.join(process.env.UAW_TEST_DATA_DIR!, "shortcut-x11");
      execFileSync("cc", ["e2e/shortcut-x11.c", "-lX11", "-o", helper]);
    }
  });
  after(() => {
    server.close();
    server.closeAllConnections();
  });
  afterEach(async function () {
    if (this.currentTest?.state === "failed") {
      interrupted = true;
      await capture("desktop-failure");
    }
  });

  it("binds a separate transcription account and tests a conflicting shortcut", async () => {
    await control("Connect a provider").click();
    await addAccount(base, "ollama", "Home", "qwen3");
    await addAccount(base, "compatible", "Harbor speech");
    await test("desktop-tab").click();
    await control("Transcription account").selectByVisibleText("Harbor speech · OpenAI-compatible");
    await control("Transcription model").setValue("whisper-local");
    if (xvfb) {
      await control("Enable global shortcut").click();
      await control("Shortcut key").selectByVisibleText("J");
      const conflict = spawn(helper, ["reserve"]);
      try {
        const [ready] = await once(conflict.stdout, "data");
        expect(ready.toString().trim()).toBe("ready");
        await save();
        await expect($('dialog [role="alert"]')).toHaveText(
          expect.stringContaining("taken or unavailable"),
        );
      } finally {
        conflict.stdin.end();
      }
      await control("Shortcut key").selectByVisibleText("M");
      await save();
      await $("span=Shortcut active").waitForDisplayed();
      await control("Shortcut key").selectByVisibleText("L");
      await expect(control("Shortcut key")).toHaveValue("L");
    }
    await save();
    await $(xvfb ? "span=Shortcut active" : "span=Saved").waitForDisplayed();
    await capture("shortcut-settings-dark");
    await control("Close settings").click();
    await model().selectByVisibleText("qwen3 · Home");
  });

  it("discards on Close and opens one compact chat from the registered shortcut", async () => {
    await enter();
    await capture("voice-recording-dark");
    if (xvfb) {
      const ids = execFileSync("xdotool", ["search", "--onlyvisible", "--name", "^UAW"], {
        encoding: "utf8",
      })
        .trim()
        .split("\n");
      expect(ids.length).toBe(1);
      execFileSync(helper, [ids[0]]);
      await $('dialog [role="alert"]').waitForDisplayed();
      await control("Close voice input").click();
      execFileSync("xdotool", ["key", "ctrl+shift+l"]);
    } else {
      await $("button=Discard").click();
      await control("Open quick chat").click();
    }
    await expand().waitForDisplayed();
    expect(uploads).toHaveLength(0);
    expect(await browser.getWindowHandles()).toHaveLength(1);
    await enter();
    await $("button=Discard").click();
    expect(uploads).toHaveLength(0);
    await enter();
    await $("button=Stop and transcribe").click();
    await browser.waitUntil(() => uploads.length === 1);
    await $("button=Cancel").click();
    await browser.waitUntil(() => cancelled);
    await expect(input()).toHaveValue("");
    expect(messages).toHaveLength(0);
  });

  it("reviews synthetic audio, edits the transcript and hands off during streaming", async () => {
    await enter();
    await $("button=Stop and transcribe").click();
    await expect(control("Transcript")).toHaveValue(transcript);
    await capture("voice-review-narrow");
    expect(uploads).toHaveLength(2);
    expect(uploads[1]).toContain("RIFF");
    expect(uploads[1]).toContain("whisper-local");
    await control("Transcript").setValue(prompt);
    await $("button=Add to draft").click();
    await expect(input()).toHaveValue(prompt);
    expect(messages).toHaveLength(0);
    const selection = await model().getValue();
    await control("Send message").click();
    await $('article[data-status="streaming"]').waitForDisplayed();
    await input().setValue(followUp);
    await capture("quick-chat-dark");
    await expand().click();
    await control("Open quick chat").waitForDisplayed();
    await expect(input()).toHaveValue(followUp);
    await expect(model()).toHaveValue(selection);
    await control("Stop response").click();
    await $('article[data-status="stopped"]').waitForDisplayed();
    await expect($(".prompt")).toHaveText(prompt);
    expect(messages).toHaveLength(1);
    expect(messages[0]).toContain(prompt);
    expect(messages[0]).not.toContain(transcript);
    expect(messages[0]).not.toContain("whisper-local");
    await capture("quick-chat-handoff");
  });

  it("restores the same stopped conversation, draft and shortcut without replay", async () => {
    if (xvfb) {
      await $("button*=Settings").click();
      await test("desktop-tab").click();
      await $("button=Quit UAW").click();
      const quit = test("confirm-dialog").$('button[data-variant="danger"]');
      await quit.waitForDisplayed();
      // Let the script return to WebDriver before closing its native app.
      await browser.execute(() => {
        window.setTimeout(() => {
          document
            .querySelector<HTMLButtonElement>(
              '[data-testid="confirm-dialog"] button[data-variant="danger"]',
            )
            ?.click();
        }, 100);
      });
      await browser.waitUntil(
        () => spawnSync("xdotool", ["search", "--name", "^UAW"]).status === 1,
      );
    }
    await browser.reloadSession();
    await $('article[data-status="stopped"]').waitForDisplayed({ timeout: 30_000 });
    await expect(input()).toHaveValue(followUp);
    expect(messages).toHaveLength(1);
    if (xvfb) {
      execFileSync("xdotool", ["key", "ctrl+shift+l"]);
      await expand().click();
    }
    await $("button*=Settings").click();
    await test("theme-light").click();
    await test("desktop-tab").click();
    await expect(control("Transcription model")).toHaveValue("whisper-local");
    if (xvfb) {
      await expect(control("Shortcut key")).toHaveValue("L");
      await capture("shortcut-settings-light");
      await browser.setWindowSize(452, 760);
      await capture("shortcut-settings-narrow");
      await browser.setWindowSize(1180, 780);
      await control("Enable global shortcut").click();
      await save();
      await $("span=Saved").waitForDisplayed();
    }
    await control("Close settings").click();
    await control("Open quick chat").click();
    await expand().waitForDisplayed();
    await capture("quick-chat-light");
    await expect(input()).toHaveValue(followUp);
    expect(uploads).toHaveLength(2);
    await enter();
    await $("button=Stop and transcribe").click();
    await expect(control("Transcript")).toHaveValue(transcript);
    await capture("voice-review-light");
    await $("button=Discard").click();
    await expect(input()).toHaveValue(followUp);
    expect(messages).toHaveLength(1);
  });
});
