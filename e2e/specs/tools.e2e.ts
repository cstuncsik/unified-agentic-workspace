import path from "node:path";
import { $, $$, browser, expect } from "@wdio/globals";
import {
  addAccount,
  capture,
  completed,
  control,
  model,
  open,
  review,
  row,
  saved,
  submit,
  test,
} from "../chat";
import { toolsFixture, hours, pier, source } from "../tools";

const root = "Plan an island visit";
const ferry = "Check ferry departures";
const park = "Find the park hours";
const night = "Check the night ferry";
const prompt = "Check the pier";
const approvals = '[data-testid="tool-call"][data-status="approval"]';
const pending = (name: string) => $(approvals + '[data-name="' + name + '"]');
const desktop = () => browser.setWindowSize(1220, 940);

async function decide(name: string, approve = true) {
  const call = pending(name);
  await call.waitForDisplayed({ timeout: 10000 });
  const button = call.$('[data-testid="' + (approve ? "approve-tool" : "deny-tool") + '"]');
  await button.scrollIntoView({ block: "center" });
  await button.click();
}

async function add(kind: string, name: string, endpoint: string) {
  await test("add-integration").waitForEnabled();
  await test("add-integration").click();
  await test("integration-kind").selectByAttribute("value", kind);
  await test("integration-name").setValue(name);
  await test("integration-endpoint").setValue(endpoint);
  if (kind === "http") await capture("mcp-configuration");
  await test("save-integration").click();
  await $('[data-testid="integration-row"][data-name="' + name + '"]').waitForDisplayed();
}
async function send(text: string) {
  await submit(text);
  await review().waitForDisplayed();
  await review().$("button=Send selected").click();
}

describe("tools, policy and delegated research", () => {
  let fixture: Awaited<ReturnType<typeof toolsFixture>>;
  before(async () => {
    fixture = await toolsFixture();
    await desktop();
    await control("Connect a provider").waitForDisplayed({ timeout: 30000 });
    await control("Connect a provider").click();
    await addAccount(fixture.base, "ollama", "Home", "qwen3");
    await addAccount(fixture.base, "lmStudio", "Studio", "mistral");
  });
  after(() => fixture.close());
  afterEach(async function () {
    if (this.currentTest?.state === "failed") await capture("tools-failure");
  });
  it("discovers a scoped HTTP tool, reviews one exact action and records the result", async () => {
    await test("tools-tab").click();
    await add("http", "River transit", fixture.mcp);
    await test("test-integration").click();
    await test("permission-mode").waitForEnabled();
    await test("permission-mode").selectByAttribute("value", "ask");
    await test("save-permission").click();
    await test("save-permission").waitForExist({ reverse: true });
    await add("searxng", "Island index", fixture.search);
    await capture("mcp-discovery");
    await control("Close settings").click();
    await model().selectByVisibleText("qwen3 · Home");
    await control("Tools and limits").click();
    await test("use-mcp").waitForEnabled();
    await test("use-mcp").click();
    await test("apply-tools").click();
    await send(prompt);
    await test("approve-tool").waitForDisplayed({ timeout: 10000 });
    await expect(test("tool-arguments")).toHaveText(expect.stringContaining('"pier": 6'));
    await capture("permission-review");
    expect(fixture.toolCalls).toHaveLength(0);
    await test("approve-tool").click();
    await saved(prompt);
    expect(fixture.toolCalls).toEqual([{ name: "timetable", arguments: { pier: 6 } }]);
    await test("tool-call").$("summary").click();
    await expect(test("tool-result")).toHaveText(expect.stringContaining(pier));
    await capture("tool-history");
    await model().selectByVisibleText("mistral · Studio");
    await submit("Check again");
    await review().waitForDisplayed();
    await expect(review().$('[data-kind="tool"]')).toHaveText(expect.stringContaining(pier));
    await capture("tool-transfer");
    await review().$("button=Cancel").click();
    expect(fixture.requests).toHaveLength(2);
    await $("button*=New chat").click();
  });
  it("runs two approved children, denies an out-of-scope search and stops only the grandchild", async () => {
    await model().selectByVisibleText("qwen3 · Home");
    await $("button*=Settings").click();
    await test("theme-light").click();
    await control("Close settings").click();
    await control("Tools and limits").click();
    await test("search-provider").waitForEnabled();
    await test("search-provider").selectByVisibleText("Island index");
    await test("use-delegation").click();
    await capture("shared-limits");
    await test("apply-tools").click();
    await send(root);
    await browser.waitUntil(async () => (await $$(approvals).length) === 2);
    expect(fixture.requests).toHaveLength(3);
    await decide("delegate");
    await browser.waitUntil(async () => (await $$(approvals).length) === 1);
    await expect(pending("delegate")).toHaveText(expect.stringContaining("Studio"));
    await capture("child-review");
    await decide("delegate");
    await browser.waitUntil(() => fixture.requests.length === 5);
    const children = fixture.requests.slice(3);
    expect(children.map((c) => c.model).sort()).toEqual(["mistral", "qwen3"]);
    for (const request of children) {
      expect(request.messages).toEqual([
        { role: "user", content: request.model === "qwen3" ? ferry : park },
      ]);
      expect(request.tools?.map((t) => t.function.name)).toEqual([
        request.model === "qwen3" ? "delegate" : "web_search",
      ]);
    }
    await control("Expand " + root).waitForDisplayed();
    // A stale parent approval must not satisfy the collapsed-child check.
    await browser.waitUntil(async () => (await $$(approvals).length) === 0);
    await expect(test("chat-activity")).toHaveAttribute(
      "aria-label",
      expect.stringContaining("2 awaiting approval"),
    );
    await capture("collapsed-delegation");
    await control("Expand " + root).click();
    await row(park).waitForDisplayed();
    await test("run-budget").$("summary").click();
    await browser.waitUntil(
      async () => (await $$('[data-testid="chat-activity"][data-status="approval"]').length) >= 2,
    );
    await capture("parallel-children");
    await open(ferry);
    await pending("web_search").waitForDisplayed();
    await expect(test("approve-tool")).not.toExist();
    await capture("outside-allowance");
    await decide("web_search", false);
    await decide("delegate");
    await control("Expand " + ferry).waitForDisplayed();
    await control("Expand " + ferry).click();
    await open(night);
    await expect($("article .reply")).toHaveText(expect.stringContaining("Reading the timetable"));
    await control("Stop response").click();
    await $('article[data-status="stopped"]').waitForDisplayed();
    await browser.waitUntil(() => fixture.stopped);
    await expect($("article .reply")).toHaveText(expect.stringContaining("Reading the timetable"));
    await capture("scoped-stop");
    expect(fixture.queries).toHaveLength(0);
    await open(park);
    await pending("web_search").waitForDisplayed();
    await browser.setWindowSize(440, 700);
    await control("Expand sidebar").waitForDisplayed();
    await pending("web_search").waitForDisplayed();
    await capture("search-narrow");
    expect(
      await browser.execute(() =>
        Array.from(
          document.querySelectorAll("main,article,.composer,[data-testid=tool-call]"),
        ).every((el) => el.scrollWidth <= el.clientWidth + 1),
      ),
    ).toBe(true);
    await decide("web_search");
    await completed().waitForDisplayed();
    expect(fixture.queries).toEqual(["Island park hours"]);
    await expect(test("tool-citation")).toHaveAttribute("href", source);
    await expect(completed()).toHaveText(expect.stringContaining(hours));
    await desktop();
    await control("Collapse sidebar").waitForDisplayed();
    await test("tool-call").$("summary").click();
    await capture("web-citations");
    await open(root);
    await pending("handoff").waitForDisplayed();
    await expect(pending("handoff")).toHaveText(expect.stringContaining(hours));
    expect(fixture.requests.filter((r) => r.messages.at(0)?.content === root)).toHaveLength(1);
    await capture("handoff");
    await decide("handoff");
    await saved(root);
    await expect(completed()).toHaveText(expect.stringContaining(hours));
    expect(fixture.requests.at(-1)?.messages.filter((m) => m.role === "tool")).toHaveLength(2);
    expect(JSON.stringify(fixture.requests)).not.toMatch(/private-reasoning|remote-id-/);
    await test("run-budget").$("summary").click();
    await capture("delegation-result");
    const count = fixture.requests.length;
    await browser.reloadSession();
    await row(root).waitForDisplayed({ timeout: 30000 });
    await saved(root);
    await expect(test("tool-citation")).toHaveAttribute("href", source);
    expect(fixture.requests).toHaveLength(count);
    expect(fixture.toolCalls).toHaveLength(1);
    expect(fixture.queries).toHaveLength(1);
  });
  it("requires explicit trust to launch a local executable and negotiates with the legacy fixture", async () => {
    await desktop();
    await $("button*=Settings").click();
    await test("tools-tab").click();
    await test("add-integration").waitForEnabled();
    await test("add-integration").click();
    await test("integration-kind").selectByAttribute("value", "stdio");
    await test("integration-name").setValue("Local probe");
    await test("integration-endpoint").setValue(process.execPath);
    await test("integration-args").setValue(path.resolve("scripts/feasibility/mcp-fixture.mjs"));
    await expect(test("save-integration")).not.toBeEnabled();
    await test("integration-trust").click();
    await capture("stdio-trust");
    await test("save-integration").click();
    const probe = $('[data-testid="integration-row"][data-name="Local probe"]');
    await probe.waitForDisplayed({ timeout: 30000 });
    await probe.scrollIntoView({ block: "center" });
    await probe.$('[data-testid="test-integration"]').click();
    await probe
      .$('[data-testid="permission-row"][data-name="ping"]')
      .waitForDisplayed({ timeout: 30000 });
    await expect(probe).toHaveText(expect.stringContaining("2025-06-18"));
    await control("Close settings").click();
  });
});
