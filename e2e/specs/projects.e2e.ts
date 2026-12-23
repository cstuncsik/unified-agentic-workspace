import { $, browser, expect } from "@wdio/globals";
import { once } from "node:events";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import {
  action,
  addAccount,
  capture,
  completed,
  control,
  input,
  model,
  open,
  review,
  row,
  saved,
  submit,
  test,
} from "../chat";
import { attach, guide, landscape } from "../files";

const project = "Danube field guide";
const instructions = "Cite the timetable and page number.";
const question = "When does the island ferry leave?";
const pdf = "River crossings.pdf";
const original = "Island ferry departs at 07:15 from Pier 6.";
const revised = "Island ferry departs at 08:40 from Pier 4.";
const personal = "Use a 24-hour clock.";
const group = "Our group travels with two bicycles.";
const note = "Meet at the ticket kiosk.";
const home = "qwen3 · Home";
const studio = "mistral · Studio";
const vision = "llava · Home";

interface Message {
  role: string;
  content: string | { type: string; image_url?: { url: string } }[];
}
const calls: { model: string; messages: Message[] }[] = [];
const latest = () => calls.at(-1)!;
const context = (messages: Message[]) =>
  JSON.stringify(messages.filter(({ role }) => role !== "assistant"));

// Only return a departure when the document text reached the server. A prior
// assistant reply can remain in history and must not count as new retrieval.
function answer(messages: Message[]) {
  const data = context(messages);
  if (data.includes("image_url")) return "A blue river runs below the wooded hills.";
  if (data.includes(revised))
    return "The updated departure is **08:40 from Pier 4**.\n\nRiver crossings.pdf · Page 2";
  if (!data.includes(original)) return "I don't have a timetable for that crossing.";
  const prompt = messages.at(-1)?.content;
  if (typeof prompt === "string" && prompt.includes("bicycles"))
    return "The timetable doesn’t say whether bicycles are allowed. Check at the ticket kiosk.";
  return "The island ferry leaves **Pier 6 at 07:15**. (River crossings.pdf · Page 2)";
}

const server = createServer(async (req, res) => {
  let body = "";
  for await (const chunk of req) body += chunk;
  const call = JSON.parse(body);
  calls.push(call);
  const delta = { content: answer(call.messages), reasoning_content: "private-reasoning" };
  res.writeHead(200, { "Content-Type": "text/event-stream" });
  res.end("data: " + JSON.stringify({ choices: [{ delta }] }) + "\n\ndata: [DONE]\n\n");
});

const inspector = () => test("context-inspector");
const projectFile = () => test("project-dialog").$('[data-testid="file-row"][data-state="ready"]');
const dropGuide = (timetable: string) =>
  attach('[aria-label="Attach project files"]', "drop", pdf, "application/pdf", guide(timetable));
const fileRow = (state: string) =>
  test("composer").$('[data-testid="file-row"][data-owner="chat"][data-state="' + state + '"]');
const item = (kind: string) => review().$('[data-testid="context-item"][data-kind="' + kind + '"]');
const click = async (name: string) => control(name).click();
const desktop = () => browser.setWindowSize(1240, 1010);

async function narrow(name: string) {
  await browser.setWindowSize(440, 650);
  await control("Expand sidebar").waitForDisplayed();
  await capture(name);
  expect(
    await browser.execute(() =>
      Array.from(document.querySelectorAll("main,main header,article,.composer,textarea")).every(
        (el) => el.scrollWidth <= el.clientWidth + 1,
      ),
    ),
  ).toBe(true);
  await desktop();
  await $("#sidebar").waitForDisplayed();
}

async function moveToProject(title: string) {
  await action(title, "Move to project");
  await control("Chat project").selectByVisibleText(project);
  await click("Move chat");
  await control("Chat project").waitForExist({ reverse: true });
  await expect(control("Project settings")).toHaveAttribute("title", project);
}

async function createProject(name: string, text = "") {
  await click("New project");
  await control("Project name").setValue(name);
  if (text) await control("Project instructions").setValue(text);
  await click("Create project");
  await expect(row("New chat")).toHaveAttribute("aria-current", "page");
  await model().waitForEnabled();
  await model().selectByVisibleText(home);
}

async function confirmRemoval() {
  await test("confirm-dialog").waitForDisplayed();
  await test("confirm-dialog").$('button[data-variant="danger"]').click();
  await expect(test("confirm-dialog")).not.toBeDisplayed();
}

async function saveMemory(text: string) {
  await control("Memory text").setValue(text);
  await click("Save memory");
  await expect(test("memory-view")).toHaveText(expect.stringContaining(text));
}

async function approve(prompt: string, fresh = false) {
  await review().waitForDisplayed();
  const before = calls.length;
  // Compare the actual checkbox selection, in displayed order, with the
  // received OpenAI-compatible messages including the reviewed image bytes.
  const selected = await browser.execute(() => {
    const rows = document.querySelectorAll(
      '[data-testid="destination-review"] [data-testid="context-item"]',
    );
    return Array.from(rows)
      .filter((row) => row.querySelector("input:checked"))
      .map((row) => {
        const text = row.querySelector(".content")?.textContent;
        const url = row.querySelector("img")?.src;
        return url
          ? [
              { type: "text", text },
              { type: "image_url", image_url: { url } },
            ]
          : text;
      });
  });
  await review()
    .$(fresh ? "button=Send in new chat" : "button=Send selected")
    .click();
  await saved(prompt);
  expect(calls).toHaveLength(before + 1);
  expect(JSON.stringify(latest())).not.toContain("private-reasoning");
  if (fresh) expect(latest().messages).toEqual([{ role: "user", content: prompt }]);
  else expect(latest().messages.map(({ content }) => content)).toEqual([...selected, prompt]);
}

function imageUrl() {
  const images = latest().messages.flatMap(({ content }) =>
    typeof content === "string" ? [] : content.filter((part) => part.type === "image_url"),
  );
  expect(images).toHaveLength(1);
  return images[0].image_url!.url;
}

describe("project knowledge and sharing", () => {
  let base: string;
  let failures = 0;
  before(async () => {
    server.listen(0, "127.0.0.1");
    await once(server, "listening");
    base = "http://127.0.0.1:" + (server.address() as AddressInfo).port + "/v1";
    await desktop();
    await control("Connect a provider").waitForDisplayed({ timeout: 30000 });
    await click("Connect a provider");
    await addAccount(base, "ollama", "Home", "qwen3, llava");
    await addAccount(base, "lmStudio", "Studio", "mistral");
    await click("Close settings");
  });
  after(() => {
    server.close();
    server.closeAllConnections();
  });
  afterEach(async function () {
    if (this.currentTest?.state === "failed") await capture("projects-failure-" + ++failures);
  });

  it("combines a project PDF, a pasted note, a reusable prompt and opt-in memories", async () => {
    await createProject(project, instructions);
    await click("Open project " + project);
    await dropGuide(original);
    await expect(projectFile().$("strong")).toHaveAttribute("title", pdf);
    await control("Close project").waitForEnabled();
    await capture("project-files");
    await click("Close project");
    await attach(
      '[aria-label="Message"]',
      "paste",
      "Meetup.md",
      "text/markdown",
      Buffer.from(note),
    );
    await expect(fileRow("ready").$("strong")).toHaveAttribute("title", "Meetup.md");

    await click("Open chat details");
    await click("Memory");
    await click("Personal memory");
    await click("Add personal memory");
    await saveMemory(personal);
    await click("Project memory");
    await click("Add project memory");
    await saveMemory("One passenger travels by bicycle.");
    await click("Edit project memory");
    await saveMemory(group);
    await click("Close chat details");

    await click("Reusable prompts");
    await click("New prompt");
    await control("Prompt name").setValue("Ferry times");
    await control("Prompt text").setValue(question);
    await click("Save prompt");
    await click("Use Ferry times");
    await expect(input()).toHaveValue(question);
    await click("Open chat details");
    await expect(inspector()).toHaveText(expect.stringContaining(original));
    await expect(test("context-budget")).toHaveText(expect.stringContaining("128"));
    expect(calls).toHaveLength(0);
    await control("Send message").waitForEnabled();
    await click("Send message");
    await expect(item("passage")).toHaveText(expect.stringContaining("Page 2"));
    await approve(question);
    expect(calls).toHaveLength(1);
    const sent = context(latest().messages);
    for (const value of [original, pdf, "Page 2", personal, group, note])
      expect(sent).toContain(value);
    expect(sent).not.toMatch(/Visitor centre hours|One passenger/);
    expect(latest().messages.filter((m) => m.role === "system")).toEqual([
      { role: "system", content: instructions },
    ]);
    await expect(completed()).toHaveText(expect.stringContaining("Pier 6 at 07:15"));
    await expect(test("turn-sources")).toHaveText(expect.stringContaining("Page 2"));
    await click("Memory");
    await expect(test("memory-view")).toHaveText(expect.stringContaining(group));
    await capture("memory");
    await click("Remember response");
    await expect(control("Memory text")).toHaveValue(expect.stringContaining("Pier 6 at 07:15"));
    await control("Memory scope").selectByVisibleText(project);
    await capture("proposed-memory");
    await click("Close memory");
    await click("Context");
    await input().setValue("Can we bring bicycles on the island ferry?");
    await expect(inspector()).toHaveText(expect.stringContaining(original));
    await capture("context-inspector");
    await click("Close chat details");
  });

  it("shows the new destination, cancels without sending and excludes a chat file", async () => {
    await $("button*=Settings").click();
    await test("theme-light").click();
    await click("Close settings");
    await model().selectByVisibleText(studio);
    const followUp = await input().getValue();
    await click("Send message");
    await review().waitForDisplayed();
    const preview = await review().getText();
    for (const value of [base, "Studio", "mistral", original, instructions, personal, group, note])
      expect(preview).toContain(value);
    await review().$("button=Cancel").click();
    await expect(input()).toHaveValue(followUp);
    expect(calls).toHaveLength(1);
    await click("Send message");
    await item("file").$('input[type="checkbox"]').click();
    await item("file").scrollIntoView({ block: "end" });
    await capture("project-review");
    await approve(followUp);
    expect(latest().model).toBe("mistral");
    expect(context(latest().messages)).toContain(original);
    expect(context(latest().messages)).not.toContain(note);
    expect(context(latest().messages)).not.toContain("Pier 6 at 07:15");
  });

  it("keeps the second project and temporary chat outside the first project", async () => {
    await createProject("Alpine trails");
    const query = "Can I take an island ferry?";
    await submit(query);
    await approve(query);
    expect(context(latest().messages)).toContain(personal);
    for (const value of [original, pdf, group, note, question, instructions])
      expect(JSON.stringify(latest())).not.toContain(value);

    await click("Temporary chat");
    await model().waitForEnabled();
    await model().selectByVisibleText(home);
    const privateQuery = "Is there an island ferry on Sundays?";
    await submit(privateQuery);
    await saved(privateQuery);
    expect(latest().messages).toEqual([{ role: "user", content: privateQuery }]);
    await expect(control("Remember response")).not.toExist();
    await narrow("temporary-narrow");
    await click("Open chat details");
    await click("Memory");
    await expect(test("memory-view")).toHaveText(expect.stringContaining("off for temporary"));
    await expect(control("Personal memory")).not.toExist();
    await click("Close chat details");

    // A temporary chat can use project files and instructions, while both
    // personal and project memories remain out of scope.
    await moveToProject(privateQuery);
    const local = "We leave on Sunday.";
    await attach('[data-testid="composer"]', "drop", "Trip.txt", "text/plain", Buffer.from(local));
    await expect(fileRow("ready").$("strong")).toHaveAttribute("title", "Trip.txt");
    const crossing = "Which pier serves the island ferry?";
    await submit(crossing);
    await review().waitForDisplayed();
    await expect(item("memory")).not.toExist();
    await approve(crossing);
    const request = context(latest().messages);
    for (const value of [original, instructions, local]) expect(request).toContain(value);
    for (const value of [note, personal, group]) expect(request).not.toContain(value);
    await narrow("temporary-project-narrow");
  });

  it("replaces and removes passages across restart while preserving the original reply", async () => {
    await open(question);
    await click("Open project " + project);
    await click("Replace " + pdf);
    await dropGuide(revised);
    await expect(projectFile()).toHaveText(expect.stringContaining("v2"));
    await control("Close project").waitForEnabled();
    await click("Close project");
    const updated = "Check the revised island ferry schedule.";
    await submit(updated);
    await expect(item("passage")).toHaveText(expect.stringContaining(revised));
    await approve(updated);
    expect(context(latest().messages)).toContain(revised);
    expect(context(latest().messages)).not.toContain(original);
    expect(context(latest().messages)).not.toContain(note);
    await expect(completed()).toHaveText(expect.stringContaining("08:40 from Pier 4"));
    await capture("revised-timetable");

    await click("Open project " + project);
    await click("Remove " + pdf);
    await confirmRemoval();
    await expect(projectFile()).not.toExist();
    await click("Close project");
    const count = calls.length;
    await browser.reloadSession();
    await completed().waitForDisplayed({ timeout: 30000 });
    await desktop();
    expect(calls).toHaveLength(count);
    const after = "Is the island ferry schedule still available?";
    await submit(after);
    await review().waitForDisplayed();
    await expect(item("passage")).not.toExist();
    await approve(after);
    const sent = context(latest().messages);
    for (const value of [original, revised, pdf, note]) expect(sent).not.toContain(value);
    expect(JSON.stringify(latest())).toContain("Pier 6 at 07:15");
    await expect(completed()).toHaveText(expect.stringContaining("don't have a timetable"));
  });

  it("sends a bare prompt in a fresh chat and detaches a moved chat on project deletion", async () => {
    await model().selectByVisibleText(home);
    const fresh = "Plan an afternoon walk.";
    await submit(fresh);
    await approve(fresh, true);
    await moveToProject(fresh);
    const moved = "Include a river crossing.";
    await submit(moved);
    await approve(moved);
    expect(context(latest().messages)).toContain(group);
    expect(context(latest().messages)).toContain(instructions);

    await click("Open chat details");
    await click("Memory");
    await click("Delete project memory");
    await confirmRemoval();
    await expect(test("memory-view")).not.toHaveText(expect.stringContaining(group));
    await click("Personal memory");
    await expect(control("Personal memory")).not.toBeSelected();
    await click("Close chat details");
    const disabled = "Any other stops?";
    await submit(disabled);
    await approve(disabled);
    for (const value of [personal, group]) expect(context(latest().messages)).not.toContain(value);
    await click("Open chat details");
    await click("Memory");
    await click("Delete personal memory");
    await confirmRemoval();
    await expect(test("memory-view")).not.toHaveText(expect.stringContaining(personal));
    await click("Close chat details");
    await click("Open project " + project);
    await click("Delete project");
    await confirmRemoval();
    await expect(control("Open project " + project)).not.toExist();
    await expect(row(question)).toExist();
    const detached = "How long is the walk?";
    await submit(detached);
    await saved(detached);
    expect(context(latest().messages)).toContain(fresh);
    expect(context(latest().messages)).not.toContain(instructions);
  });

  it("blocks malformed files and incompatible images, then sends a real image by explicit choice", async () => {
    await $("button*=New chat").click();
    await model().selectByVisibleText(home);
    const selector = '[data-testid="chat-file-input"]';
    await attach(selector, "change", "Broken.pdf", "application/pdf", Buffer.from("%PDF-invalid"));
    await expect(fileRow("failed").$("strong")).toHaveAttribute("title", "Broken.pdf");
    await expect(fileRow("failed").$('[role="alert"]')).toBeDisplayed();
    await click("Remove Broken.pdf");
    await confirmRemoval();
    await expect(fileRow("failed")).not.toExist();
    await attach(selector, "change", "River.png", "image/png", Buffer.from(landscape, "base64"));
    await expect(fileRow("ready").$("strong")).toHaveAttribute("title", "River.png");
    const describeImage = "What do you see in the landscape?";
    const before = calls.length;
    await submit(describeImage);
    await expect(item("file").$('[role="alert"]')).toBeDisplayed();
    await expect(review().$("button=Send selected")).toBeDisabled();
    await capture("text-only-image");
    await review().$("button=Cancel").click();
    expect(calls).toHaveLength(before);
    await model().selectByVisibleText(vision);
    await click("Send message");
    await expect(item("file").$("img")).toBeDisplayed();
    await capture("vision-image");
    await approve(describeImage);
    expect(latest().model).toBe("llava");
    const dataUrl = imageUrl();
    expect(dataUrl.startsWith("data:image/png;base64,")).toBe(true);
    const png = Buffer.from(dataUrl.split(",")[1], "base64");
    expect([png.readUInt32BE(16), png.readUInt32BE(20)]).toEqual([72, 48]);

    await click("Fork at response");
    await expect(row("Fork of " + describeImage)).toHaveAttribute("aria-current", "page");
    await action(describeImage, "Delete");
    await expect(test("confirm-dialog")).toHaveText(expect.stringContaining("attachments"));
    await confirmRemoval();
    await expect(row(describeImage)).not.toExist();
    const forkQuestion = "Describe the colours in the hills.";
    await submit(forkQuestion);
    await expect(item("file").$("img")).toBeDisplayed();
    await approve(forkQuestion);
    expect(imageUrl()).toBe(dataUrl);
  });

  it("warns about an over-budget draft locally, even for multibyte input", async () => {
    const before = calls.length;
    await click("Open chat details");
    await browser.execute(() => {
      const draft = document.querySelector<HTMLTextAreaElement>('textarea[aria-label="Message"]')!;
      draft.value = "河".repeat(44_000);
      draft.dispatchEvent(new Event("input", { bubbles: true }));
    });
    await expect(test("context-budget").$('[role="alert"]')).toBeDisplayed();
    expect(calls).toHaveLength(before);
  });
});
