import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils";
import { createPinia } from "pinia";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import ChatSidebar from "../src/components/ChatSidebar.vue";
import { useConfirm } from "../src/composables/useConfirm";
import { useChatStore } from "../src/stores/chat";
import type { RecentChat, SearchHit } from "../src/types/chat";
import { visibleTree } from "../src/utils/chatTree";

enableAutoUnmount(afterEach);

beforeEach(() => {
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
  useConfirm().settle(false);
});

function chat(
  id: string,
  parentId: string | null = null,
  overrides: Partial<RecentChat> = {},
): RecentChat {
  return {
    id,
    parentId,
    projectId: null,
    temporary: false,
    preview: id,
    relation: parentId ? "child" : "root",
    forkPoint: null,
    starred: false,
    archived: false,
    expanded: true,
    selected: false,
    status: "completed",
    ...overrides,
  };
}

function launch(recents: RecentChat[]) {
  const pinia = createPinia();
  const store = useChatStore(pinia);
  store.recents = recents;
  const update = vi.spyOn(store, "update").mockResolvedValue(undefined);
  const branch = vi.spyOn(store, "branch").mockResolvedValue(undefined);
  const sidebar = mount(ChatSidebar, { attachTo: document.body, global: { plugins: [pinia] } });
  const entries = () => sidebar.findAll('[data-testid="recent-chat"]').map((el) => el.text());
  return { sidebar, store, update, branch, entries };
}

it("keeps entire groups in order by latest activity, including starred and archived children", async () => {
  const road = chat("Road", "Trip", { starred: true });
  const { sidebar, store, entries } = launch([
    chat("Fuel", "Road"),
    chat("Other"),
    chat("Flight", "Trip"),
    road,
    chat("Trip"),
  ]);
  expect(entries()).toEqual(["Trip", "Road", "Fuel", "Flight", "Other"]);
  await sidebar.get('[data-testid="starred-chat"]').trigger("click");
  expect(sidebar.emitted("open")).toEqual([["Road"]]);
  store.recents = [
    chat("Flight", "Trip"),
    chat("Other"),
    chat("Trip", null, { archived: true }),
    chat("Fuel", "Road"),
    road,
  ];
  await flushPromises();
  expect(entries()).toEqual(["Flight", "Other", "Road", "Fuel"]);
  await sidebar.get('[aria-label="Archived chats"]').trigger("click");
  expect(sidebar.get('[data-testid="archived-chat"]').text()).toBe("Trip");
});

it("walks arbitrarily deep histories without recursive renders or recursive JS calls", () => {
  const nodes = Array.from({ length: 12000 }, (_, i) => chat(String(i), i ? String(i - 1) : null));
  const rows = visibleTree(nodes.reverse(), new Map(nodes.map((item) => [item.id, item])));
  expect(rows[11999].depth).toBe(11999);
  expect(rows[0].chat.id).toBe("0");
});

it("navigates the visible rows by keyboard and summarizes hidden activity despite a stopped parent", async () => {
  const { sidebar, store, update, entries } = launch([
    chat("Rain", "Plan", { status: "streaming" }),
    chat("Plan", "Trip"),
    chat("Trip", null, { status: "stopped" }),
  ]);
  const root = sidebar.get('[title="Trip"]');
  const leaf = sidebar.get('[title="Rain"]');
  await root.trigger("keydown", { key: "ArrowRight" });
  expect(document.activeElement).toBe(sidebar.get('[title="Plan"]').element);
  await root.trigger("keydown", { key: "End" });
  expect(document.activeElement).toBe(leaf.element);
  await leaf.trigger("keydown", { key: "ArrowLeft" });
  expect(document.activeElement).toBe(sidebar.get('[title="Plan"]').element);
  await root.trigger("keydown", { key: "ArrowLeft" });
  expect(update).toHaveBeenCalledWith("Trip", { kind: "expand", value: false });
  store.recents = [
    ...store.recents.slice(0, 2),
    chat("Trip", null, { expanded: false, status: "stopped" }),
  ];
  await flushPromises();
  expect(entries()).toEqual(["Trip"]);
  const activity = sidebar.get('[data-testid="chat-activity"]');
  expect(activity.attributes("data-status")).toBe("streaming");
  expect(activity.text()).toBe("1 live");
  expect(activity.attributes("aria-label")).toBe("1 responding · 1 stopped · 1 completed");
  await root.trigger("keydown", { key: "ArrowRight" });
  expect(update).toHaveBeenLastCalledWith("Trip", { kind: "expand", value: true });
});

it("searches locally, ignores late results and opens the matching message through its path", async () => {
  vi.useFakeTimers();
  let resolve!: (matches: SearchHit[]) => void;
  mockIPC((cmd, args) => {
    expect(cmd).toBe("search_chats");
    if ((args as { query: string }).query === "first")
      return new Promise<SearchHit[]>((done) => (resolve = done));
    return [{ id: "Lens", runId: "old-variant", snippet: "<img> Details of FOCUS" }];
  });
  const { sidebar } = launch([
    chat("Lens", "Camera"),
    chat("Camera", "Trip"),
    chat("Trip", null, { expanded: false }),
  ]);
  await sidebar.vm.focusSearch();
  const input = sidebar.get("input");
  expect(document.activeElement).toBe(input.element);
  await input.setValue("first");
  await vi.advanceTimersByTimeAsync(150);
  await input.setValue("focus");
  await vi.advanceTimersByTimeAsync(150);
  resolve([{ id: "Trip", runId: null, snippet: "first" }]);
  await flushPromises();
  const result = sidebar.get('[data-testid="search-result"]');
  expect(result.text()).toContain("Trip › Camera");
  expect(result.get("mark").text()).toBe("FOCUS");
  expect(result.find("img").exists()).toBe(false);
  await input.trigger("keydown", { key: "ArrowDown" });
  expect(document.activeElement).toBe(result.element);
  await result.trigger("click");
  expect(sidebar.emitted("open")).toEqual([["Lens", "old-variant"]]);
  expect(sidebar.find("input").exists()).toBe(false);
  await sidebar.vm.focusSearch();
  await sidebar.get("input").trigger("keydown", { key: "Escape" });
  expect(document.activeElement?.textContent).toContain("Search chats");
});

it("keeps keyboard focus through a search refresh and opens title matches on Enter", async () => {
  vi.useFakeTimers();
  mockIPC(() => [{ id: "Packing", runId: null, snippet: "Packing" }]);
  const { sidebar, store } = launch([chat("Packing")]);
  await sidebar.vm.focusSearch();
  const input = sidebar.get("input");
  await input.setValue("pack");
  await vi.advanceTimersByTimeAsync(150);
  expect(sidebar.get("mark").text()).toBe("Pack");
  await input.trigger("keydown", { key: "ArrowDown" });
  store.recents = [chat("Packing", null, { status: "streaming" })];
  await vi.advanceTimersByTimeAsync(150);
  expect(document.activeElement).toBe(sidebar.get('[data-testid="search-result"]').element);
  await sidebar.get('[data-testid="search-result"]').trigger("keydown", { key: "ArrowUp" });
  expect(document.activeElement).toBe(input.element);
  await input.trigger("keydown", { key: "Enter" });
  expect(sidebar.emitted("open")).toEqual([["Packing", undefined]]);
});

it("opens chat actions without selecting a command on click and skips disabled items with arrows", async () => {
  const { sidebar } = launch([chat("Trip", null, { status: "streaming" })]);
  await sidebar.get('[aria-label="Actions for Trip"]').trigger("click", { detail: 1 });
  const panel = sidebar.get('[aria-label="Chat actions"] [autofocus]');
  // The jsdom showModal stub leaves the native autofocus step to this test.
  (panel.element as HTMLElement).focus();
  expect(document.activeElement).toBe(panel.element);
  const [first, , , archive, remove] = sidebar.findAll("dialog button");
  expect(remove.attributes("disabled")).toBeDefined();
  await panel.trigger("keydown", { key: "ArrowUp" });
  expect(document.activeElement).toBe(archive.element);
  await archive.trigger("keydown", { key: "ArrowDown" });
  expect(document.activeElement).toBe(first.element);
  await first.trigger("keydown", { key: "ArrowUp" });
  expect(document.activeElement).toBe(archive.element);
});

it("offers independent child creation and rename, protects active chats and confirms deletion", async () => {
  const { sidebar, store, update, branch } = launch([chat("Trip", null, { status: "pending" })]);
  const actions = () => sidebar.get('[aria-label="Actions for Trip"]').trigger("click");
  await actions();
  expect(sidebar.get("button.delete").attributes("disabled")).toBeDefined();
  await sidebar.get("dialog button").trigger("click");
  await flushPromises();
  expect(branch).toHaveBeenCalledWith("Trip");
  expect(sidebar.emitted("created")).toHaveLength(1);
  store.recents = [chat("Trip")];
  await sidebar.get('[title="Trip"]').trigger("keydown", { shiftKey: true, key: "F10" });
  expect(sidebar.find("dialog [autofocus]").exists()).toBe(false);
  await sidebar.findAll("dialog button")[1].trigger("click");
  const title = sidebar.get('[aria-label="Chat title"]');
  await title.setValue("   ");
  expect(sidebar.get('button[data-variant="brand"]').attributes("disabled")).toBeDefined();
  await title.setValue("Itinerary");
  await sidebar.get("form").trigger("submit");
  expect(update).toHaveBeenCalledWith("Trip", { kind: "rename", title: "Itinerary" });
  update.mockClear();
  const { message, settle } = useConfirm();
  await actions();
  await sidebar.get("button.delete").trigger("click");
  expect(message.value).toContain("Copies in forks");
  settle(false);
  await flushPromises();
  expect(update).not.toHaveBeenCalled();
  await actions();
  await sidebar.get("button.delete").trigger("click");
  settle(true);
  await flushPromises();
  expect(update).toHaveBeenCalledWith("Trip", { kind: "delete" });
});

it("prioritizes delegated approvals in a collapsed branch and announces each hidden state", () => {
  const { sidebar } = launch([
    chat("Trip", null, { expanded: false, status: "streaming", activity: "waiting" }),
    chat("Route", "Trip", { status: "pending", activity: "running" }),
    chat("Fares", "Trip", { status: "pending", activity: "approval" }),
    chat("Archive", "Trip", { status: "failed" }),
    chat("Past", "Trip", { status: "completed" }),
    chat("Stopped", "Trip", { status: "stopped" }),
  ]);
  const activity = sidebar.get('[data-testid="chat-activity"]');
  expect(activity.attributes("data-status")).toBe("approval");
  expect(activity.attributes("aria-label")).toBe(
    "1 awaiting approval · 1 running · 1 waiting · 1 failed · 1 stopped · 1 completed",
  );
});
