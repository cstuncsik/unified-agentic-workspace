import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils";
import { createPinia } from "pinia";
import { afterEach, expect, it, vi } from "vitest";
import ArtifactsView from "../src/components/ArtifactsView.vue";
import { useConfirm } from "../src/composables/useConfirm";
import { useArtifactsStore } from "../src/stores/artifacts";
import { useChatStore } from "../src/stores/chat";
import { artifactEditor } from "../src/stores/artifactEditor";
import { renderMarkdown } from "../src/utils/markdown";
import type { Artifact, Revision } from "../src/types/artifact";
import type { Chat, Turn } from "../src/types/chat";

function revision(number: number, source: string): Revision {
  return {
    id: "r" + number,
    number,
    format: "markdown",
    kind: "user",
    source,
    createdAt: "2026-12-24T00:00:00Z",
    base: number > 1 ? "r" + (number - 1) : null,
    runId: null,
    originLocal: false,
    destination: null,
    conflict: false,
  };
}

function documentAt(chatId = "chat"): Artifact {
  return {
    id: "guide",
    title: "Harbor",
    chatId,
    format: "markdown",
    selected: "r1",
    revisions: [revision(1, "Initial")],
    dirty: false,
    links: [],
    draft: null,
    draftBase: null,
    draftVersion: 0,
  };
}

function conversation(id = "chat"): Chat {
  return {
    id,
    draft: { text: "", selection: "", review: false },
    turns: [],
    usage: {
      input: null,
      output: null,
      estimated: false,
      inputEstimated: false,
      outputEstimated: false,
      cost: null,
      priceDate: null,
    },
  };
}

function panel() {
  const pinia = createPinia();
  const chat = useChatStore(pinia);
  chat.current = conversation();
  const artifacts = useArtifactsStore(pinia);
  const app = mount(ArtifactsView, { global: { plugins: [pinia] } });
  const action = (name: string) => app.get('[aria-label="' + name + '"]').trigger("click");
  const source = () => app.get("textarea");
  return { chat, artifacts, app, action, source };
}

enableAutoUnmount(afterEach);
afterEach(() => {
  clearMocks();
  vi.unstubAllGlobals();
});

it("escapes raw Markdown HTML without fetching or dispatching tasks", () => {
  const ipc = vi.fn();
  mockIPC(ipc);
  const html = renderMarkdown(
    [
      "<script>alert(2)</script>",
      "# Notes",
      "[link](javascript:alert(1))",
      "[source](https://example.org/)",
    ].join("\n\n"),
  );
  const preview = document.createElement("div");
  preview.innerHTML = html;
  expect(preview.querySelector("h1")?.textContent).toBe("Notes");
  expect(preview.querySelector('a[href="https://example.org/"]')?.getAttribute("rel")).toContain(
    "noopener",
  );
  expect(preview.querySelector('script, a[href^="javascript:"]')).toBeNull();
  expect(ipc).not.toHaveBeenCalled();
});

it("creates from the exact completed variant without round-tripping the response body", async () => {
  const doc = documentAt();
  const ipc = vi.fn((cmd: string) => (cmd === "create_document" ? doc : [doc]));
  mockIPC(ipc);
  const { app, artifacts, source } = panel();
  artifacts.start({
    runId: "variant-2",
    prompt: "Harbor",
    text: "```jsx\nconst privateSource = 3;\n```",
  } as Turn);
  await flushPromises();
  expect(app.get("select").element.value).toBe("react");
  await app.get("form").trigger("submit");
  await flushPromises();
  expect(ipc).toHaveBeenCalledWith("create_document", {
    chatId: "chat",
    title: "Harbor",
    format: "react",
    runId: "variant-2",
  });
  expect(source().element.value).toBe("Initial");
});

it("retains unsaved edits through close, requires confirmation to discard, and keeps chat drafts separate", async () => {
  const doc = documentAt();
  mockIPC((cmd, args) => {
    if (cmd === "load_document") return { ...doc };
    if (cmd === "save_document_draft") {
      const edit = args as { source: string | null; draftVersion: number };
      expect(edit.draftVersion).toBe(doc.draftVersion);
      doc.draft = edit.source;
      doc.draftBase = edit.source === null ? null : "r1";
      return ++doc.draftVersion;
    }
    return [doc];
  });
  const { chat, artifacts, app, action, source } = panel();
  await artifacts.select(doc.id);
  await source().setValue("Unsaved edits");
  await flushPromises();
  expect(app.get('[data-testid="artifact-dirty"]').text()).toBe("Draft saved");
  expect(chat.draft).toBe("");
  artifacts.close();
  await flushPromises();
  expect(doc.draft).toBe("Unsaved edits");
  await artifacts.select(doc.id);
  expect(source().element.value).toBe("Unsaved edits");

  const dialog = useConfirm();
  await action("Discard artifact draft");
  expect(dialog.open.value).toBe(true);
  dialog.settle(false);
  await flushPromises();
  expect(source().element.value).toBe("Unsaved edits");

  await action("Discard artifact draft");
  dialog.settle(true);
  await flushPromises();
  expect(doc.draft).toBeNull();
  expect(source().element.value).toBe("Initial");
  expect(app.find('[data-testid="artifact-dirty"]').exists()).toBe(false);
});

it("keeps both sides of a model conflict, compares literal source and exports only the restored version", async () => {
  const doc = documentAt();
  doc.draft = "My local edits";
  doc.draftBase = "r1";
  doc.draftVersion = 1;
  doc.revisions.push({
    ...revision(2, "<script>untrusted</script>"),
    kind: "model",
    runId: "turn",
    conflict: true,
  });
  const ipc = vi.fn((cmd: string) => {
    if (cmd === "list_documents") return [doc];
    if (cmd === "restore_document")
      return {
        ...doc,
        selected: "r3",
        revisions: [...doc.revisions, { ...revision(3, doc.revisions[1].source), kind: "restore" }],
      };
    if (cmd === "export_document") return true;
    return doc;
  });
  mockIPC(ipc);
  const { chat, artifacts, app, action, source } = panel();
  await artifacts.select(doc.id);
  expect(app.get('[aria-label="Export version"]').attributes("disabled")).toBeDefined();
  await action("Ask model to revise");
  expect(chat.artifact).toEqual({
    artifactId: "guide",
    revisionId: "r1",
    number: 1,
    title: "Harbor",
  });
  await action("Compare proposal");
  const comparison = app.get('[data-testid="artifact-comparison"]');
  expect(comparison.text()).toContain("My local edits");
  expect(comparison.text()).toContain(doc.revisions[1].source);
  expect(comparison.find("script").exists()).toBe(false);
  await action("Restore version");
  await flushPromises();
  expect(ipc).toHaveBeenCalledWith("restore_document", {
    chatId: "chat",
    id: "guide",
    selected: "r1",
    revisionId: "r2",
    draftVersion: 1,
  });
  expect(source().element.readOnly).toBe(true);
  expect(source().element.value).toBe(doc.revisions[1].source);
  await action("Export version");
  expect(ipc).toHaveBeenCalledWith("export_document", {
    chatId: "chat",
    id: "guide",
    revisionId: "r3",
  });
  await action("Back to editor");
  expect(source().element.value).toBe("My local edits");
});

it("coalesces fast typing, keeps draft order and commits the latest text just once", async () => {
  const doc = documentAt();
  let release!: (version: number) => void;
  const first = new Promise<number>((resolve) => (release = resolve));
  const ipc = vi.fn((cmd: string, args: unknown) => {
    if (cmd === "save_document_draft")
      return (args as { draftVersion: number }).draftVersion === 0 ? first : 2;
    return { ...doc, selected: "r2", revisions: [...doc.revisions, revision(2, "abc")] };
  });
  mockIPC(ipc);
  const buffer = artifactEditor(doc, vi.fn());
  buffer.edit("a");
  buffer.edit("ab");
  buffer.edit("abc");
  const saving = buffer.commit();
  expect(ipc).toHaveBeenCalledTimes(1);
  release(1);
  await saving;
  expect(ipc.mock.calls).toEqual([
    [
      "save_document_draft",
      { chatId: "chat", id: "guide", base: "r1", source: "a", draftVersion: 0 },
    ],
    [
      "save_document_draft",
      { chatId: "chat", id: "guide", base: "r1", source: "abc", draftVersion: 1 },
    ],
    ["save_document", { chatId: "chat", id: "guide", base: "r1", source: "abc", draftVersion: 2 }],
  ]);
  expect(buffer.state.base.id).toBe("r2");
});

it("never resumes a failed parent writer in a fork with identical artifact and revision IDs", async () => {
  mockIPC((cmd, args) => {
    if (cmd === "save_document_draft") throw "Stale draft";
    const doc = documentAt((args as { chatId: string }).chatId);
    return cmd === "load_document" ? doc : [doc];
  });
  const { chat, artifacts, app, source } = panel();
  await artifacts.select("guide");
  await source().setValue("Parent only");
  await flushPromises();
  expect(app.get('[role="alert"]').text()).toContain("Stale draft");
  chat.current = conversation("fork");
  await artifacts.select("guide");
  expect(source().element.value).toBe("Initial");
  chat.current = conversation();
  await artifacts.select("guide");
  expect(source().element.value).toBe("Parent only");
});

it("does not reopen a superseded artifact or substitute the latest version for a missing pin", async () => {
  let release!: (doc: Artifact) => void;
  const loading = new Promise<Artifact>((resolve) => (release = resolve));
  mockIPC(() => loading);
  const { chat, artifacts } = panel();
  const stale = artifacts.select("guide");
  chat.current = conversation("different");
  release(documentAt());
  await stale;
  expect(artifacts.page).toBeUndefined();
  chat.current = conversation();
  await artifacts.select("guide", "missing");
  expect(artifacts.page?.view).toBe("list");
  expect(artifacts.error).toContain("unavailable");
});

it("refreshes immediate model replies without replacing local edits or their draft token", async () => {
  const doc = documentAt();
  const latest = {
    ...doc,
    links: [{ runId: "reply", revisionId: "r2", number: 2 }],
    revisions: [...doc.revisions, { ...revision(2, "Proposed"), conflict: true }],
    draftVersion: 10,
    draft: "Other process",
    draftBase: "r1",
  };
  let proposed = false;
  const ipc = vi.fn((cmd: string) => {
    if (cmd === "list_documents") return proposed ? [latest] : [doc];
    if (cmd === "save_document_draft") return 1;
    if (cmd === "load_document") return proposed ? latest : doc;
    if (cmd === "save_document")
      return {
        ...latest,
        revisions: [...latest.revisions, { ...revision(3, "Local"), conflict: true }],
      };
  });
  mockIPC(ipc);
  const { artifacts, source, chat, app, action } = panel();
  await artifacts.select(doc.id);
  await source().setValue("Local");
  await flushPromises();
  proposed = true;
  chat.current = {
    ...conversation(),
    turns: [
      {
        status: "completed",
        runId: "reply",
        sources: [{ kind: "artifact", label: "Harbor", version: 1 }],
      } as Turn,
    ],
  };
  await flushPromises();
  expect(app.get('[data-testid="artifact-conflict"]').text()).toContain("v2");
  expect(source().element.value).toBe("Local");
  await action("Save version");
  await flushPromises();
  expect(ipc).toHaveBeenCalledWith("save_document", {
    id: "guide",
    chatId: "chat",
    base: "r1",
    draftVersion: 1,
    source: "Local",
  });
  expect(source().element.value).toBe("Other process");
  await action("Compare proposal");
  expect(app.get('[data-testid="artifact-comparison"]').text()).toContain("Local");
});

it("waits for coalesced draft writes before reopening a document during a slow write", async () => {
  const doc = documentAt();
  let release!: () => void;
  const gate = new Promise<void>((resolve) => (release = resolve));
  mockIPC(async (cmd, args) => {
    if (cmd === "save_document_draft") {
      await gate;
      doc.draft = (args as { source: string }).source;
      doc.draftBase = doc.selected;
      return ++doc.draftVersion;
    }
    return cmd === "load_document" ? { ...doc } : [doc];
  });
  const { artifacts, source } = panel();
  await artifacts.select(doc.id);
  await source().setValue("First");
  await source().setValue("Second");
  artifacts.close();
  const reopen = artifacts.select(doc.id);
  release();
  await reopen;
  expect(doc.draftVersion).toBe(2);
  expect(source().element.value).toBe("Second");
});

it("does not substitute an updated selection while waiting to restore", async () => {
  const doc = documentAt();
  let release!: (token: number) => void;
  const pending = new Promise<number>((resolve) => (release = resolve));
  const ipc = vi.fn((cmd: string) => {
    if (cmd === "save_document_draft") return pending;
    throw "A newer version was selected.";
  });
  mockIPC(ipc);
  const buffer = artifactEditor(doc, vi.fn());
  buffer.edit("Local");
  const restore = buffer.commit("r1");
  buffer.receive({
    ...doc,
    selected: "r2",
    revisions: [...doc.revisions, revision(2, "New selection")],
  });
  release(1);
  await restore;
  expect(ipc).toHaveBeenCalledWith("restore_document", {
    id: "guide",
    chatId: "chat",
    selected: "r1",
    revisionId: "r1",
    draftVersion: 1,
  });
  expect(buffer.state.source).toBe("Local");
  expect(buffer.state.error).toContain("newer version");
});

it("creates a blank document without a provider and adopts the unsent scratch draft", async () => {
  const doc = documentAt();
  const ipc = vi.fn((cmd: string) => {
    if (cmd === "create_chat") return doc.chatId;
    if (cmd === "load_chat")
      return { ...conversation(), draft: { text: "Keep this", selection: "", review: false } };
    if (cmd === "create_document") return doc;
    return [];
  });
  mockIPC(ipc);
  const { app, chat, artifacts, source } = panel();
  chat.current = null;
  chat.draft = "Keep this";
  artifacts.start();
  await flushPromises();
  expect(app.get('[aria-label="Create artifact"]').attributes("disabled")).toBeDefined();
  await app.get("input").setValue(doc.title);
  await app.get("form").trigger("submit");
  await flushPromises();
  expect(ipc).toHaveBeenCalledWith("create_chat", {
    projectId: null,
    temporary: false,
    adoptDraft: true,
  });
  expect(ipc).toHaveBeenCalledWith("create_document", {
    chatId: doc.chatId,
    title: doc.title,
    format: "markdown",
    runId: undefined,
  });
  expect(chat.draft).toBe("Keep this");
  expect(source().element.value).toBe(doc.revisions[0].source);
});

it("shows saved attribution without a broken link when the origin is outside a fork", async () => {
  const doc = documentAt();
  doc.revisions[0] = {
    ...doc.revisions[0],
    kind: "model",
    runId: "sibling",
    originLocal: false,
    destination: {
      accountId: "removed",
      accountName: "Home",
      revision: 1,
      provider: "openAi",
      endpoint: "https://example.org/v1",
      model: "historical",
      reasoning: null,
    },
  };
  mockIPC((cmd) => (cmd === "load_document" ? doc : [doc]));
  const { app, artifacts, action } = panel();
  await artifacts.select(doc.id, "r1");
  expect(app.text()).toContain("historical · Message outside this fork");
  expect(app.find('[aria-label="Go to message"]').exists()).toBe(false);
  await action("Version history");
  expect(app.text()).toContain("historical · Home");
  expect(app.text()).toContain("Message outside this fork");
  expect(app.find('[aria-label="Go to message for version 1"]').exists()).toBe(false);
});
