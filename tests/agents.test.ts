import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils";
import { createPinia } from "pinia";
import { afterEach, expect, it, vi } from "vitest";
import AgentPanel from "../src/components/agents/AgentPanel.vue";
import { useAgents, type Inspection, type Report } from "../src/stores/agents";

enableAutoUnmount(afterEach);
afterEach(clearMocks);

const inspection: Inspection = {
  path: "/tmp/checkout",
  plan: {
    id: "codex",
    label: "Codex",
    identity: "Unknown",
    version: "Unknown",
    fingerprint: "abc",
    program: "/tools/codex",
    args: ["two words"],
    method: "Manual terminal",
  },
  settings: [".codex", "Git hooks"],
  snapshot: "stamp",
};

const capabilities: Report = {
  inspected: {
    ...inspection,
    plan: { ...inspection.plan, identity: "ChatGPT CLI login", version: "0.173.0" },
  },
  cancellation: true,
  headless: true,
  resume: true,
  structured: true,
  restricted: false,
  limitation: "Use a model with approved native tools.",
};
const panel = () =>
  mount(AgentPanel, { props: { chat: "chat" }, global: { plugins: [createPinia()] } });

it("checks a trusted executable before launch, separately reviews the terminal and never replays it", async () => {
  const ipc = vi.fn((cmd: string) => {
    if (cmd === "inspect_agent") return inspection;
    if (cmd === "probe_agent") return capabilities;
    if (cmd === "start_terminal") return;
    throw new Error("Unexpected command");
  });
  mockIPC(ipc);
  const wrapper = panel();
  expect(ipc).not.toHaveBeenCalled();
  await wrapper.get("select").setValue("codex");
  await flushPromises();
  expect(wrapper.text()).toContain("/tools/codex");
  expect(wrapper.get('[data-testid="agent-probe"]').attributes("disabled")).toBeDefined();
  expect(ipc).toHaveBeenCalledTimes(1);
  await wrapper.get('[data-testid="agent-trust"]').setValue(true);
  await wrapper.get('[data-testid="agent-probe"]').trigger("click");
  await flushPromises();
  expect(wrapper.text()).toContain("ChatGPT CLI login");
  expect(wrapper.text()).toContain("Blocked");
  expect(wrapper.text()).toContain("CLI only");
  expect(wrapper.text()).toContain("Git hooks");
  expect(wrapper.get('[data-testid="terminal-start"]').attributes("disabled")).toBeDefined();
  expect(ipc).toHaveBeenCalledTimes(2);
  await wrapper.get('[data-testid="terminal-consent"]').setValue(true);
  await wrapper.get('[data-testid="terminal-start"]').trigger("click");
  await flushPromises();
  expect(ipc).toHaveBeenLastCalledWith(
    "start_terminal",
    expect.objectContaining({
      chat: "chat",
      inspection,
      consent: true,
    }),
  );
  wrapper.unmount();
  panel();
  await flushPromises();
  expect(ipc).toHaveBeenCalledTimes(3);
});

it("discards a late executable preview after changing chats", async () => {
  let respond!: (value: Inspection) => void;
  mockIPC(
    () =>
      new Promise<Inspection>((resolve) => {
        respond = resolve;
      }),
  );
  const wrapper = panel();
  await wrapper.get("select").setValue("custom");
  await flushPromises();
  const late = respond;
  await wrapper.setProps({ chat: "next" });
  late(inspection);
  await flushPromises();
  expect(wrapper.find('[data-testid="agent-trust"]').exists()).toBe(false);
  expect(wrapper.text()).not.toContain("/tools/codex");
});

it("stops a queued terminal without sending input or starting another session", async () => {
  let done!: () => void;
  const ipc = vi.fn((cmd: string) => {
    if (cmd === "start_terminal")
      return new Promise<void>((resolve) => {
        done = resolve;
      });
    if (cmd === "stop_terminal") done();
  });
  mockIPC(ipc);
  const agents = useAgents(createPinia());
  const pending = agents.launch("chat", inspection, true);
  await flushPromises();
  await agents.launch("chat", inspection, true);
  expect(agents.sessions.chat.status).toBe("starting");
  await agents.stop("chat");
  await pending;
  expect(agents.sessions.chat).toBeUndefined();
  expect(ipc.mock.calls.map(([cmd]) => cmd)).toEqual(["start_terminal", "stop_terminal"]);
});
