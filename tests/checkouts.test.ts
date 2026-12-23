import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils";
import { createPinia } from "pinia";
import { afterEach, expect, it, vi } from "vitest";
import CheckoutPanel from "../src/components/CheckoutPanel.vue";
import { useCheckouts } from "../src/stores/checkouts";
import { useConfirm } from "../src/composables/useConfirm";
import type { Entry, Workspace } from "../src/api/checkouts";

enableAutoUnmount(afterEach);
afterEach(() => {
  useConfirm().settle(false);
  clearMocks();
  vi.restoreAllMocks();
});

const branch = { name: "main", tip: "a".repeat(40) };
const primary: Entry = {
  checkout: {
    id: "main",
    path: "/tmp/a",
    branch: "main",
    kind: "primary",
    repository: "repo",
    common: "/tmp/a/.git",
    gitDir: "/tmp/a/.git",
    identity: "primary",
  },
  references: 1,
  missing: false,
  ownership: { busy: false, recovery: null },
};
const managed: Entry = {
  ...primary,
  checkout: {
    ...primary.checkout,
    id: "child",
    kind: "managed",
    branch: "child",
    path: "/tmp/b",
    gitDir: "/tmp/a/.git/worktrees/b",
    identity: "child",
  },
};

function state(selected: string | null, entries: Entry[] = [primary, managed]): Workspace {
  return {
    selected,
    entries,
    warning: null,
    inspection: selected
      ? { branches: [branch], status: " M notes.md\n?? info.txt\n", patch: null }
      : null,
  };
}

const test = (name: string) => `[data-testid="${name}"]`;

it("does not perform a live Git inspection when loading chat history, even across late responses", async () => {
  let resolve!: (value: Workspace) => void;
  const ipc = vi.fn((_cmd: string, args: any) =>
    args.scope.chat === "slow"
      ? new Promise<Workspace>((done) => (resolve = done))
      : state("child"),
  );
  mockIPC(ipc);
  const store = useCheckouts(createPinia());
  const pending = store.select("slow");
  await store.select("new");
  resolve(state("main"));
  await pending;
  expect(store.active?.id).toBe("child");
  expect(store.choices).toHaveLength(2);
  expect(ipc).toHaveBeenCalledTimes(2);
  for (const call of ipc.mock.calls) {
    expect(call[0]).toBe("workspace");
    expect(call[1]).toMatchObject({ inspect: false, diff: false });
  }
  await store.select(null);
  expect(store.active).toBeUndefined();
  expect(store.choices).toEqual([]);
});

it("attaches a project repository and creates an isolated worktree from the reviewed tip", async () => {
  let selected: string | null = null;
  const ipc = vi.fn((cmd: string, args: any) => {
    if (cmd === "change_checkout") {
      selected = args.change.type === "attach" ? "main" : "child";
      return;
    }
    return state(selected);
  });
  mockIPC(ipc);
  const panel = mount(CheckoutPanel, {
    props: { projectId: "p" },
    global: { plugins: [createPinia()] },
  });
  await flushPromises();
  await panel.get(test("checkout-path")).setValue("/tmp/a");
  await panel.get("form").trigger("submit");
  await flushPromises();
  expect(ipc).toHaveBeenCalledWith("change_checkout", {
    scope: { project: "p" },
    expected: null,
    change: { type: "attach", path: "/tmp/a" },
  });
  expect(panel.get(test("worktree-create")).attributes("disabled")).toBeDefined();
  await panel.get(test("worktree-branch")).setValue("child");
  await panel.findAll("form").slice(-1)[0].trigger("submit");
  await flushPromises();
  expect(ipc).toHaveBeenCalledWith("change_checkout", {
    scope: { project: "p" },
    expected: "main",
    change: { type: "create", base: branch, name: "child" },
  });
  expect(panel.get(test("checkout-active")).text()).toContain("UAW worktree");
  expect(panel.get(test("worktree-remove")).attributes("disabled")).toBeDefined();
});

it("shows detached state, escapes a requested patch and requires confirmation for explicit cleanup", async () => {
  const ipc = vi.fn((cmd: string, args: any) => {
    if (cmd === "github_status") return { login: null, pulls: {} };
    const result = state("main", [
      { ...primary, checkout: { ...primary.checkout, branch: null } },
      { ...managed, references: 0 },
    ]);
    if (args.diff) result.inspection!.patch = "+<img src=x>\n-old\n";
    return result;
  });
  mockIPC(ipc);
  const panel = mount(CheckoutPanel, {
    props: { chatId: "chat" },
    global: { plugins: [createPinia()] },
  });
  await flushPromises();
  expect(panel.get(test("checkout-active")).text()).toContain("Detached HEAD");
  expect(panel.get(test("checkout-status")).text()).toContain("2 local changes");
  expect(panel.find(test("checkout-patch")).exists()).toBe(false);
  await panel.get(test("checkout-diff")).trigger("click");
  await flushPromises();
  expect(panel.get(test("checkout-patch")).text()).toContain("+<img src=x>");
  expect(panel.find("img").exists()).toBe(false);
  await panel.get(test("worktree-remove")).trigger("click");
  expect(useConfirm().message.value).toContain("/tmp/b");
  useConfirm().settle(false);
  await flushPromises();
  expect(ipc.mock.calls.some(([cmd]) => cmd === "change_checkout")).toBe(false);
});

it("requires a fresh recovery decision and preserves a missing checkout’s attachment", async () => {
  const ipc = vi.fn((cmd: string) => {
    if (cmd === "change_checkout") throw "Ownership changed. Refresh before recovery.";
    return {
      ...state("main", [
        { ...primary, missing: true, ownership: { busy: false, recovery: "challenge" } },
      ]),
      warning: "Missing checkout",
      inspection: null,
    };
  });
  mockIPC(ipc);
  const panel = mount(CheckoutPanel, {
    props: { projectId: "p" },
    global: { plugins: [createPinia()] },
  });
  await flushPromises();
  expect(panel.text()).toContain("Missing checkout");
  expect(panel.get(test("checkout-active")).text()).toContain("/tmp/a");
  await panel.get("details button").trigger("click");
  expect(useConfirm().open.value).toBe(true);
  useConfirm().settle(true);
  await flushPromises();
  expect(ipc).toHaveBeenCalledWith("change_checkout", {
    scope: { project: "p" },
    expected: "main",
    change: { type: "recover", id: "main", token: "challenge" },
  });
  expect(panel.text()).toContain("Ownership changed");
});
