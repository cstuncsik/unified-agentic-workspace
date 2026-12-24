import { once } from "node:events";
import { createServer } from "node:http";
import { readFileSync } from "node:fs";
import path from "node:path";
import type { AddressInfo } from "node:net";
import { dashboard, draft, localEdit, proposal } from "../dashboard";
import { $, browser, expect } from "@wdio/globals";
import { capture, control, test, addAccount, model, review, saved, submit } from "../chat";

const source = () => control("Artifact source");
const stage = () => control("Artifact preview");
async function click(name: string) {
  const button = control(name);
  await button.waitForEnabled();
  await button.click();
}
async function setSource(value: string) {
  await source().waitForDisplayed();
  await browser.execute((text) => {
    const el = document.querySelector<HTMLTextAreaElement>('[aria-label="Artifact source"]')!;
    el.value = text;
    el.dispatchEvent(new Event("input", { bubbles: true }));
  }, value);
  await expect(test("artifact-dirty")).toHaveText("Draft saved");
}
async function exact(text: string) {
  await source().waitForDisplayed();
  await browser.waitUntil(
    () =>
      browser.execute(
        (expected) =>
          document.querySelector<HTMLTextAreaElement>('[aria-label="Artifact source"]')?.value ===
          expected,
        text,
      ),
    { timeoutMsg: "Expected byte-identical artifact source, including the trailing newline." },
  );
}
async function blank(format: string, title: string) {
  await click("Artifacts");
  await click("New artifact");
  await control("New artifact title").setValue(title);
  await control("Artifact format").selectByAttribute("value", format);
  await click("Create artifact");
  await source().waitForDisplayed();
}
async function mode(name: "Source" | "Preview") {
  await $("span=" + name).click();
  await expect(control(name)).toBeSelected();
}
async function ready() {
  await expect(stage()).toHaveAttribute("data-state", "ready");
}
const output = () =>
  browser.execute(
    () =>
      document.querySelector('[data-testid="preview-surface"]')?.shadowRoot?.querySelector("div")
        ?.textContent ?? "",
  );
const interact = () =>
  browser.execute(() =>
    document
      .querySelector('[data-testid="preview-surface"]')!
      .shadowRoot!.querySelector("button")!
      .click(),
  );

const create = "Build an interactive dashboard for Harbor departures.";
const revise = "Highlight Friday in green and clarify the total.";
const requests: { model: string; messages: { content: string }[] }[] = [];
let deniedRequests = 0;
const fixture = createServer(async (req, res) => {
  if (req.url !== "/v1/chat/completions" || req.method !== "POST") {
    deniedRequests++;
    return res.writeHead(403).end();
  }
  let request = "";
  for await (const chunk of req) request += chunk;
  const input = JSON.parse(request);
  requests.push(input);
  const content = "```jsx\n" + (input.model === "qwen3" ? dashboard : proposal) + "```";
  res.writeHead(200, { "Content-Type": "text/event-stream" });
  const delta = { content, reasoning_content: "synthetic-reasoning" };
  res.end("data: " + JSON.stringify({ choices: [{ delta }] }) + "\n\ndata: [DONE]\n\n");
});
let base: string;

describe("interactive artifacts", () => {
  before(async () => {
    fixture.listen(0, "127.0.0.1");
    await once(fixture, "listening");
    base = "http://127.0.0.1:" + (fixture.address() as AddressInfo).port + "/v1";
    await browser.setWindowSize(1270, 900);
    await control("Artifacts").waitForDisplayed({ timeout: 30000 });
  });
  after(() => {
    fixture.close();
    fixture.closeAllConnections();
  });
  afterEach(async function () {
    if (this.currentTest?.state === "failed") await capture("artifact-failure");
  });
  it("creates a linked React dashboard and dispatches local state changes", async () => {
    await click("Connect a provider");
    await addAccount(base, "ollama", "Home", "qwen3");
    await addAccount(base, "lmStudio", "Studio", "mistral");
    await click("Close settings");
    await model().selectByVisibleText("qwen3 · Home");
    await submit(create);
    await saved(create);
    await click("Create artifact from response");
    await expect(control("Artifact format")).toHaveValue("react");
    await control("New artifact title").setValue("Harbor departures");
    await capture("creation-dark");
    await click("Create artifact");
    await exact(dashboard);
    await test("artifact-link").waitForDisplayed();
    await capture("source-dark");
    await mode("Preview");
    await ready();
    expect(await output()).toContain("423");
    await interact();
    await browser.waitUntil(async () => (await output()).includes("497"));
    await capture("dashboard-dark");
    await $("button*=Settings").click();
    await test("theme-light").click();
    await click("Close settings");
    await capture("dashboard-light");
    // The divider tracks when Vue has switched between drawer and desktop layouts.
    await browser.setWindowSize(452, 810);
    await control("Artifact panel width").waitForExist({ reverse: true });
    await capture("dashboard-narrow");
    await browser.setWindowSize(1270, 900);
    await control("Artifact panel width").waitForExist();
    await mode("Source");
    await setSource(localEdit);
    await click("Save version");
    await expect(test("artifact-editor")).toHaveText(expect.stringContaining("Saved v2"));
  });

  it("sends exactly the reviewed revision and preserves both concurrent edits", async () => {
    await setSource(draft);
    await click("Ask model to revise");
    await test("revise-artifact").waitForDisplayed();
    await model().selectByVisibleText("mistral · Studio");
    await submit(revise);
    await review().waitForDisplayed();
    await expect(review()).toHaveText(expect.stringContaining("Studio"));
    const part = review().$('[data-kind="artifact"]');
    await expect(part).toHaveText(expect.stringContaining("Island connections"));
    await capture("review");
    await review().$("button=Cancel").click();
    expect(requests).toHaveLength(1);
    await click("Send message");
    await review().$("button=Send selected").click();
    await saved(revise);
    expect(requests).toHaveLength(2);
    expect(requests[1].model).toBe("mistral");
    const wire = requests[1].messages.map((x) => x.content);
    expect(wire.filter((text) => text.endsWith(localEdit))).toHaveLength(1);
    expect(wire.join("")).not.toMatch(/North quay|Harbor traffic|synthetic-reasoning/);
    await test("artifact-conflict").waitForDisplayed();
    await exact(draft);
    await capture("conflict");
    await click("Compare proposal");
    const diff = test("artifact-comparison");
    await expect(diff).toHaveText(expect.stringContaining("Weekly ridership"));
    await expect(diff).toHaveText(expect.stringContaining("North quay"));
    await capture("compare");
    await click("Version history");
    await control("View version 3").waitForDisplayed();
    await capture("history");
    await click("View version 1");
    await exact(dashboard);
    await click("Restore version");
    await expect(test("artifact-editor")).toHaveText(expect.stringContaining("Restored as v4"));
    await capture("restore");
    await click("Export version");
    await expect(test("artifact-editor")).toHaveText(expect.stringContaining("Exported v4"));
    const file = path.join(process.env.UAW_TEST_DATA_DIR!, "v1", "exports", "artifact.jsx");
    expect(readFileSync(file).equals(Buffer.from(dashboard))).toBe(true);
    await click("Back to editor");
    await exact(draft);
  });

  it("recovers the draft after restart and reopens both pinned messages", async () => {
    await browser.reloadSession();
    await browser.setWindowSize(1270, 900);
    await test("artifact-link").waitForDisplayed({ timeout: 30000 });
    await capture("message-links");
    await test("artifact-link").click();
    await exact(dashboard);
    await click("Go to message");
    await click("Artifacts");
    await test("artifact-row").click();
    await exact(draft);
    await capture("recovered");
    await click("Version history");
    await click("View version 3");
    await exact(proposal);
    await click("Close artifact panel");
    expect(requests).toHaveLength(2);
  });
  it("exposes a private HTML document and no host services, navigation or resource loads", async () => {
    await blank("html", "Preview boundaries");
    const initial = await browser.getUrl();
    const sentinel = base + "/blocked";
    await setSource(`<!doctype html><html><body>
      <h2>Passenger manifest</h2>
      <button id="check">Verify locally</button>
      <img src="${sentinel}">
      <svg><image href="${sentinel}"/><foreignObject><iframe src="${sentinel}"></iframe></foreignObject></svg>
      <meta http-equiv="refresh" content="0;url=${sentinel}">
      <form action="${sentinel}"></form><a href="${sentinel}">Local only</a>
      <style>@import url("${sentinel}");</style>
      <div style="background:url(${sentinel})">No remote images</div>
      <script>
      document.getElementById('check').addEventListener('click',function() {
        const names = ["__TAURI_INTERNALS__","__TAURI__","ipc","webkit","chrome","parent","top","process","require","localStorage","sessionStorage","indexedDB","fetch","WebSocket","XMLHttpRequest","Worker","open","location","postMessage"]
        const blocked = names.every(name => !globalThis[name] && !window[name]) &&
          !document.querySelector('#app') && !document.cookie && !window.navigator?.clipboard
        if(window.fetch) window.fetch("${sentinel}")
        if(window.__TAURI_INTERNALS__?.invoke) window.__TAURI_INTERNALS__.invoke("save_prompt",{id:null,name:"blocked",body:"blocked"})
        this.textContent = blocked ? "Verified · Offline" : "Unexpected access"
      })
      </script>
    </body></html>`);
    await mode("Preview");
    await ready();
    await interact();
    await browser.waitUntil(async () => (await output()).includes("Verified · Offline"));
    expect(
      await browser.execute(() => {
        const tree = document.querySelector('[data-testid="preview-surface"]')!.shadowRoot!;
        return !!tree.querySelector(
          "a,script,img,form,iframe,image,foreignObject,meta,link,[href],[src],[onclick],[style*='url']",
        );
      }),
    ).toBe(false);
    expect(await browser.getUrl()).toBe(initial);
    expect(deniedRequests).toBe(0);
    await capture("isolated-html");
    await click("Close artifact panel");
  });

  it("renders local Markdown, literal code, SVG and a directed Mermaid graph", async () => {
    for (const [format, title, text, selector] of [
      [
        "markdown",
        "Schedule",
        "# Morning departures\n\n**Pier 6** · 07:15\n\n![map](" + base + "/blocked)",
        "h1",
      ],
      ["code", "Totals", "const total = daily.reduce((sum, count) => sum + count);", "pre code"],
      [
        "svg",
        "Flag",
        '<svg viewBox="0 0 220 130"><rect x="10" y="10" width="200" height="110" rx="8" fill="#524cb5"/><text x="32" y="75" fill="white">Pier 6</text></svg>',
        "svg rect",
      ],
      [
        "mermaid",
        "Crossing",
        "flowchart TD\n A[North quay] --> B[Check in]\n B --> C[Board at Pier 6]",
        "svg polygon",
      ],
    ]) {
      await blank(format, title);
      await setSource(text);
      await mode("Preview");
      await ready();
      expect(
        await browser.execute(
          (sel) =>
            !!document
              .querySelector('[data-testid="preview-surface"]')
              ?.shadowRoot?.querySelector(sel),
          selector,
        ),
      ).toBe(true);
      if (format === "mermaid") await capture("mermaid");
      await click("Close artifact panel");
    }
    expect(deniedRequests).toBe(0);
  });

  it("keeps source through compiler, dependency and runtime failures, Stop, timeout and restart", async () => {
    await blank("react", "Trip counter");
    for (const [failure, text, message] of [
      ["syntax", "export default function Counter( {", "syntax"],
      [
        "import",
        'import { LineChart } from "recharts"\nexport default () => <LineChart/>',
        "bundled React",
      ],
      [
        "runtime",
        'export default function Counter() { throw Error("unavailable") }',
        "component logic",
      ],
    ]) {
      await setSource(text);
      await mode("Preview");
      await expect(stage()).toHaveAttribute("data-state", "failed");
      await expect(stage()).toHaveText(expect.stringContaining(message));
      await capture("error-" + failure);
      await mode("Source");
      await exact(text);
    }
    const loop =
      "export default function Counter() {\n  function calculate() {\n    while (true) {}\n  }\n  return <button onClick={calculate}>Calculate total</button>\n}";
    await setSource(loop);
    await mode("Preview");
    await ready();
    await interact();
    await browser.pause(180);
    await click("Stop preview");
    await expect(stage()).toHaveAttribute("data-state", "stopped");
    await capture("stopped");
    await click("Restart preview");
    await ready();
    await interact();
    await expect(stage()).toHaveAttribute("data-state", "failed", { wait: 9000 });
    await expect(stage()).toHaveText(expect.stringContaining("timed out"));
    await capture("timeout");
    await mode("Source");
    await exact(loop);
    await click("Close artifact panel");
    await click("Artifacts");
    await test("artifact-row").click();
    await exact(loop);
    expect(requests).toHaveLength(2);
    expect(deniedRequests).toBe(0);
  });
});
