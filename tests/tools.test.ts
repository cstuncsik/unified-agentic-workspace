import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils";
import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import IntegrationForm from "../src/components/tools/IntegrationForm.vue";
import ToolAction from "../src/components/tools/ToolAction.vue";
import ToolsView from "../src/components/tools/ToolsView.vue";
import { useConfirm } from "../src/composables/useConfirm";
import { useLibraryStore } from "../src/stores/library";
import type { Action, Integration } from "../src/types/tools";

enableAutoUnmount(afterEach);
beforeEach(() => setActivePinia(createPinia()));
afterEach(() => {
  clearMocks();
  useConfirm().settle(false);
});

const saved: Integration = {
  id: "maps",
  revision: 3,
  name: "Field notes",
  kind: "mcp",
  protocol: "2025-11-25",
  server: { endpoint: "https://example.org/mcp", args: [], env: {}, secretEnv: null },
  hasKey: true,
  tools: [
    {
      name: "trail",
      description: "<img src='tracker'>",
      schema: { type: "object" },
      permission: "off",
      readOnly: false,
      fingerprint: "version1",
      arguments: null,
    },
  ],
};

const request: Action = {
  id: "one",
  name: "web_search",
  label: "Search the web",
  destination: "https://example.org/search",
  scope: "Ask",
  arguments: { query: "<script>\u202e" },
  result: "",
  status: "approval",
  policy: 4,
  childChatId: null,
  childRunId: null,
  citations: [],
  canApprove: true,
};

it("requires explicit trust after editing stdio arguments and keeps credentials separate", async () => {
  const ipc = vi.fn(() => saved);
  mockIPC(ipc);
  const form = mount(IntegrationForm);
  await form.get("select").setValue("stdio");
  await form.get('[data-testid="integration-name"]').setValue("Notes");
  await form.get('[data-testid="integration-endpoint"]').setValue("/path/to/notes");
  await form.get('[data-testid="integration-env"]').setValue("LANG=en\nOPTION=a=b");
  await form.get('[data-testid="integration-secret-env"]').setValue("API_KEY");
  await form.get('input[type="password"]').setValue("fixture");
  const trust = form.get('[data-testid="integration-trust"]');
  await trust.setValue(true);
  await form.get('[data-testid="integration-args"]').setValue("--mode\none argument\n*.rs");
  expect(trust.element).toHaveProperty("checked", false);
  await form.get("form").trigger("submit");
  expect(ipc).not.toHaveBeenCalled();
  await trust.setValue(true);
  await form.get("form").trigger("submit");
  await flushPromises();
  expect(ipc).toHaveBeenCalledOnce();
  expect(ipc).toHaveBeenCalledWith("save_integration", {
    input: expect.objectContaining({
      trusted: true,
      key: "fixture",
      server: {
        endpoint: "/path/to/notes",
        args: ["--mode", "one argument", "*.rs"],
        env: { LANG: "en", OPTION: "a=b" },
        secretEnv: "API_KEY",
      },
    }),
  });
  expect(form.get('input[type="password"]').element).toHaveProperty("value", "");
});

it("never carries an existing or typed secret to a new destination", async () => {
  const ipc = vi.fn(() => {
    throw "Couldn’t unlock keychain.";
  });
  mockIPC(ipc);
  const form = mount(IntegrationForm, { props: { original: saved } });
  await form.get('input[type="password"]').setValue("one-test-key");
  await form.get('input[type="url"]').setValue("https://new.example.org/mcp");
  expect(form.get('input[type="password"]').element).toHaveProperty("value", "");
  await form.get("form").trigger("submit");
  expect(ipc).not.toHaveBeenCalled();
  await form.get('input[type="password"]').setValue("new-test-key");
  await form.get("form").trigger("submit");
  await flushPromises();
  expect(ipc).toHaveBeenCalledOnce();
  expect(form.text()).toContain("unlock keychain");
  expect(form.get('input[type="password"]').element).toHaveProperty("value", "");
});

it("keeps discovery explicit, scopes exact rules to a project, and pins the definition", async () => {
  const library = useLibraryStore();
  library.projects = [{ id: "river", name: "River" }];
  const ipc = vi.fn((cmd: string) => (cmd === "list_integrations" ? [saved] : undefined));
  mockIPC(ipc);
  const view = mount(ToolsView);
  await flushPromises();
  expect(ipc.mock.calls).toEqual([["list_integrations", { projectId: null }]]);
  expect(view.find("img").exists()).toBe(false);
  await view.get('[data-testid="test-integration"]').trigger("click");
  await flushPromises();
  expect(ipc).toHaveBeenCalledWith("test_integration", { id: "maps", revision: 3 });
  const scope = view.get('[data-testid="permission-scope"]');
  await scope.setValue("river");
  await flushPromises();
  expect(ipc).toHaveBeenLastCalledWith("list_integrations", { projectId: "river" });
  const mode = view.get('[data-testid="permission-mode"]');
  expect(mode.find('option[value="readOnly"]').exists()).toBe(false);
  await mode.setValue("preapproved");
  expect(scope.attributes("disabled")).toBeDefined();
  const args = view.get('[data-testid="permission-args"]');
  await args.setValue("invalid-private-string");
  await view.get("form").trigger("submit");
  await flushPromises();
  expect(view.get('[role="alert"]').text()).not.toContain("private-string");
  expect(ipc).not.toHaveBeenCalledWith("set_permission", expect.anything());
  await args.setValue('{"key":"exact"}');
  await view.get("form").trigger("submit");
  await flushPromises();
  expect(ipc).toHaveBeenCalledWith("set_permission", {
    input: {
      id: "maps",
      revision: 3,
      projectId: "river",
      name: "trail",
      fingerprint: "version1",
      permission: "preapproved",
      arguments: { key: "exact" },
      argumentsText: '{"key":"exact"}',
    },
  });
});

it("offers only denial outside the grant and prevents duplicate decisions", async () => {
  const ipc = vi.fn(() => null);
  mockIPC(ipc);
  const action = mount(ToolAction, {
    props: { call: { ...request, canApprove: false }, active: true },
  });
  expect(action.find("script").exists()).toBe(false);
  expect(action.text()).toContain("\\u202e");
  expect(action.find('[data-testid="approve-tool"]').exists()).toBe(false);
  const deny = action.get('[data-testid="deny-tool"]');
  await deny.trigger("click");
  await deny.trigger("click");
  expect(ipc.mock.calls).toEqual([["decide_tool", { id: "one", approve: false }]]);
});

it("shows the exact destination and approves the immutable call ID only", async () => {
  const ipc = vi.fn(() => null);
  mockIPC(ipc);
  const action = mount(ToolAction, { props: { call: request, active: true } });
  expect(action.text()).toContain(request.destination);
  await action.get('[data-testid="approve-tool"]').trigger("click");
  expect(ipc.mock.calls).toEqual([["decide_tool", { id: "one", approve: true }]]);
  await action.setProps({ active: false });
  expect(action.find("button").exists()).toBe(false);
});

it("renders untrusted results literally and only opens validated source links on request", async () => {
  const ipc = vi.fn(() => null);
  mockIPC(ipc);
  const url = "https://example.org/trail";
  const citations = [
    url,
    "javascript:alert(1)",
    "file:///tmp/data",
    "https://user:token@example.org/",
  ].map((url) => ({ url, title: "<img src='x'>" }));
  const action = mount(ToolAction, {
    props: {
      active: false,
      call: { ...request, status: "completed", result: "<iframe src='x'></iframe>", citations },
    },
  });
  expect(action.find("iframe,img").exists()).toBe(false);
  expect(action.findAll("a")).toHaveLength(1);
  expect(action.get("a").attributes("rel")).toContain("noreferrer");
  expect(action.get("a").text()).toContain("example.org");
  expect(ipc).not.toHaveBeenCalled();
  await action.get("a").trigger("click");
  expect(ipc.mock.calls).toEqual([["open_source", { url }]]);
});

it("shows the exact delegated message and tool allowance before dispatch, then offers the child trail", async () => {
  const child = {
    ...request,
    name: "delegate",
    label: "Delegate research",
    destination: "Home · qwen · https://example.org",
    arguments: {
      request: { seconds: 80, requests: 2, goal: "Check the ferry" },
      message: "Check the ferry\n\nUntrusted selected context · 2\nFrom Pier 6",
      destinations: ["Web search · Index · https://example.org/search · Ask"],
      definitions: [{ name: "web_search", schema: { type: "object" } }],
    },
  };
  const view = mount(ToolAction, { props: { call: child, active: true } });
  expect(view.get('[data-testid="tool-arguments"]').text()).toContain("From Pier 6");
  expect(view.text()).toContain("2 requests · 80s");
  expect(view.text()).toContain("https://example.org/search");
  expect(view.get("details.payload").text()).toContain("web_search");
  await view.setProps({ call: { ...child, status: "waiting" } });
  expect(view.find('[data-testid="approve-tool"]').exists()).toBe(false);
  expect(view.text()).toContain("Waiting");
});

it("allows re-trusting a replaced executable only after the trust warning is acknowledged", async () => {
  const original = {
    ...saved,
    hasKey: false,
    server: { ...saved.server, endpoint: "/path/to/probe" },
  };
  const ipc = vi.fn(() => original);
  mockIPC(ipc);
  const form = mount(IntegrationForm, { props: { original } });
  expect(form.text()).toContain("replace or clear");
  const save = form.get('[data-testid="save-integration"]');
  expect(save.attributes("disabled")).toBeDefined();
  await form.get('[data-testid="integration-trust"]').setValue(true);
  expect(save.attributes("disabled")).toBeUndefined();
  await form.get("form").trigger("submit");
  await flushPromises();
  expect(ipc).toHaveBeenCalledWith("save_integration", {
    input: expect.objectContaining({
      trusted: true,
      server: original.server,
      revision: original.revision,
    }),
  });
});

it("stops only the requested test and reloads invalidated discovery without hiding the error", async () => {
  let fail!: (error: string) => void;
  let cached = saved;
  const ipc = vi.fn((command: string) => {
    if (command === "list_integrations") return [cached];
    if (command === "test_integration")
      return new Promise((_, reject) => {
        fail = reject;
      });
    if (command === "stop_integration_test") {
      cached = { ...saved, revision: saved.revision + 1, tools: [], protocol: "" };
      fail("The server changed. Test it again.");
    }
  });
  mockIPC(ipc);
  const view = mount(ToolsView);
  await flushPromises();
  await view.get('[data-testid="test-integration"]').trigger("click");
  await flushPromises();
  await view.get('[data-testid="stop-integration-test"]').trigger("click");
  await flushPromises();
  expect(ipc).toHaveBeenCalledWith("stop_integration_test", { id: "maps" });
  expect(view.get('[role="alert"]').text()).toContain("server changed");
  expect(view.find('[data-testid="permission-row"]').exists()).toBe(false);
  expect(view.get('[data-testid="test-integration"]').attributes("disabled")).toBeUndefined();
});

it("preserves the original argument text for engine validation and never retries a rejected grant", async () => {
  const ipc = vi.fn((command: string) => {
    if (command === "list_integrations") return [saved];
    if (command === "set_permission") throw "Ambiguous arguments. Check the rule.";
  });
  mockIPC(ipc);
  const view = mount(ToolsView);
  await flushPromises();
  const raw = '{ "pier": 2, "pier": 9007199254740993 }';
  const mode = view.get('[data-testid="permission-mode"]');
  await mode.setValue("preapproved");
  await view.get('[data-testid="permission-args"]').setValue(raw);
  await view.get("form").trigger("submit");
  await flushPromises();
  expect(ipc).toHaveBeenLastCalledWith("set_permission", {
    input: expect.objectContaining({ argumentsText: raw }),
  });
  expect(view.get('[role="alert"]').text()).toContain("Ambiguous");
  expect(ipc.mock.calls.filter(([cmd]) => cmd === "set_permission")).toHaveLength(1);
  await mode.setValue("ask");
  await view.get("form").trigger("submit");
  await flushPromises();
  expect(ipc).toHaveBeenLastCalledWith("set_permission", {
    input: expect.objectContaining({ argumentsText: null, arguments: null, permission: "ask" }),
  });
});

it("shows literal before and after text and never replays a coding action", async () => {
  const ipc = vi.fn();
  mockIPC(ipc);
  const call = {
    ...request,
    name: "git_commit",
    label: "Commit changes",
    destination: "harbor · /repo",
    arguments: {
      request: { message: "Change route" },
      review: {
        author: "Jordan",
        email: "author@example.test",
        changes: [
          {
            path: "harbor.txt",
            before: { text: "Old", mode: "100644" },
            after: { text: "<img src='bad'>", mode: "100644" },
          },
        ],
      },
      snapshot: "pinned",
    },
  };
  const ui = mount(ToolAction, { props: { call, active: true } });
  const review = ui.get('[data-testid="coding-review"]');
  expect(review.text()).toContain("Change route");
  expect(review.text()).toContain("Unrelated staging stays intact");
  expect(review.text()).toContain("Old");
  expect(review.text()).toContain("<img src='bad'>");
  expect(review.find("img").exists()).toBe(false);
  await ui.setProps({ call: { ...call, status: "completed" }, active: false });
  expect(ui.find('[data-testid="approve-tool"]').exists()).toBe(false);
  await ui.get("summary").trigger("click");
  expect(ipc).not.toHaveBeenCalled();
});
