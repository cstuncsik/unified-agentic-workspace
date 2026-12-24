import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils";
import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import AutomationsView from "../src/components/AutomationsView.vue";
import AutomationEditor from "../src/components/automations/AutomationEditor.vue";
import { useChatStore } from "../src/stores/chat";
import { useProvidersStore, type Account } from "../src/stores/providers";
import type { Chat, RecentChat, Review } from "../src/types/chat";
import type { Automations, Occurrence, Schedule } from "../src/types/automation";
import { newPlan, when, stamp } from "../src/utils/automation";
import { useConfirm } from "../src/composables/useConfirm";

enableAutoUnmount(afterEach);

const account: Account = {
  id: "model",
  revision: 7,
  provider: "ollama",
  endpoint: "http://localhost:11434/v1",
  hasKey: false,
  name: "Studio",
  models: ["qwen3"],
  manualModels: [],
};
const chatSummary: RecentChat = {
  id: "thread",
  preview: "River crossings",
  parentId: null,
  relation: "root",
  forkPoint: null,
  starred: false,
  archived: false,
  expanded: true,
  selected: true,
  status: "completed",
  temporary: false,
  projectId: null,
  checkoutId: "local",
};
const schedule: Schedule = {
  id: "briefing",
  version: 5,
  state: "enabled",
  next: 1798200000,
  plan: {
    ...newPlan(),
    name: "Weekday briefing",
    prompt: "Summarize changes",
    model: "qwen3",
    accountId: "model",
    revision: 7,
  },
};
const review: Review = {
  accountId: "model",
  accountName: "Studio",
  revision: 7,
  provider: "ollama",
  endpoint: account.endpoint,
  model: "qwen3",
  reasoning: null,
  prompt: "Summarize changes",
  projectName: null,
  bytes: 200,
  limit: 1024,
  imageBytes: 0,
  imageLimit: 8192,
  excluded: [],
  history: ["Map", "Notes"].map((label) => ({
    id: "file/" + label,
    version: 1,
    kind: "file",
    label,
    bytes: 80,
    role: "user",
    content: "Source " + label,
    image: null,
    imageBytes: 0,
    issue: null,
  })),
  tools: {
    options: schedule.plan.tools,
    definitions: [{ name: "web_search", schema: { type: "object" }, description: "Look up hours" }],
    destinations: ["Island index"],
    policy: 1,
  },
};
const run: Occurrence = {
  id: "job",
  scheduleId: schedule.id,
  version: 5,
  mode: "ask",
  kind: "scheduled",
  status: "approval",
  due: 1798200000,
  missed: 1,
  started: 1798200005,
  finished: null,
  chatId: "result",
  error: null,
  output: "Partial",
  usage: null,
  stopRequested: false,
  actions: [
    {
      id: "request",
      label: "Search",
      destination: "Island index",
      scope: "Ask",
      arguments: { query: "River\u202ecrossings" },
      status: "approval",
      canApprove: true,
      citations: [],
      childChatId: null,
      childRunId: null,
      result: "",
      name: "web_search",
      policy: 1,
    },
  ],
};
const overview: Automations = {
  schedules: [schedule],
  runs: [run],
  scheduler: "System scheduler unavailable",
};
function fixture(cmd: string): unknown {
  if (cmd === "inspect_automation") return review;
  if (cmd === "save_automation") return schedule.id;
  if (cmd === "list_automations") return overview;
  if (cmd === "list_chats") return [chatSummary];
  if (cmd === "list_documents") return [{ id: "map", title: "Route", selected: "B" }];
  if (cmd === "load_document")
    return {
      selected: "B",
      draft: "secret",
      revisions: [
        { id: "A", number: 1 },
        { id: "B", number: 2 },
      ],
    };
  return [];
}
beforeEach(() => {
  setActivePinia(createPinia());
  mockIPC(fixture);
  vi.stubGlobal(
    "ResizeObserver",
    class {
      observe() {}
      unobserve() {}
      disconnect() {}
    },
  );
  HTMLDialogElement.prototype.showModal = function () {
    this.open = true;
  };
  HTMLDialogElement.prototype.close = function () {
    this.open = false;
    this.dispatchEvent(new Event("close"));
  };
  useProvidersStore().accounts = [account];
  const chat = useChatStore();
  chat.recents = [chatSummary];
  chat.selection = chat.models[0].key;
  chat.draft = "Unsent private text";
});
afterEach(() => {
  useConfirm().settle(false);
  clearMocks();
  vi.unstubAllGlobals();
});

const next = '[data-testid="automation-next"]';
const source = '[aria-label="Include Map"]';
const consent = '[data-testid="automation-consent"]';
const field = (label: string) => `[aria-label="${label}"]`;
async function advance(form: {
  get: (selector: string) => { trigger: (event: string) => Promise<unknown> };
}) {
  await form.get("form").trigger("submit");
  await flushPromises();
}
it("starts with a private, read-only weekday schedule and sends only explicitly chosen source IDs", async () => {
  const ipc = vi.fn(fixture);
  mockIPC(ipc);
  const form = mount(AutomationEditor);
  expect(form.get(field("Automation prompt")).element).toHaveProperty("value", "");
  expect(form.get(field("Repeat")).element).toHaveProperty("value", "Weekdays");
  expect(form.get(next).attributes("disabled")).toBeDefined();
  await form.get(field("Automation name")).setValue("Weekday briefing");
  await form.get(field("Automation prompt")).setValue("Summarize changes");
  await form.get(field("Time zone")).setValue("Europe/Budapest");
  await advance(form);
  expect(form.get(field("Read-only")).element).toHaveProperty("checked", true);
  await form.get(field("Source chat")).setValue("thread");
  await flushPromises();
  await advance(form);
  expect(form.text()).toContain(account.endpoint);
  expect(form.get(source).element).toHaveProperty("checked", false);
  await form.get(source).setValue(true);
  await advance(form);
  expect(ipc).toHaveBeenCalledWith("save_automation", {
    id: null,
    version: null,
    consent: false,
    review,
    plan: {
      ...schedule.plan,
      chatId: "thread",
      sources: ["file/Map"],
      timing: { ...schedule.plan.timing, zone: "Europe/Budapest" },
    },
  });
  expect(JSON.stringify(ipc.mock.calls)).not.toContain("Unsent private text");
  expect(useChatStore().draft).toBe("Unsent private text");
  expect(form.emitted("saved")).toEqual([["briefing"]]);
});

it("keeps one date and repeated local weekdays mutually exclusive and checks quiet hours", async () => {
  const form = mount(AutomationEditor, { props: { schedule } });
  await form.get(field("Repeat")).setValue("Once");
  expect(form.get(next).attributes("disabled")).toBeDefined();
  await form.get(field("Run date")).setValue("2030-01-01");
  await form.get(field("Repeat")).setValue("Weekly");
  expect(form.find(field("Run date")).exists()).toBe(false);
  expect(form.get(next).attributes("disabled")).toBeDefined();
  await form.get(field("Sunday")).trigger("click");
  await form.get(field("Tuesday")).trigger("click");
  await form.get('input[type="checkbox"]').setValue(true);
  await form.findAll('input[type="checkbox"]')[1].setValue(true);
  await form.findAll('input[type="time"]')[2].setValue("22:00");
  expect(form.get(next).attributes("disabled")).toBeDefined();
  await form.findAll('input[type="time"]')[2].setValue("06:00");
  expect(form.get(next).attributes("disabled")).toBeUndefined();
  expect(when({ ...newPlan().timing, zone: "UTC", weekdays: [2, 7] })).toBe(
    "Tue, Sun at 08:00 · UTC",
  );
  expect(stamp(0, "Missing/Old")).toBe("1970-01-01T00:00:00.000Z");
});

it("requires fresh per-schedule consent after each review, even for an existing unrestricted plan", async () => {
  const ipc = vi.fn(fixture);
  mockIPC(ipc);
  const existing: Schedule = { ...schedule, plan: { ...schedule.plan, mode: "unrestricted" } };
  const form = mount(AutomationEditor, { props: { schedule: existing } });
  await advance(form);
  await advance(form);
  expect(form.text()).toContain("OS permissions");
  expect(form.get(consent).element).toHaveProperty("checked", false);
  await advance(form);
  expect(ipc).not.toHaveBeenCalledWith("save_automation", expect.anything());
  await form.get(consent).setValue(true);
  await form.get(source).setValue(true);
  expect(form.get(consent).element).toHaveProperty("checked", false);
  await form.get(consent).setValue(true);
  await form.get('.re-dialog__footer button[type="button"]').trigger("click");
  await flushPromises();
  await advance(form);
  expect(form.get(next).attributes("disabled")).toBeDefined();
  await form.get(consent).setValue(true);
  await advance(form);
  expect(ipc).toHaveBeenCalledWith(
    "save_automation",
    expect.objectContaining({ consent: true, id: schedule.id, version: 5 }),
  );
  expect(existing.plan.sources).toEqual([]);
});

it("passes literal arguments to strict validation and leaves a rejected editor open", async () => {
  const ipc = vi.fn((cmd: string) => {
    if (cmd === "save_automation") throw "Check the exact rule.";
    return fixture(cmd);
  });
  mockIPC(ipc);
  const form = mount(AutomationEditor, { props: { schedule } });
  await advance(form);
  await form.get(field("Preapproved")).setValue(true);
  await advance(form);
  await form.get("button.add").trigger("click");
  const raw = '{"query":"park","query":"price"}';
  await form.get("textarea").setValue(raw);
  await advance(form);
  expect(ipc).toHaveBeenCalledWith(
    "save_automation",
    expect.objectContaining({
      plan: expect.objectContaining({
        mode: "preapproved",
        rules: [{ tool: "web_search", argumentsText: raw }],
      }),
    }),
  );
  expect(form.get('[role="alert"]').text()).toContain("exact rule");
  expect(form.emitted("saved")).toBeUndefined();
});

it("rejects changed destinations, resets scoped inputs on navigation and keeps draft bytes out of pinned selections", async () => {
  const existing = { ...schedule, plan: { ...schedule.plan, revision: 6 } };
  const form = mount(AutomationEditor, { props: { schedule: existing } });
  await advance(form);
  expect(form.get(next).attributes("disabled")).toBeDefined();
  await form.get(field("Automation destination")).setValue(useChatStore().models[0].key);
  await form.get(field("Source chat")).setValue("thread");
  await flushPromises();
  await form.get(field("Automation artifact")).setValue("map");
  await flushPromises();
  expect(form.get(field("Pinned version")).element).toHaveProperty("value", "B");
  await form.get(field("Pinned version")).setValue("A");
  expect(form.text()).not.toContain("secret");
  await form.get(field("Automation coding")).setValue("inspect");
  await form.get(field("Source chat")).setValue("No chat");
  await flushPromises();
  expect(form.find(field("Automation coding")).exists()).toBe(false);
  expect(form.find(field("Pinned version")).exists()).toBe(false);
});

it("reads durable history without replay and approves only the exact stored action", async () => {
  const ipc = vi.fn(fixture);
  mockIPC(ipc);
  const app = mount(AutomationsView);
  await flushPromises();
  await app.get(field("View Weekday briefing")).trigger("click");
  expect(app.text()).toContain("System scheduler unavailable");
  expect(app.text()).toContain("River\\u202ecrossings");
  expect(app.text()).toContain("1 missed");
  expect(app.find('[data-testid="automation-run"]').exists()).toBe(false);
  expect(ipc.mock.calls.map(([cmd]) => cmd)).toEqual(["list_automations", "list_chats"]);
  await app.get('[data-testid="approve-tool"]').trigger("click");
  await app.get('[data-testid="approve-tool"]').trigger("click");
  expect(ipc).toHaveBeenCalledWith("decide_tool", { id: "request", approve: true });
  expect(ipc.mock.calls.filter(([cmd]) => cmd === "decide_tool")).toHaveLength(1);
});

it("targets only the selected stop and requires an explicit confirmation to retry uncertain work", async () => {
  const ipc = vi.fn((cmd: string) =>
    cmd === "list_automations"
      ? { ...overview, runs: [run, { ...run, id: "old", status: "uncertain" }] }
      : fixture(cmd),
  );
  mockIPC(ipc);
  const app = mount(AutomationsView);
  await flushPromises();
  await app.get(field("View Weekday briefing")).trigger("click");
  await app.get('[data-testid="stop-occurrence"]').trigger("click");
  await flushPromises();
  expect(ipc).toHaveBeenCalledWith("automation_action", { id: "job", action: "stop" });
  expect(app.find('[data-testid="retry-occurrence"]').exists()).toBe(false);
  app.unmount();
  ipc.mockImplementation((cmd) =>
    cmd === "list_automations"
      ? { ...overview, runs: [{ ...run, status: "uncertain", actions: [] }] }
      : fixture(cmd),
  );
  const history = mount(AutomationsView);
  await flushPromises();
  await history.get(field("View Weekday briefing")).trigger("click");
  await history.get('[data-testid="retry-occurrence"]').trigger("click");
  expect(useConfirm().message.value).toContain("charges");
  useConfirm().settle(false);
  await flushPromises();
  expect(ipc).not.toHaveBeenCalledWith("automation_action", { id: "job", action: "retry" });
});

it("appends external history without changing the draft and drops a late snapshot after navigation", async () => {
  const chat = useChatStore();
  const current = { id: "thread", turns: [] } as unknown as Chat;
  chat.current = current;
  const workerReply = { ...current, turns: [{ runId: "worker", status: "completed" }] };
  let release: (value: unknown) => void = () => {};
  mockIPC((cmd) => (cmd === "load_chat" ? workerReply : fixture(cmd)));
  await chat.refreshWorker();
  expect(chat.current?.turns[0].runId).toBe("worker");
  expect(chat.draft).toBe("Unsent private text");
  mockIPC((cmd) =>
    cmd === "load_chat" ? new Promise((resolve) => (release = resolve)) : fixture(cmd),
  );
  const reading = chat.refreshWorker();
  await flushPromises();
  chat.current = { ...current, id: "other" };
  release(workerReply);
  await reading;
  expect(chat.current?.id).toBe("other");
  expect(chat.draft).toBe("Unsent private text");
});

it("keeps the exact saved artifact revision pinned and blocks silent loss of a source", async () => {
  const attachment = {
    ...review.history[0],
    kind: "delegatedArtifact",
    id: "artifact/A",
    label: "Map · v1",
    content: "Saved route",
  };
  const ipc = vi.fn((cmd: string) =>
    cmd === "inspect_automation" ? { ...review, history: [attachment] } : fixture(cmd),
  );
  mockIPC(ipc);
  const existing = {
    ...schedule,
    plan: {
      ...schedule.plan,
      chatId: "thread",
      artifact: { artifactId: "map", revisionId: "A" },
      sources: ["file/missing", "artifact/A"],
    },
  };
  const form = mount(AutomationEditor, { props: { schedule: existing } });
  await advance(form);
  await advance(form);
  expect(form.get(field("Include Map · v1")).element).toHaveProperty("checked", true);
  expect(form.get(field("Include Map · v1")).attributes("disabled")).toBeDefined();
  expect(form.get(next).attributes("disabled")).toBeDefined();
  await form.get("fieldset button").trigger("click");
  await advance(form);
  expect(ipc).toHaveBeenCalledWith(
    "save_automation",
    expect.objectContaining({
      plan: expect.objectContaining({
        artifact: { artifactId: "map", revisionId: "A" },
        sources: ["artifact/A"],
      }),
    }),
  );
  expect(JSON.stringify(ipc.mock.calls)).not.toContain("secret");
});

it("never silently removes a spending cap for an agent or carries privileged tools to it", async () => {
  const ipc = vi.fn(fixture);
  mockIPC(ipc);
  const existing: Schedule = {
    ...schedule,
    plan: {
      ...schedule.plan,
      mode: "unrestricted",
      chatId: "thread",
      tools: {
        ...schedule.plan.tools,
        delegate: true,
        limits: { ...schedule.plan.tools.limits, spendUsd: 2.5 },
        coding: { checkout: "local", mode: "execute", alternate: null, agent: null },
      },
    },
  };
  const form = mount(AutomationEditor, { props: { schedule: existing } });
  await advance(form);
  await form.get(field("Automation destination")).setValue("custom");
  expect(form.get(next).attributes("disabled")).toBeDefined();
  expect(form.text()).toContain("spending cap");
  await form.get('[data-testid="limit-spendUsd"]').setValue("");
  await advance(form);
  expect(ipc).toHaveBeenCalledWith("inspect_automation", {
    plan: expect.objectContaining({
      mode: "readOnly",
      agent: "custom",
      accountId: "",
      revision: 0,
      model: "custom",
      tools: schedule.plan.tools,
    }),
  });
});

it("confirms unsaved edits before closing the dialog or returning to the schedule list", async () => {
  const app = mount(AutomationsView);
  await flushPromises();
  await app.get(field("New automation")).trigger("click");
  await app.get(field("Automation name")).setValue("New run");
  await app.get("dialog").trigger("cancel");
  expect(useConfirm().open.value).toBe(true);
  useConfirm().settle(false);
  await flushPromises();
  expect(app.get(field("Automation name")).element).toHaveProperty("value", "New run");
  await app.get('.re-dialog__footer button[type="button"]').trigger("click");
  useConfirm().settle(true);
  await flushPromises();
  expect(app.find("form").exists()).toBe(false);
  expect(app.emitted("close")).toBeUndefined();
});

it("renders the durable reply as sanitized Markdown without loading generated resources", async () => {
  const output = "**Ready** ![map](https://example.test/track.png) <script>unsafe()</script>";
  mockIPC((cmd) =>
    cmd === "list_automations"
      ? { ...overview, runs: [{ ...run, status: "completed", actions: [], output }] }
      : fixture(cmd),
  );
  const app = mount(AutomationsView);
  await flushPromises();
  await app.get(field("View Weekday briefing")).trigger("click");
  const body = app.get(field("Run output"));
  expect(body.get("strong").text()).toBe("Ready");
  expect(body.find("img,script").exists()).toBe(false);
  expect(app.find('[data-testid="retry-occurrence"]').exists()).toBe(false);
  await app.get('[data-testid="open-result"]').trigger("click");
  expect(app.emitted("open")).toEqual([["result", "job"]]);
});

it("allows exact inspection rules and reserves commands, tests and commits for individual review", async () => {
  const names = ["read_file", "run_command", "run_tests", "git_commit"];
  const definitions = names.map((name) => ({ name, schema: {}, description: "Fixture" }));
  mockIPC((cmd) =>
    cmd === "inspect_automation"
      ? { ...review, tools: { ...review.tools, definitions } }
      : fixture(cmd),
  );
  const existing: Schedule = {
    ...schedule,
    plan: {
      ...schedule.plan,
      mode: "preapproved",
      chatId: "thread",
      tools: {
        ...schedule.plan.tools,
        coding: { checkout: "local", mode: "execute", alternate: null, agent: null },
      },
    },
  };
  const form = mount(AutomationEditor, { props: { schedule: existing } });
  await advance(form);
  await advance(form);
  expect(form.text()).toContain("individual review");
  await form.get("button.add").trigger("click");
  expect(form.findAll("select option").map((option) => option.text())).toEqual(["read_file"]);
});
