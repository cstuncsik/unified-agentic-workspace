import { $, $$, browser, expect } from "@wdio/globals";
import { once } from "node:events";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import {
  addAccount,
  capture,
  completed,
  control,
  input,
  model,
  review,
  submit,
  test,
} from "../chat";

const root = "Budapest weekend";
const fork = "Fork of " + root;
const first = "Plan a weekend in Budapest.";
const middle = "Where should we shoot at sunrise?";
const third = "Plan the afternoon.";
const edit = "Save the morning for breakfast.";
const followUp = "What if it rains?";
const later = "Which lens should I take?";
const branch = ["Danube walk", "Castle Hill", "Photo stops", "Lens choices", "Packing list"];
const parentDraft = "Allow time for a coffee break.";
const leafDraft = "Can I leave the tripod at home?";
const rootStream = "Compare the two routes.";
const childStream = "Suggest a quieter way up.";
const selected = "Start at **Batthyány tér**. Face east for the first light behind Parliament.";
const answers: Record<string, string> = {
  [first]: "Spend Saturday along the **Danube** and Sunday exploring the hills of Buda.",
  [middle]: "Try the view from the Chain Bridge.",
  [third]: "Cross the river for a late lunch in Pest.",
  [edit]: "Walk to a café near the market before the crowds arrive.",
  [followUp]: "Use the **covered arcade**. Look for reflections on the pavement between showers.",
  [later]: "A single 35 mm prime will cover both stops.",
  [branch[0]]: "Follow the river north to the Chain Bridge and cross to the Buda side.",
  [branch[1]]: "Walk up the steps beside the funicular for a clear view across the Danube.",
  [branch[2]]: "Try the old stone passageways for a frame within a frame.",
  [branch[3]]: "Choose a 35 mm lens for the streets and an 85 mm for details.",
  [branch[4]]: [
    "## A light kit for the day",
    "",
    "Pack for the walk first. Keep the camera ready and the rest in a small shoulder bag.",
    "",
    "1. **Camera** with a 35 mm lens and a spare battery",
    "2. **Microfiber cloth** for mist along the river",
    "3. **Light jacket** for the wind on Castle Hill",
  ].join("\n"),
  [rootStream]: "The **riverside path** is flatter. Castle Hill has fewer people before breakfast.",
  [childStream]: "Take the shaded stairs at the end of the square.",
};

type Message = { role: string; content: string };
const user = (content: string) => ({ role: "user", content });
const assistant = (content: string) => ({ role: "assistant", content });
const prefix = [user(first), assistant(answers[first]), user(middle), assistant(selected)];
const calls: { model: string; messages: Message[] }[] = [];
const openStreams = new Set<string>();
const server = createServer(async (req, res) => {
  let body = "";
  for await (const chunk of req) body += chunk;
  const call = JSON.parse(body);
  calls.push(call);
  const prompt = call.messages.at(-1).content;
  const retry =
    prompt === middle && calls.filter((c) => c.messages.at(-1)?.content === middle).length > 1;
  const delta = { content: retry ? selected : answers[prompt], reasoning_content: "hidden" };
  res.writeHead(200, { "Content-Type": "text/event-stream" });
  res.write("data: " + JSON.stringify({ choices: [{ delta }] }) + "\n\n");
  if (prompt === rootStream || prompt === childStream) {
    openStreams.add(prompt);
    res.once("close", () => openStreams.delete(prompt));
  } else res.end("data: [DONE]\n\n");
});

const row = (title: string) => $('[data-testid="recent-chat"][title="' + title + '"]');
const stream = () => $('article[data-status="streaming"] .reply');
const crumb = (title: string) => control("Conversation path").$('button[title="' + title + '"]');

async function open(title: string) {
  await row(title).click();
  await expect(row(title)).toHaveAttribute("aria-current", "page");
  await browser.waitUntil(
    async () => (await model().isEnabled()) || (await control("Stop response").isExisting()),
  );
}

async function action(title: string, name: string) {
  await control("Actions for " + title).click();
  await control("Chat actions")
    .$("button=" + name)
    .click();
}

async function saved(prompt: string) {
  // A previous turn can still be the last element until the pending run
  // commits. Re-query on each poll instead of retaining that element.
  await browser.waitUntil(
    async () => (await $("article:last-of-type .prompt").getText()) === prompt,
  );
  await completed().waitForExist();
  await model().waitForEnabled();
}

async function send(prompt: string) {
  await submit(prompt);
  await saved(prompt);
}

describe("conversation history", () => {
  let base: string;
  before(async () => {
    server.listen(0, "127.0.0.1");
    await once(server, "listening");
    base = "http://127.0.0.1:" + (server.address() as AddressInfo).port + "/v1";
    await browser.setWindowSize(1180, 780);
    await control("Connect a provider").waitForDisplayed({ timeout: 30000 });
    await control("Connect a provider").click();
    await addAccount(base, "ollama", "Home", "qwen3");
    await addAccount(base, "lmStudio", "Studio", "gemma3");
    await control("Close settings").click();
    await model().selectByVisibleText("qwen3 · Home");
  });
  after(() => {
    server.close();
    server.closeAllConnections();
  });
  afterEach(async function () {
    if (this.currentTest?.state === "failed") await capture("history-failure");
  });

  it("freezes the chosen middle variant and reviews exactly what reaches the second account", async () => {
    await send(first);
    await action(first, "Rename");
    await control("Chat title").setValue(root);
    await browser.keys("Enter");
    await row(root).waitForDisplayed();
    await action(root, "Star");
    await test("starred-chat").waitForDisplayed();
    await send(middle);
    await (await $$('[aria-label="Regenerate response"]'))[1].click();
    await expect(control("Response variants")).toHaveText("2 of 2");
    await expect(completed()).toHaveText(expect.stringContaining("Batthyány"));
    await send(third);
    await (await $$('[aria-label="Fork at response"]'))[1].click();
    await expect(row(fork)).toHaveAttribute("aria-current", "page");
    await expect(crumb(root)).toBeDisplayed();
    await expect($$("article")).toBeElementsArrayOfSize(2);
    await model().waitForEnabled();
    await model().selectByVisibleText("gemma3 · Studio");
    await submit(followUp);
    await expect(review()).toHaveText(expect.stringContaining(base));
    await expect(review()).toHaveText(expect.stringContaining("Batthyány"));
    await expect(review()).not.toHaveText(expect.stringContaining(third));
    await $("button=Cancel").click();
    expect(calls).toHaveLength(4);

    await open(root);
    await (await $$('[aria-label="Edit message"]'))[1].click();
    await expect(input()).toHaveValue(middle);
    await send(edit);
    await open(fork);
    await expect(input()).toHaveValue(followUp);
    expect(await model().getValue()).toContain("gemma3");
    await control("Send message").waitForEnabled();
    await control("Send message").click();
    await review().waitForDisplayed();
    await $("button=Send selected").click();
    await saved(followUp);
    expect(calls.at(-1)?.model).toBe("gemma3");
    expect(calls.at(-1)?.messages).toEqual([...prefix, user(followUp)]);
    await browser.setWindowSize(1180, 940);
    await $("main > header").moveTo();
    await capture("fork");
    await browser.setWindowSize(1180, 780);
  });

  it("nests five independent chats with separate drafts, then restores a collapsed path", async () => {
    await open(root);
    let parent = root;
    for (const title of branch) {
      await action(parent, "New child chat");
      await expect(row("New chat")).toHaveAttribute("aria-current", "page");
      await expect($("article")).not.toExist();
      await expect(input()).toHaveValue("");
      await model().selectByVisibleText("qwen3 · Home");
      await send(title);
      await row(title).waitForDisplayed();
      expect(calls.at(-1)?.messages).toEqual([user(title)]);
      if (title === branch[0]) await input().setValue(parentDraft);
      parent = title;
    }
    await input().setValue(leafDraft);
    await $("main > header").moveTo();
    await capture("nested-tree");
    await control("Collapse " + branch[0]).click();
    await expect(row(branch[1])).not.toExist();
    const count = calls.length;
    await browser.reloadSession();
    await control("Expand " + branch[0]).waitForDisplayed({ timeout: 30000 });
    await expect(row(branch[1])).not.toExist();
    await expect(input()).toHaveValue(leafDraft);
    await expect($(".prompt")).toHaveText(branch[4]);
    expect(calls).toHaveLength(count);
  });

  it("finds a grandchild by reply text, reveals its path and returns its answer for review", async () => {
    await browser.setWindowSize(1180, 780);
    await $("button*=Settings").click();
    await test("theme-light").click();
    await control("Close settings").click();
    await browser.keys(["Control", "k"]);
    const search = $('input[aria-label="Search chats"]');
    await expect(search).toBeFocused();
    await search.setValue("funicular");
    await expect(test("search-result")).toHaveText(expect.stringContaining(branch[1]));
    await capture("search");
    await browser.keys("Enter");
    await expect(row(branch[1])).toHaveAttribute("aria-current", "page");
    await expect(crumb(branch[0])).toBeDisplayed();
    await expect($(".reply")).toHaveText(expect.stringContaining("funicular"));
    await capture("revealed");
    await browser.setWindowSize(440, 660);
    await control("Expand sidebar").waitForDisplayed();
    expect(
      await browser.execute(() =>
        Array.from(document.querySelectorAll("main,main header,nav,article,textarea")).every(
          (el) => el.scrollWidth <= el.clientWidth + 1,
        ),
      ),
    ).toBe(true);
    await capture("narrow-path");
    await browser.setWindowSize(1180, 780);
    await $("#sidebar").waitForDisplayed();
    const count = calls.length;
    await control("Return to parent").click();
    await expect(input()).toHaveValue(expect.stringContaining(parentDraft));
    await expect(input()).toHaveValue(expect.stringContaining(answers[branch[1]]));
    await control("Send message").waitForEnabled();
    await control("Send message").click();
    await expect(review()).toHaveText(expect.stringContaining(answers[branch[1]]));
    await capture("return-review");
    await $("button=Cancel").click();
    expect(calls).toHaveLength(count);
  });

  it("scopes stop to one of two streams and keeps a hidden child active through archive", async () => {
    await open(branch[1]);
    await submit(childStream);
    await stream().waitForDisplayed();
    await open(root);
    await submit(rootStream);
    await stream().waitForDisplayed();
    await control("Collapse " + root).click();
    await expect(row(branch[1])).not.toExist();
    await control("Stop response").click();
    await $('article[data-status="stopped"]').waitForDisplayed();
    await browser.waitUntil(() => !openStreams.has(rootStream));
    expect(openStreams.has(childStream)).toBe(true);
    await $('[data-testid="chat-activity"][data-status="streaming"]').waitForDisplayed();
    await browser.setWindowSize(1180, 940);
    await capture("collapsed-activity");
    await action(root, "Archive");
    await expect(row(branch[0])).toBeDisplayed();
    await open(branch[1]);
    await expect(stream()).toHaveText(answers[childStream]);
    const count = calls.length;
    await browser.reloadSession();
    await $('article[data-status="interrupted"]').waitForDisplayed({ timeout: 30000 });
    await expect($('article[data-status="interrupted"] .reply')).toHaveText(answers[childStream]);
    expect(calls).toHaveLength(count);
  });

  it("protects independent children and keeps the original fork after deleting its source", async () => {
    await expect(control("Archived chats")).toHaveAttribute("aria-expanded", "false");
    await control("Archived chats").click();
    await test("archived-chat").click();
    await expect(test("archived-chat")).toHaveAttribute("aria-current", "page");
    await action(root, "Delete");
    await test("confirm-dialog").waitForDisplayed();
    await $('[data-testid="confirm-dialog"] button[data-variant="danger"]').click();
    await expect(test("archived-chat")).not.toExist();
    await expect(row(branch[0])).toBeDisplayed();
    await open(fork);
    await send(later);
    expect(calls.at(-1)?.messages).toEqual([
      ...prefix,
      user(followUp),
      assistant(answers[followUp]),
      user(later),
    ]);
  });
});
