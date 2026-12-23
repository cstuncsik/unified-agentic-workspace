import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils";
import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import App from "../src/App.vue";
import ChatTurn from "../src/components/ChatTurn.vue";
import ContextInspector from "../src/components/ContextInspector.vue";
import DestinationReview from "../src/components/DestinationReview.vue";
import FileShelf from "../src/components/FileShelf.vue";
import MemoryView from "../src/components/MemoryView.vue";
import { useChatStore } from "../src/stores/chat";
import { useLibraryStore } from "../src/stores/library";
import { useProvidersStore } from "../src/stores/providers";
import type { Chat, Review, Turn, Usage } from "../src/types/chat";
import type { Library, Source } from "../src/types/library";
import { emptyLibrary } from "./library";

const project = { id: "island", name: "Island", memoryEnabled: true, instructions: "Cite pages" };
const scope = { ...emptyLibrary, projects: [project], project };
const draft = { text: "A draft", selection: "", review: false };
const usage: Usage = {
  input: null,
  output: null,
  estimated: false,
  inputEstimated: false,
  outputEstimated: false,
  cost: null,
  priceDate: null,
};
const thread: Chat = { id: "one", draft, turns: [], usage };
const destination = {
  accountId: "home",
  accountName: "Home",
  revision: 1,
  provider: "ollama" as const,
  endpoint: "http://localhost:80",
  model: "qwen",
  reasoning: null,
};
const review: Review = {
  projectName: null,
  ...destination,
  prompt: "Draft",
  bytes: 170000,
  limit: 131072,
  imageBytes: 400,
  imageLimit: 8388608,
  excluded: ["Earlier note"],
  history: [
    {
      id: "file/one",
      version: 1,
      kind: "file",
      role: "user",
      label: "Photo",
      content: "Photo",
      bytes: 5,
      imageBytes: 400,
      image: "data:image/png;base64,AA",
      issue: "Choose a vision model.",
    },
    {
      id: "file/two",
      version: 1,
      kind: "passage",
      role: "user",
      label: "Guide · Page 2",
      content: "<img src='never'>",
      bytes: 150000,
      imageBytes: 0,
      image: null,
      issue: null,
    },
  ],
};
const turn: Turn = {
  ...destination,
  runId: "run",
  prompt: "First",
  text: "A proposed fact",
  status: "completed",
  error: null,
  variants: ["run"],
  inherited: false,
  promptOnly: false,
  promptExcluded: false,
  replyExcluded: false,
  usage,
  sources: [{ version: 1, kind: "passage", label: "Guide · Page 2" }],
};
const file: Source = {
  excluded: false,
  excludedPassages: 0,
  id: "file",
  chatId: null,
  projectId: project.id,
  name: "Old.pdf",
  size: 512,
  version: 1,
  hash: "digest",
  mime: "application/pdf",
  mode: "search",
  status: "ready",
  error: null,
};

enableAutoUnmount(afterEach);
beforeEach(() => {
  setActivePinia(createPinia());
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
});
afterEach(() => {
  clearMocks();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

it("creates a project and chat without absorbing the standalone draft", async () => {
  let created = false;
  const invoke = vi.fn((cmd: string) => {
    if (cmd === "new_draft") return draft;
    if (cmd === "list_chats")
      return created ? [{ id: thread.id, preview: "New chat", projectId: project.id }] : [];
    if (cmd === "list_accounts") return [];
    if (cmd === "library") return created ? scope : emptyLibrary;
    if (cmd === "save_project") return project.id;
    if (cmd === "create_chat") {
      created = true;
      return thread.id;
    }
    if (cmd === "load_chat") return { ...thread, draft: { ...draft, text: "" } };
  });
  mockIPC(invoke);
  const app = mount(App);
  await flushPromises();
  await app.get('[aria-label="New project"]').trigger("click");
  await app.get('[aria-label="Project name"]').setValue(project.name);
  await app.get('[aria-label="Project instructions"]').setValue(project.instructions);
  await app.get("form#project-edit").trigger("submit");
  await flushPromises();
  expect(invoke).toHaveBeenCalledWith("save_project", {
    id: null,
    name: project.name,
    instructions: project.instructions,
  });
  expect(invoke).toHaveBeenCalledWith("create_chat", {
    projectId: project.id,
    temporary: false,
    adoptDraft: false,
  });
  expect(app.get('[aria-label="Project settings"]').text()).toContain(project.name);
  expect(app.get('[data-testid="recent-chat"]').text()).toContain(project.name);
  expect(useChatStore().draft).toEqual("");
  await app.get(".new").trigger("click");
  await flushPromises();
  expect(useChatStore().draft).toEqual(draft.text);
});

it("drops stale project results as soon as the selected chat changes", async () => {
  let late!: (data: Library) => void;
  mockIPC((_, args) =>
    (args as { chatId: string }).chatId === "one"
      ? new Promise<Library>((resolve) => (late = resolve))
      : emptyLibrary,
  );
  const library = useLibraryStore();
  library.current = scope;
  const first = library.select("one");
  expect(library.current).toBeUndefined();
  await library.select("two");
  late(scope);
  await first;
  expect(library.current).toEqual(emptyLibrary);
  expect(library.byId.size).toBe(0);
});

it("adopts the scratch draft once and pins each file in a dropped batch to its original chat", async () => {
  let next!: (source: Source) => void;
  const imported: unknown[] = [];
  const invoke = vi.fn((cmd: string, args: unknown) => {
    if (cmd === "create_chat") return thread.id;
    if (cmd === "load_chat") return thread;
    if (cmd === "list_chats") return [];
    if (cmd === "library") return emptyLibrary;
    if (cmd === "import_file") {
      imported.push(args);
      if (imported.length === 1) return new Promise<Source>((resolve) => (next = resolve));
      return file;
    }
  });
  mockIPC(invoke);
  const chat = useChatStore();
  const shelf = mount(FileShelf, { props: { files: [] } });
  const files = [new File(["one"], "first.txt"), new File(["two"], "second.txt")];
  shelf.vm.transfer({ clipboardData: { files }, preventDefault() {} } as unknown as ClipboardEvent);
  expect(chat.canRun).toBe(false);
  await vi.waitFor(() => expect(imported).toHaveLength(1));
  expect(invoke).toHaveBeenCalledWith("create_chat", {
    projectId: null,
    temporary: false,
    adoptDraft: true,
  });
  expect(chat.draft).toBe(draft.text);
  chat.current = { ...thread, id: "two" };
  next(file);
  await vi.waitFor(() => expect(imported).toHaveLength(2));
  expect(imported).toEqual([
    {
      input: {
        name: "first.txt",
        size: 3,
        chatId: thread.id,
        projectId: null,
        replace: null,
        data: "b25l",
      },
    },
    {
      input: {
        name: "second.txt",
        size: 3,
        chatId: thread.id,
        projectId: null,
        replace: null,
        data: "dHdv",
      },
    },
  ]);
  expect(chat.canRun).toBe(true);
});

it("passes failed replacements to Rust for invalidation without reading oversized bytes", async () => {
  const invoke = vi.fn((cmd: string) => (cmd === "library" ? scope : file));
  mockIPC(invoke);
  const shelf = mount(FileShelf, { props: { projectId: project.id, files: [file] } });
  const huge = { size: 9_000_000, name: "Too big.pdf" };
  await shelf.get('[aria-label="Replace Old.pdf"]').trigger("click");
  await shelf.trigger("drop", { dataTransfer: { files: [huge] } });
  await flushPromises();
  expect(invoke).toHaveBeenCalledWith("import_file", {
    input: { ...huge, projectId: project.id, chatId: null, replace: file.id, data: "" },
  });
});

it("blocks an over-budget transfer and unsupported image until both are excluded", async () => {
  const modal = mount(DestinationReview, { props: { review } });
  const send = modal.get('[data-variant="brand"]');
  expect(send.attributes("disabled")).toBeDefined();
  expect(modal.findAll("img")).toHaveLength(1);
  expect(modal.text()).toContain("Earlier note");
  expect(modal.text()).toContain("Choose a vision model.");
  expect(modal.text()).toContain("<img src='never'>");
  await modal.findAll("input")[1].setValue(false);
  expect(send.attributes("disabled")).toBeDefined();
  await modal.findAll("input")[0].setValue(false);
  expect(send.attributes("disabled")).toBeUndefined();
  await send.trigger("click");
  expect(modal.emitted("approve")).toEqual([[["file/two", "file/one"], false]]);
  expect(review.history).toHaveLength(2);
});

it("refreshes the inspector with the latest draft and ignores a delayed older plan", async () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  let late!: (review: Review) => void;
  const invoke = vi.fn((cmd: string, args: unknown) => {
    if (cmd === "reasoning_options") return [];
    if (cmd === "inspect_chat") {
      const input = (args as { input: { prompt: string } }).input;
      return input.prompt
        ? { ...review, prompt: input.prompt }
        : new Promise<Review>((resolve) => (late = resolve));
    }
  });
  mockIPC(invoke);
  const chat = useChatStore();
  useProvidersStore().accounts = [
    {
      id: destination.accountId,
      revision: 1,
      name: destination.accountName,
      provider: destination.provider,
      endpoint: destination.endpoint,
      models: [destination.model],
      manualModels: [],
      hasKey: false,
    },
  ];
  chat.selection = chat.models[0].key;
  const wrapper = mount(ContextInspector);
  await vi.advanceTimersByTimeAsync(180);
  chat.draft = "Revised";
  await vi.advanceTimersByTimeAsync(180);
  late({ ...review, prompt: "Superseded" });
  await flushPromises();
  expect(wrapper.text()).toContain("Revised");
  expect(wrapper.text()).not.toContain("Superseded");
  expect(invoke.mock.calls.flatMap(([cmd]) => cmd)).not.toContain("send_chat");
});

it("requires an explicit, editable review before saving a reply with its original scope", async () => {
  const invoke = vi.fn((cmd: string) => (cmd === "library" ? scope : "entry"));
  mockIPC(invoke);
  useChatStore().current = thread;
  useLibraryStore().current = scope;
  const wrapper = mount(ChatTurn, { props: { turn } });
  expect(wrapper.get('[data-testid="turn-sources"]').text()).toContain("Page 2");
  await wrapper.get('[aria-label="Remember response"]').trigger("click");
  const edit = wrapper.get('[aria-label="Memory text"]');
  expect((edit.element as HTMLTextAreaElement).value).toEqual(turn.text);
  expect(invoke).not.toHaveBeenCalled();
  await edit.setValue("My checked fact");
  await wrapper.get("form").trigger("submit");
  await flushPromises();
  expect(invoke).toHaveBeenCalledWith("save_memory", {
    id: null,
    body: "My checked fact",
    runId: turn.runId,
    chatId: thread.id,
    projectId: project.id,
  });
  expect(wrapper.find("dialog").exists()).toBe(false);
});

it("keeps temporary chats out of disabled and personal memory management", async () => {
  const chat = useChatStore();
  chat.current = thread;
  chat.recents = [
    {
      id: thread.id,
      temporary: true,
      projectId: project.id,
      selected: true,
      preview: "Private",
      parentId: null,
      relation: "root",
      forkPoint: null,
      starred: false,
      archived: false,
      expanded: false,
      status: null,
    },
  ];
  useLibraryStore().current = emptyLibrary;
  const wrapper = mount(MemoryView);
  expect(wrapper.text()).toContain("off for temporary chats");
  expect(wrapper.find("input").exists()).toBe(false);
  expect(wrapper.find("button").exists()).toBe(false);
  const reply = mount(ChatTurn, { props: { turn } });
  expect(reply.find('[aria-label="Remember response"]').exists()).toBe(false);
});

it("inserts saved prompts as plain text without sending or overwriting an existing draft", async () => {
  const body = "<img src='no'> Follow up";
  const invoke = vi.fn((cmd: string) => {
    if (cmd === "library") return { ...scope, prompts: [{ name: "Follow", body, id: "prompt" }] };
    if (cmd === "new_draft") return draft;
    return [];
  });
  mockIPC(invoke);
  const app = mount(App);
  await flushPromises();
  await app.get('[aria-label="Reusable prompts"]').trigger("click");
  expect(app.find("dialog img").exists()).toBe(false);
  await app.get('[aria-label="Use Follow"]').trigger("click");
  await flushPromises();
  expect(useChatStore().draft).toEqual(draft.text + "\n\n" + body);
  expect(invoke.mock.calls.map(([cmd]) => cmd)).not.toContain("send_chat");
});

it("challenges oversized UTF-8 drafts before asking Rust to send", async () => {
  const invoke = vi.fn((cmd: string) => {
    if (cmd === "library") return emptyLibrary;
    if (cmd === "new_draft") return { ...draft, text: "" };
    if (cmd === "list_accounts")
      return [
        {
          id: destination.accountId,
          revision: 1,
          name: destination.accountName,
          provider: destination.provider,
          endpoint: destination.endpoint,
          models: [destination.model],
          manualModels: [],
          hasKey: false,
        },
      ];
    return [];
  });
  mockIPC(invoke);
  const app = mount(App);
  await flushPromises();
  const message = app.get('[aria-label="Message"]');
  await message.setValue("É".repeat(65537));
  expect(app.get('[aria-label="Send message"]').attributes("disabled")).toBeDefined();
  expect(app.text()).toContain("Shorten the message");
  await message.trigger("keydown.enter");
  expect(invoke.mock.calls.map(([cmd]) => cmd)).not.toContain("prepare_chat");
  await message.setValue("Shorter");
  expect(app.get('[aria-label="Send message"]').attributes("disabled")).toBeUndefined();
});

it("distinguishes fully excluded files from partially excluded indexed passages", () => {
  const shelf = mount(FileShelf, {
    props: {
      files: [
        { ...file, id: "one", mode: "direct", excluded: true },
        { ...file, id: "two", excludedPassages: 1 },
      ],
    },
  });
  const rows = shelf.findAll('[data-testid="file-row"]');
  expect(rows[0].text()).toContain("Excluded");
  expect(rows[1].text()).toContain("1 passage excluded");
});

it("keeps the saved toggle visible when disabling memory fails", async () => {
  mockIPC(() => {
    throw "storage unavailable";
  });
  useLibraryStore().current = scope;
  const wrapper = mount(MemoryView);
  const projectToggle = wrapper.get<HTMLInputElement>('[aria-label="Project memory"]');
  expect(projectToggle.element.checked).toBe(true);
  await projectToggle.setValue(false);
  await flushPromises();
  expect(projectToggle.element.checked).toBe(true);
  expect(wrapper.get('[role="alert"]').text()).toContain("Couldn’t update memory");
});

it("does not turn a file dropped on a prompt editor into a chat attachment", async () => {
  const invoke = vi.fn((cmd: string) => {
    if (cmd === "library") return emptyLibrary;
    if (cmd === "new_draft") return draft;
    return [];
  });
  mockIPC(invoke);
  const app = mount(App);
  await flushPromises();
  await app.get('[aria-label="Reusable prompts"]').trigger("click");
  await app.get('[aria-label="New prompt"]').trigger("click");
  await app
    .get('[aria-label="Prompt text"]')
    .trigger("drop", { dataTransfer: { files: [new File(["note"], "note.txt")] } });
  await flushPromises();
  expect(invoke.mock.calls.map(([cmd]) => cmd)).not.toContain("create_chat");
  expect(invoke.mock.calls.map(([cmd]) => cmd)).not.toContain("import_file");
});
