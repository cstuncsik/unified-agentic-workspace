import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { flushPromises, mount } from "@vue/test-utils";
import { createPinia } from "pinia";
import { afterEach, expect, it, vi } from "vitest";
import ArtifactsView from "../src/components/ArtifactsView.vue";
import { useConfirm } from "../src/composables/useConfirm";
import { useArtifactsStore } from "../src/stores/artifacts";
import { useWorkspacesStore } from "../src/stores/workspaces";

function openEditor() {
  const pinia = createPinia();
  useWorkspacesStore(pinia).currentId = "workspace";
  useArtifactsStore(pinia).list = ["First", "Second"].map((title) => ({
    id: title,
    title,
    content: title,
    workspace_id: "workspace",
    project_id: null,
    created_at: "",
    updated_at: "",
  }));
  return mount(ArtifactsView, { global: { plugins: [pinia] } });
}

afterEach(clearMocks);

it("previews Markdown and escapes raw HTML without fetching or dispatching tasks", async () => {
  const ipc = vi.fn();
  mockIPC(ipc);
  const editor = openEditor();
  await editor.get('[data-testid="artifact-row"]').trigger("click");
  const markdown = [
    "<script>alert(2)</script>",
    "# Notes",
    "[link](javascript:alert(1))",
    "[source](https://example.org/)",
  ].join("\n\n");
  await editor.get("textarea").setValue(markdown);
  await editor.get('input[value="preview"]').setValue();
  const preview = editor.get('[data-testid="artifact-preview"]');
  expect(preview.get("h1").text()).toBe("Notes");
  expect(preview.get('a[href="https://example.org/"]').attributes("rel")).toContain("noopener");
  expect(preview.find('script, a[href^="javascript:"]').exists()).toBe(false);
  expect(ipc).not.toHaveBeenCalled();
  editor.unmount();
});

it("keeps an unsaved document until discard is confirmed", async () => {
  const editor = openEditor();
  const [first, second] = editor.findAll('[data-testid="artifact-row"]');
  const dialog = useConfirm();
  await first.trigger("click");
  const source = editor.get("textarea");
  await source.setValue("Unsaved edits");
  await second.trigger("click");
  expect(dialog.open.value).toBe(true);
  dialog.settle(false);
  await flushPromises();
  expect(source.element.value).toBe("Unsaved edits");

  await second.trigger("click");
  dialog.settle(true);
  await flushPromises();
  expect(source.element.value).toBe("Second");
  expect(editor.find('[data-testid="artifact-dirty"]').exists()).toBe(false);
  editor.unmount();
});
