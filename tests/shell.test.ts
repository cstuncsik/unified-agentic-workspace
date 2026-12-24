/// <reference types="vitest/jsdom" />
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils";
import { createPinia } from "pinia";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { emptyLibrary } from "./library";
import App from "../src/App.vue";
import { applyTheme, getStoredTheme } from "../src/theme";

const emptyDraft = { text: "", selection: "", review: false };
enableAutoUnmount(afterEach);

beforeEach(() => {
  // jsdom has no layout engine. Native dialog focus and resizing are exercised in WebKit.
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
  vi.stubGlobal("innerWidth", 1180);
  vi.stubGlobal("localStorage", jsdom.window.localStorage);
  localStorage.clear();
  applyTheme("dark");
  mockIPC((cmd) => (cmd === "new_draft" ? emptyDraft : cmd === "library" ? emptyLibrary : []));
});

afterEach(() => {
  clearMocks();
  vi.unstubAllGlobals();
});

async function launch() {
  const app = mount(App, { attachTo: document.body, global: { plugins: [createPinia()] } });
  await flushPromises();
  return app;
}

async function key(key: string, modifiers: KeyboardEventInit = { ctrlKey: true }) {
  window.dispatchEvent(new KeyboardEvent("keydown", { key, ...modifiers }));
  await flushPromises();
}

it("only reads local metadata on startup and ignores send until setup", async () => {
  const ipc = vi.fn((cmd: string) =>
    cmd === "new_draft" ? emptyDraft : cmd === "library" ? emptyLibrary : [],
  );
  mockIPC(ipc);
  const app = await launch();
  const composer = app.get("textarea");
  await composer.setValue("First line\nsecond line");
  await composer.trigger("keydown.enter");
  await key(".");
  expect(
    app
      .findAll("dd")
      .slice(0, 2)
      .map((node) => node.text()),
  ).toEqual(["4", "22"]);
  await key("Escape", {});
  expect(app.find('aside[aria-label="Chat details"]').exists()).toBe(false);
  await key("b", { metaKey: true });
  expect(app.find("#sidebar").exists()).toBe(false);
  expect((composer.element as HTMLTextAreaElement).value).toBe("First line\nsecond line");
  expect(app.get('[aria-label="Send message"]').attributes("disabled")).toBeDefined();
  expect(ipc.mock.calls.map(([cmd]) => cmd)).toEqual([
    "list_chats",
    "list_accounts",
    "new_draft",
    "library",
    "save_draft",
  ]);
  expect(Object.keys(localStorage)).toEqual(["uaw.v1.theme"]);
});

it("uses the selected starter as an editable draft and asks before clearing it", async () => {
  const app = await launch();
  await app.get('[aria-label="Start a draft"] button').trigger("click");
  const input = app.get("textarea").element;
  expect(document.activeElement).toBe(input);
  expect(input.value).toContain("brainstorm");
  await key("n", { ctrlKey: true, isComposing: true });
  expect(app.find("dialog[open]").exists()).toBe(false);
  await key("n");
  await app.get("dialog[open]").trigger("cancel");
  expect(app.find("dialog[open]").exists()).toBe(false);
  expect(input.value).toContain("brainstorm");
  await key("n");
  await app.get('dialog[open] [data-variant="danger"]').trigger("click");
  await flushPromises();
  expect(input.value).toBe("");
  expect(document.activeElement).toBe(input);
});

it("supports keyboard resizing, including opposite edges and width limits", async () => {
  const app = await launch();
  await key(".");
  const left = app.get('[aria-label="Sidebar width"]');
  const right = app.get('[aria-label="Chat details width"]');
  await left.trigger("keydown", { key: "End" });
  await left.trigger("keydown", { key: "ArrowRight" });
  expect(left.attributes("aria-valuenow")).toBe(left.attributes("aria-valuemax"));
  const before = Number(right.attributes("aria-valuenow"));
  await right.trigger("keydown", { key: "ArrowRight" });
  expect(Number(right.attributes("aria-valuenow"))).toBeLessThan(before);
});

it("opens only one drawer at a time on small screens", async () => {
  vi.stubGlobal("innerWidth", 440);
  const app = await launch();
  expect(app.find("#sidebar").exists()).toBe(false);
  await key("b");
  expect(app.get("main").attributes("inert")).toBeDefined();
  await key(".");
  expect(app.find("#sidebar").exists()).toBe(false);
  expect(app.findAll(".drawer")).toHaveLength(1);
  await key("Escape", {});
  expect(app.get("main").attributes("inert")).toBeUndefined();
});

it("does not import the old theme and ignores invalid new values", () => {
  localStorage.clear();
  localStorage.setItem("uaw.theme", "light");
  expect(getStoredTheme()).toBe("dark");
  localStorage.setItem("uaw.v1.theme", "invalid");
  expect(getStoredTheme()).toBe("dark");
  applyTheme("system");
  expect(getStoredTheme()).toBe("system");
  expect(localStorage.getItem("uaw.theme")).toBe("light");
});

const config = {
  agents: { codex: { bin: "codex", args: ["--one"] } },
  fontSize: 13,
  warning: null,
};

it("loads Settings on demand, blocks overlapping shortcuts and saves structured edits", async () => {
  const ipc = vi.fn(async (cmd: string) => {
    if (cmd === "library") return emptyLibrary;
    if (cmd === "new_draft") return emptyDraft;
    if (cmd.startsWith("list_")) return [];
    return cmd === "get_config_for_edit" ? config : { fontSize: 18, theme: {} };
  });
  mockIPC(ipc);
  const app = await launch();
  expect(ipc.mock.calls.map(([cmd]) => cmd)).not.toContain("get_config_for_edit");
  ipc.mockClear();
  await key(",");
  await key("b");
  expect(app.find("#sidebar").exists()).toBe(true);
  expect(ipc.mock.calls.map((call) => call[0])).toEqual(["get_config_for_edit"]);
  await app.get('[data-testid="args-codex"]').setValue(" --flag \n\n two words ");
  await app.get('[data-testid="font-size"]').setValue("18");
  await app.get("form").trigger("submit");
  await flushPromises();
  expect(ipc).toHaveBeenCalledWith("save_config", {
    edits: { fontSize: 18, agents: { codex: { bin: "codex", args: ["--flag", "two words"] } } },
  });
  expect(app.get('[role="status"]').text()).toContain("saved");
});

it("retains edits on failed save and guards against closing a dirty dialog", async () => {
  mockIPC(async (cmd) => {
    if (cmd === "library") return emptyLibrary;
    if (cmd === "new_draft") return emptyDraft;
    if (cmd.startsWith("list_")) return [];
    if (cmd === "save_config") throw "Could not write config";
    return config;
  });
  const app = await launch();
  await key(",");
  await app.get('[data-testid="bin-codex"]').setValue("local-tool");
  await app.get("form").trigger("submit");
  await flushPromises();
  expect(app.get('[role="alert"]').text()).toContain("Could not write");
  await app.get('[aria-label="Close settings"]').trigger("click");
  await app.get('[data-testid="confirm-dialog"] button').trigger("click");
  expect((app.get('[data-testid="bin-codex"]').element as HTMLInputElement).value).toBe(
    "local-tool",
  );
});

it("keeps appearance usable without offering a destructive save when config loading fails", async () => {
  mockIPC(async (cmd) => {
    if (cmd === "library") return emptyLibrary;
    if (cmd === "new_draft") return emptyDraft;
    if (cmd.startsWith("list_")) return [];
    throw new Error("unavailable");
  });
  const app = await launch();
  await key(",");
  expect(app.find("form").exists()).toBe(false);
  expect(app.get('[role="alert"]').text()).toContain("Couldn’t load");
  await app.get('[data-testid="theme-light"]').setValue();
  expect(getStoredTheme()).toBe("light");
});

it("restores a usable sidebar when the two docked panes would crowd the composer", async () => {
  vi.stubGlobal("innerWidth", 900);
  const app = await launch();
  await key("b");
  await key(".");
  expect(app.find("aside.context").exists()).toBe(true);
  await key("b");
  expect(app.find("aside.context").exists()).toBe(false);
  expect(app.get("#sidebar").attributes("inert")).toBeUndefined();
  expect(document.activeElement).toBe(app.get('[aria-label="Collapse sidebar"]').element);
});

it("keeps the shell usable when persistent webview storage is unavailable", async () => {
  const fail = () => {
    throw new Error("storage disabled");
  };
  vi.stubGlobal("localStorage", { getItem: fail, setItem: fail });
  expect(getStoredTheme()).toBe("dark");
  applyTheme("light");
  expect(document.body.classList.contains("theme-renascent-light")).toBe(true);
  expect((await launch()).get("textarea").isVisible()).toBe(true);
});

it("replaces the narrow sidebar with a focused artifact panel and restores the composer on Escape", async () => {
  vi.stubGlobal("innerWidth", 440);
  const app = await launch();
  await key("b");
  await app.get('[aria-label="Artifacts"]').trigger("click");
  await vi.waitFor(() => expect(app.find('[aria-label="New artifact"]').exists()).toBe(true));
  expect(app.find("#sidebar").exists()).toBe(false);
  expect(app.findAll(".drawer")).toHaveLength(1);
  expect(app.get("main").attributes("inert")).toBeDefined();
  expect(document.activeElement).toBe(app.get('[aria-label="New artifact"]').element);
  await key("Escape", {});
  expect(app.get("main").attributes("inert")).toBeUndefined();
  expect(document.activeElement).toBe(app.get('[aria-label="Message"]').element);
});
