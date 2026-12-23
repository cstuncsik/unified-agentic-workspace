import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import type { Channel } from "@tauri-apps/api/core";
import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils";
import { createPinia } from "pinia";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { emptyLibrary } from "./library";
import App from "../src/App.vue";
import { useChatStore } from "../src/stores/chat";
import { useProvidersStore, type Account } from "../src/stores/providers";
import type { Chat, Review, Turn, Update, Usage } from "../src/types/chat";
import { renderMarkdown } from "../src/utils/markdown";

const account: Account = {
  id: "a",
  revision: 2,
  provider: "anthropic",
  name: "Personal",
  endpoint: "https://example.org/v1",
  hasKey: true,
  models: ["claude"],
  manualModels: [],
};
const second: Account = {
  ...account,
  provider: "openAi",
  name: "Work",
  id: "b",
  endpoint: "https://example.net/v1",
  models: ["gpt"],
};
const usage: Usage = {
  input: 8,
  output: 10,
  estimated: true,
  inputEstimated: false,
  outputEstimated: true,
  cost: 0.00003,
  priceDate: "2026-10-01",
};
const first: Turn = {
  sources: [],
  inherited: false,
  promptOnly: false,
  promptExcluded: false,
  replyExcluded: false,
  runId: "run",
  prompt: "One",
  text: "Hello!",
  status: "stopped",
  error: null,
  accountId: account.id,
  accountName: "Old name",
  revision: account.revision,
  provider: account.provider,
  model: "claude",
  endpoint: account.endpoint,
  reasoning: null,
  usage,
  variants: ["run"],
};
const emptyDraft = { text: "", selection: "", review: false };
const conversation: Chat = { id: "chat", turns: [first], usage, draft: emptyDraft };
const review: Review = {
  projectName: null,
  accountId: second.id,
  accountName: second.name,
  revision: second.revision,
  endpoint: second.endpoint,
  provider: second.provider,
  model: "gpt",
  reasoning: "low",
  prompt: "Two",
  bytes: 43,
  limit: 131072,
  imageBytes: 0,
  imageLimit: 8388608,
  excluded: [],
  history: [
    {
      id: "1/user",
      version: 1,
      kind: "history",
      label: "You",
      bytes: 3,
      image: null,
      imageBytes: 0,
      issue: null,
      role: "user",
      content: "One",
    },
    {
      id: "1/assistant",
      version: 1,
      kind: "history",
      label: "Assistant",
      bytes: 37,
      image: null,
      imageBytes: 0,
      issue: null,
      role: "assistant",
      content: "**Hello** <img src='network'>",
    },
  ],
};

enableAutoUnmount(afterEach);
beforeEach(() => {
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
});
afterEach(() => {
  clearMocks();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

type Args = { onUpdate: Channel<Update>; input: unknown };
type Handler = (cmd: string, args: Args) => unknown;
async function launch(
  handler: Handler,
  chat: Chat | null = conversation,
  accounts = [account, second],
) {
  const ipc = vi.fn((cmd: string, args: Args): unknown => {
    if (cmd === "list_accounts") return accounts;
    if (cmd === "list_chats") {
      const id =
        chat?.id ??
        (ipc.mock.calls.some(([command]) => command === "send_chat") ? conversation.id : undefined);
      return id ? [{ id, preview: "One", selected: true }] : [];
    }
    if (cmd === "library") return emptyLibrary;
    if (cmd === "new_draft") return emptyDraft;
    if (cmd === "save_draft" || cmd === "select_chat") return;
    if (cmd === "load_chat") return chat;
    if (cmd === "reasoning_options") return ["low", "medium", "high"];
    return handler(cmd, args);
  });
  mockIPC((cmd, args) => ipc(cmd, args as Args));
  const pinia = createPinia();
  const app = mount(App, { attachTo: document.body, global: { plugins: [pinia] } });
  const store = useChatStore(pinia);
  await flushPromises();
  if (chat) await vi.waitFor(() => expect(app.find("article").exists()).toBe(true));
  const composer = app.get('textarea[aria-label="Message"]');
  const send = () => app.get('[aria-label="Send message"]').trigger("click");
  return { app, ipc, store, providers: useProvidersStore(pinia), composer, send };
}

it("restores the last chat without sending or falling back to a different account", async () => {
  const { app, ipc } = await launch(vi.fn(), conversation, [second]);
  expect(app.get("article header").text()).toContain("Anthropic · Old name");
  expect(app.get("article").attributes("data-status")).toBe("stopped");
  expect(app.get("article").text()).toContain("8 reported");
  expect(app.get("article").text()).toContain("10 estimated");
  expect(app.get("article").text()).toContain("2026-10-01");
  expect(app.get("article").text()).toContain("<$0.0001 est.");
  expect(app.get('[aria-label="Retry response"]').attributes("disabled")).toBeDefined();
  expect((app.get("select").element as HTMLSelectElement).value).toBe("");
  await app.get('[aria-label="Open chat details"]').trigger("click");
  expect(app.get("aside.context").text()).toContain("Conversation usage");
  expect(ipc.mock.calls.map(([cmd]) => cmd)).toEqual([
    "list_chats",
    "list_accounts",
    "load_chat",
    "library",
  ]);
});

it("streams, stops and retains a follow-up draft even after the final event", async () => {
  let finish!: (result: Chat) => void;
  let channel!: Channel<Update>;
  const { app, ipc, composer } = await launch(
    (cmd, args) => {
      if (cmd === "send_chat") {
        channel = args.onUpdate;
        channel.onmessage({ ...conversation, turns: [{ ...first, text: "", status: "pending" }] });
        return new Promise<Chat>((resolve) => {
          finish = resolve;
        });
      }
      if (cmd === "stop_chat") finish(conversation);
      return null;
    },
    null,
    [account],
  );
  await composer.setValue("One");
  await composer.trigger("keydown.enter", { shiftKey: true });
  await composer.trigger("keydown.enter", { isComposing: true });
  expect(ipc).not.toHaveBeenCalledWith("prepare_chat", expect.anything());
  await composer.trigger("keydown.enter");
  await flushPromises();
  await vi.waitFor(() => expect(app.find("article").exists()).toBe(true));
  expect(app.get("article").attributes("data-status")).toBe("pending");
  expect(app.get('[data-testid="recent-chat"]').text()).toBe("One");
  expect((composer.element as HTMLTextAreaElement).value).toBe("");
  await composer.setValue("Follow-up draft");
  channel.onmessage({ runId: "run", text: "Hello" });
  await flushPromises();
  expect(app.get(".reply").text()).toBe("Hello");
  expect(app.get("article").attributes("data-status")).toBe("streaming");
  await app.get('[aria-label="Stop response"]').trigger("click");
  await flushPromises();
  channel.onmessage({ runId: "run", text: "Late chunk" });
  await flushPromises();
  expect(ipc).toHaveBeenCalledWith("stop_chat", { runId: "run" });
  expect(app.get("article").attributes("data-status")).toBe("stopped");
  expect(app.get(".reply").text()).toBe("Hello!");
  expect((composer.element as HTMLTextAreaElement).value).toBe("Follow-up draft");
});

it("reviews literal context, cancels without sending, then forwards exact exclusions", async () => {
  const { app, ipc, composer, send } = await launch((cmd) =>
    cmd === "prepare_chat" ? review : conversation,
  );
  await app.findAll('[aria-label="Chat model"] option')[2].setValue();
  await flushPromises();
  await app.get('[aria-label="Reasoning effort"]').setValue("low");
  await composer.setValue("Two");
  await send();
  await flushPromises();
  const modal = app.get('[data-testid="destination-review"]');
  expect(modal.text()).toContain(second.endpoint);
  expect(modal.text()).toContain(review.history[1].content);
  expect(modal.find("img").exists()).toBe(false);
  await modal.trigger("cancel");
  expect(ipc).not.toHaveBeenCalledWith("send_chat", expect.anything());
  expect((composer.element as HTMLTextAreaElement).value).toBe("Two");
  await send();
  await flushPromises();
  await app.findAll("dialog[open] input")[1].setValue(false);
  await app.get('dialog[open] [data-variant="brand"]').trigger("click");
  await flushPromises();
  expect(ipc).toHaveBeenCalledWith("send_chat", {
    input: {
      chatId: "chat",
      head: "run",
      replace: null,
      prompt: "Two",
      accountId: "b",
      revision: 2,
      model: "gpt",
      reasoning: "low",
      reviewDraft: false,
    },
    review,
    excluded: ["1/assistant"],
    onUpdate: expect.anything(),
  });
});

it("starts fresh with just the new message and keeps the draft on rejection", async () => {
  const { app, ipc, composer, send } = await launch((cmd) => {
    if (cmd === "prepare_chat") return review;
    throw "Account changed";
  });
  await app.findAll('[aria-label="Chat model"] option')[2].setValue();
  await composer.setValue("Two");
  await send();
  await flushPromises();
  await app.get('dialog[open] [data-variant="secondary"]').trigger("click");
  await flushPromises();
  expect(ipc).toHaveBeenCalledWith("send_chat", {
    input: expect.objectContaining({ chatId: null, head: null, replace: null, prompt: "Two" }),
    review: null,
    excluded: [],
    onUpdate: expect.anything(),
  });
  expect(app.get('[role="alert"]').text()).toContain("Account changed");
  expect((composer.element as HTMLTextAreaElement).value).toBe("Two");
});

it("edits and retries as sibling variants without losing another draft", async () => {
  const variants = ["run", "edit"];
  const edited: Chat = {
    ...conversation,
    turns: [{ ...first, runId: "edit", status: "completed", prompt: "Updated", variants }],
  };
  const { app, composer, send, ipc } = await launch((cmd) => {
    if (cmd === "send_chat") return edited;
    if (cmd === "select_variant") return { ...conversation, turns: [{ ...first, variants }] };
    return null;
  });
  await composer.setValue("Unrelated draft");
  await app.get('[aria-label="Edit message"]').trigger("click");
  expect((composer.element as HTMLTextAreaElement).value).toBe("One");
  await composer.setValue("Updated");
  await send();
  await flushPromises();
  expect(ipc).toHaveBeenCalledWith("prepare_chat", {
    input: expect.objectContaining({ replace: "run", prompt: "Updated" }),
  });
  expect((composer.element as HTMLTextAreaElement).value).toBe("Unrelated draft");
  expect(app.get(".variants").text()).toContain("2 of 2");
  await app.get('[aria-label="Previous variant"]').trigger("click");
  await flushPromises();
  expect(app.get(".prompt").text()).toBe("One");
  await app.get('[aria-label="Retry response"]').trigger("click");
  await flushPromises();
  expect(ipc).toHaveBeenCalledWith("prepare_chat", {
    input: expect.objectContaining({ replace: "run", prompt: "One" }),
  });
  expect((composer.element as HTMLTextAreaElement).value).toBe("Unrelated draft");
});

it("sanitizes Markdown and code, blocks remote image loads and copies source text", async () => {
  const writeText = vi.fn();
  vi.stubGlobal("navigator", { clipboard: { writeText } });
  const text = [
    "![tracker](https://example.org/pixel)",
    "<script>alert(2)</script>",
    "[link](javascript:alert(1))",
    "```js\nconst a = '<img src=x onerror=x>';\n```",
  ].join("\n\n");
  const { app } = await launch(vi.fn(), { ...conversation, turns: [{ ...first, text }] });
  const reply = app.get(".reply");
  expect(reply.find("img, script, a[href^='javascript:']").exists()).toBe(false);
  expect(reply.get(".hljs-keyword").text()).toBe("const");
  await reply.get("button").trigger("click");
  expect(writeText).toHaveBeenCalledWith("const a = '<img src=x onerror=x>';\n");
  await app.get('[aria-label="Copy response"]').trigger("click");
  expect(writeText).toHaveBeenCalledWith(text);
  expect(renderMarkdown("```unknown\n<img src=x>\n```")).toContain("&lt;img src=x&gt;");
});

it("requires reselection after an endpoint change even on an unsent first draft", async () => {
  const { app, providers, composer, ipc } = await launch(vi.fn(), null, [account]);
  await composer.setValue("Stay local until sent");
  expect(app.get('[aria-label="Send message"]').attributes("disabled")).toBeUndefined();
  const endpoint = "https://different.example.org/v1";
  providers.update({ ...account, endpoint, revision: 3 });
  await flushPromises();
  expect((app.get('[aria-label="Chat model"]').element as HTMLSelectElement).value).toBe("");
  await composer.trigger("keydown.enter");
  expect(ipc).not.toHaveBeenCalledWith("prepare_chat", expect.anything());
  await app.findAll('[aria-label="Chat model"] option')[1].setValue();
  expect(app.get("#destination").text()).toContain(endpoint);
});

it("follows a pending run after a webview reload without replaying it", async () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  const { app, ipc, store } = await launch(vi.fn(), {
    ...conversation,
    turns: [{ ...first, status: "streaming" }],
  });
  expect(store.busy).toBe(true);
  ipc.mockClear();
  ipc.mockReturnValueOnce({ ...conversation, turns: [{ ...first, status: "interrupted" }] });
  await vi.advanceTimersByTimeAsync(1_000);
  expect(ipc.mock.calls.map(([cmd]) => cmd)).toEqual(["load_chat", "list_chats"]);
  expect(store.busy).toBe(false);
  expect(app.get("article").attributes("data-status")).toBe("interrupted");
  expect(app.get(".reply").text()).toBe(first.text);
});

it("discards late reasoning capabilities when the destination changes", async () => {
  const { app, ipc, store } = await launch(vi.fn());
  let resolve!: (result: string[]) => void;
  ipc.mockReturnValueOnce(
    new Promise<string[]>((finish) => {
      resolve = finish;
    }),
  );
  await app.findAll('[aria-label="Chat model"] option')[2].setValue();
  ipc.mockReturnValueOnce([]);
  await app.findAll('[aria-label="Chat model"] option')[1].setValue();
  resolve(["high"]);
  await flushPromises();
  expect(store.reasoning).toBeNull();
  expect(app.find('[aria-label="Reasoning effort"]').exists()).toBe(false);
});

it("keeps a failed save and failed reload visible without trapping navigation or retrying", async () => {
  const { app, ipc, composer, send } = await launch(vi.fn());
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  ipc.mockClear();
  ipc.mockImplementation((cmd, args) => {
    if (cmd === "save_draft" || cmd === "select_chat") return;
    if (cmd === "library") return emptyLibrary;
    if (cmd === "new_draft") return emptyDraft;
    if (cmd === "prepare_chat") return null;
    if (cmd === "send_chat") {
      args.onUpdate.onmessage({ ...conversation, turns: [{ ...first, status: "pending" }] });
      args.onUpdate.onmessage({ runId: first.runId, text: "Keep this partial" });
      throw "Failed to save";
    }
    throw "Disk unavailable";
  });
  await composer.setValue("One");
  await send();
  await vi.advanceTimersByTimeAsync(2_000);
  expect(ipc.mock.calls.map(([cmd]) => cmd).filter((cmd) => cmd !== "list_chats")).toEqual([
    "save_draft",
    "prepare_chat",
    "send_chat",
    "load_chat",
  ]);
  expect(app.get('[role="alert"]').text()).toContain("Couldn’t verify the saved reply");
  expect(app.get(".reply").text()).toBe("Keep this partial");
  expect(app.find('[aria-label="Stop response"]').exists()).toBe(false);
  expect(app.get('[aria-label="Retry response"]').attributes("disabled")).toBeDefined();
  await app.get('[role="alert"] button').trigger("click");
  await flushPromises();
  expect(app.get('[role="alert"]').text()).toContain("Couldn’t verify");
  await app.get("button.new").trigger("click");
  await flushPromises();
  expect(app.find("article").exists()).toBe(false);
  expect(app.find('[role="alert"]').exists()).toBe(false);
});

it("restores the durable snapshot once on a rejected send after acceptance", async () => {
  const { app, ipc, composer, send } = await launch(vi.fn());
  ipc.mockClear();
  ipc.mockImplementation((cmd, args) => {
    if (cmd === "send_chat") {
      args.onUpdate.onmessage({ ...conversation, turns: [{ ...first, status: "pending" }] });
      throw "Failed to save";
    }
    if (cmd === "list_chats") return [];
    if (cmd === "load_chat")
      return { ...conversation, turns: [{ ...first, status: "interrupted" }] };
    return null;
  });
  await composer.setValue("One");
  await send();
  await flushPromises();
  expect(ipc.mock.calls.map(([cmd]) => cmd).filter((cmd) => cmd !== "list_chats")).toEqual([
    "save_draft",
    "prepare_chat",
    "send_chat",
    "load_chat",
  ]);
  expect(app.get("article").attributes("data-status")).toBe("interrupted");
  expect(app.get('[role="alert"]').text()).toBe("Failed to save");
  expect(app.get('[aria-label="Retry response"]').attributes("disabled")).toBeUndefined();
});

it("pins a fast reply before queued scroll events and respects manual scrollback", async () => {
  const { app, store } = await launch(vi.fn());
  const scroll = app.get<HTMLElement>('[aria-label="Conversation"]');
  let height = 800;
  Object.defineProperties(scroll.element, {
    clientHeight: { value: 200 },
    scrollHeight: { get: () => height },
  });
  const next = { ...first, runId: "next", variants: ["next"] };
  scroll.element.scrollTop = 50;
  await scroll.trigger("scroll");
  expect(app.find('[aria-label="Scroll to latest message"]').exists()).toBe(true);

  store.current = { ...conversation, turns: [first, { ...next, status: "pending" }] };
  await flushPromises();
  expect(scroll.element.scrollTop).toBe(height);
  height += 240;
  store.current = { ...conversation, turns: [first, { ...next, status: "completed" }] };
  await flushPromises();
  expect(scroll.element.scrollTop).toBe(height);

  scroll.element.scrollTop = 50;
  await scroll.trigger("scroll");
  height += 60;
  store.current = { ...conversation, turns: [first, { ...next, text: "More text" }] };
  await flushPromises();
  expect(scroll.element.scrollTop).toBe(50);
});

it("keeps simultaneous channels, follow-up drafts and stop isolated across navigation", async () => {
  const { store, ipc } = await launch(vi.fn());
  const child = { ...conversation, id: "other", turns: [] };
  const chats = [conversation, child];
  const streams = new Map<string, { channel: Channel<Update>; finish: (result: Chat) => void }>();
  const snapshot = (id: string, status: Turn["status"], text = "") => ({
    ...conversation,
    id,
    turns: [{ ...first, runId: id + "-run", variants: [id + "-run"], status, text }],
  });
  ipc.mockImplementation((cmd, args) => {
    const { id, input } = args as unknown as { id: string; input: { chatId: string } };
    if (cmd === "library") return emptyLibrary;
    if (cmd === "list_chats")
      return chats.map((item) => ({
        id: item.id,
        preview: item.id,
        status: streams.has(item.id) ? "pending" : null,
      }));
    if (cmd === "load_chat") return chats.find((item) => item.id === id);
    if (cmd === "send_chat") {
      return new Promise<Chat>((finish) => {
        streams.set(input.chatId, { channel: args.onUpdate, finish });
        args.onUpdate.onmessage(snapshot(input.chatId, "pending"));
      });
    }
    return null;
  });
  store.draft = "Root";
  await store.submit();
  store.draft = "Next root";
  await store.open(child.id);
  expect(store.draft).toBe("");
  store.draft = "Child";
  await store.submit();
  store.draft = "Next child";
  const rootRun = streams.get(conversation.id)!;
  const childRun = streams.get(child.id)!;
  rootRun.channel.onmessage({ runId: "chat-run", text: "Root partial" });
  childRun.channel.onmessage({ runId: "other-run", text: "Child partial" });
  expect(store.current?.turns[0].text).toBe("Child partial");
  expect(store.recents.every((item) => item.status === "streaming")).toBe(true);
  await store.open(conversation.id);
  expect(store.draft).toBe("Next root");
  expect(store.current?.turns[0].text).toBe("Root partial");
  await store.stop();
  expect(ipc).toHaveBeenCalledWith("stop_chat", { runId: "chat-run" });
  await store.open(child.id);
  rootRun.finish(snapshot("chat", "stopped", "Root partial"));
  await flushPromises();
  rootRun.channel.onmessage({ runId: "chat-run", text: "Too late" });
  expect(store.active).toBe("other-run");
  expect(store.draft).toBe("Next child");
  childRun.finish(snapshot("other", "completed", "Child done"));
  await flushPromises();
  expect(store.current?.turns[0].text).toBe("Child done");
  expect(store.draft).toBe("Next child");
  expect(ipc.mock.calls.filter(([cmd]) => cmd === "send_chat")).toHaveLength(2);
});

it("persists a scratch draft with its chosen destination and rejects a stale revision", async () => {
  const { store, ipc } = await launch(vi.fn());
  const choice = store.models[1].key;
  const scratch = { text: "Keep this local", selection: choice, review: false };
  ipc.mockImplementation((cmd) => {
    if (cmd === "reasoning_options") return [];
    if (cmd === "library") return emptyLibrary;
    if (cmd === "new_draft") return scratch;
    if (cmd === "list_chats") return [];
    if (cmd === "load_chat") return conversation;
    return null;
  });
  await store.open();
  expect(store.draft).toBe(scratch.text);
  expect(store.selected?.account.id).toBe(second.id);
  store.draft = "My changed message";
  await store.open(conversation.id);
  expect(ipc).toHaveBeenCalledWith("save_draft", {
    id: null,
    draft: { ...scratch, text: "My changed message" },
  });
  expect(store.selected?.account.id).toBe(account.id);
  useProvidersStore().update({ ...second, revision: second.revision + 1 });
  await store.open();
  expect(store.selected).toBeUndefined();
  await store.submit();
  expect(ipc).not.toHaveBeenCalledWith("prepare_chat", expect.anything());
});

it("flushes coalesced writes in order and keeps unsaved text visible on a storage error", async () => {
  const { store, ipc } = await launch(vi.fn());
  let finish!: () => void;
  ipc.mockImplementationOnce(() => new Promise<void>((resolve) => (finish = resolve)));
  store.draft = "A";
  store.draft = "AB";
  store.draft = "ABC";
  const opening = store.open();
  await flushPromises();
  expect(store.current?.id).toBe("chat");
  finish();
  await opening;
  expect(ipc.mock.calls.filter(([cmd]) => cmd === "save_draft").map(([, args]) => args)).toEqual([
    { id: "chat", draft: expect.objectContaining({ text: "A" }) },
    { id: "chat", draft: expect.objectContaining({ text: "ABC" }) },
  ]);
  ipc.mockImplementation(() => {
    throw "No storage";
  });
  store.draft = "Keep typing";
  await store.open("chat");
  expect(store.error).toContain("save the draft");
  expect(store.draft).toBe("Keep typing");
  expect(store.current).toBeNull();
});

it("updates background activity after a renderer reload without loading or replaying hidden turns", async () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  const { store, ipc } = await launch(vi.fn());
  const chat = store.recents[0];
  store.recents = [chat, { ...chat, id: "hidden", status: "streaming" }];
  ipc.mockClear();
  ipc.mockReturnValueOnce([chat, { ...chat, id: "hidden", status: "completed" }]);
  await flushPromises();
  await vi.advanceTimersByTimeAsync(3_000);
  expect(ipc.mock.calls.map(([cmd]) => cmd)).toEqual(["list_chats"]);
  expect(store.byId.get("hidden")?.status).toBe("completed");
});
