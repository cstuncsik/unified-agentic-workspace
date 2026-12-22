import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { flushPromises, mount } from "@vue/test-utils";
import { createPinia } from "pinia";
import { afterEach, expect, it, vi } from "vitest";
import CodingView from "../src/components/CodingView.vue";
import { useCodingWorkspacesStore } from "../src/stores/codingWorkspaces";

afterEach(clearMocks);

it("loads worktree changes on demand and shows untracked files alongside the patch", async () => {
  const pinia = createPinia();
  useCodingWorkspacesStore(pinia).list = [
    {
      id: "worktree",
      workspace_id: "workspace",
      project_id: "project",
      repository_source_id: "repo",
      session_id: null,
      repo_path: "repo",
      worktree_path: "tree",
      branch_name: "feature",
      base_branch: "main",
      status: "active",
      created_at: "",
      updated_at: "",
    },
  ];
  const ipc = vi.fn(() => ({
    changed_files: ["README.md", "untracked.md"],
    diff_stat: "1 file changed",
    diff_text: "+New line",
    is_clean: false,
    error: null,
  }));
  mockIPC(ipc);
  const view = mount(CodingView, { global: { plugins: [pinia] } });
  await flushPromises();
  expect(ipc).not.toHaveBeenCalled();

  const row = view.get('[data-testid="coding-row"]');
  const toggle = row.get("button");
  expect(toggle.text()).toBe("View diff");
  await toggle.trigger("click");
  await flushPromises();
  expect(row.text()).toContain("untracked.md");
  expect(row.text()).toContain("+New line");
  await toggle.trigger("click");
  expect(row.text()).not.toContain("+New line");
  expect(ipc.mock.calls).toEqual([["get_coding_workspace_diff", { id: "worktree" }]]);
  view.unmount();
});
