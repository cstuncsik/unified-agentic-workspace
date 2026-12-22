import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { flushPromises, mount } from "@vue/test-utils";
import { createPinia } from "pinia";
import { afterEach, expect, it, vi } from "vitest";
import SdkRunView from "../src/components/SdkRunView.vue";
import { useAgentSessionsStore } from "../src/stores/agentSessions";
import type { AgentSession } from "../src/types/agentSession";

const session: AgentSession = {
  id: "run",
  workspace_id: "workspace",
  coding_workspace_id: "worktree",
  adapter_id: "adapter",
  command: "fixture",
  status: "exited",
  exit_code: 0,
  transcript_path: "",
  account_id: null,
  model_id: null,
  kind: "sdk",
  mode: "edit",
  created_at: "",
  updated_at: "",
};

afterEach(clearMocks);

it("only reads the transcript when replaying a completed edit session", async () => {
  const ipc = vi.fn(() => [JSON.stringify({ type: "result", summary: "Edited a file" })]);
  mockIPC(ipc);
  const view = mount(SdkRunView, { props: { session }, global: { plugins: [createPinia()] } });
  await flushPromises();

  expect(view.text()).toContain("Edited a file");
  expect(ipc.mock.calls).toEqual([["get_agent_sdk_transcript", { id: session.id }]]);
  view.unmount();
});

it("renders live completion without requesting a diff, review or check", async () => {
  const ipc = vi.fn();
  mockIPC(ipc);
  const pinia = createPinia();
  const agents = useAgentSessionsStore(pinia);
  agents.sdkEvents[session.id] = [{ type: "assistant", text: "Editing" }];
  const view = mount(SdkRunView, {
    props: { session: { ...session, status: "running" } },
    global: { plugins: [pinia] },
  });
  agents.sdkEvents[session.id].push({ type: "result", summary: "Finished" });
  await view.setProps({ session });
  await flushPromises();

  expect(view.text()).toContain("Finished");
  expect(ipc).not.toHaveBeenCalled();
  view.unmount();
});
