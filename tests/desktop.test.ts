import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import type { Channel } from "@tauri-apps/api/core";
import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils";
import { createPinia } from "pinia";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { useProvidersStore, type Account } from "../src/stores/providers";
import VoiceDialog from "../src/components/VoiceDialog.vue";
import DesktopSettings from "../src/components/DesktopSettings.vue";
import type { DesktopPreferences } from "../src/api/desktop";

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
afterEach(clearMocks);

const speech: Account = {
  id: "speech",
  name: "Studio",
  endpoint: "https://audio.example.org/v1",
  revision: 2,
  hasKey: true,
  provider: "openAi",
  manualModels: [],
  models: [],
};
const preferences: DesktopPreferences = {
  voice: { accountId: speech.id, revision: speech.revision, model: "speech-model" },
  shortcut: null,
};
const desktop = { preferences, available: true, active: false };

function setup() {
  const pinia = createPinia();
  useProvidersStore(pinia).accounts = [speech];
  return { global: { plugins: [pinia] }, attachTo: document.body };
}

interface Arguments {
  id: string;
  transcribe: boolean;
  started: Channel<void>;
  input: DesktopPreferences;
}

async function voice(onCommand: (cmd: string, args: Arguments) => unknown, revision = 2) {
  const ipc = vi.fn((cmd: string, args: Arguments) => {
    if (cmd === "desktop_preferences")
      return { ...desktop, preferences: { voice: { ...preferences.voice, revision } } };
    if (cmd === "record_dictation") args.started.onmessage();
    return onCommand(cmd, args);
  });
  mockIPC((cmd, args) => ipc(cmd, args as unknown as Arguments));
  const dialog = mount(VoiceDialog, setup());
  const primary = async () => {
    await dialog.get('[data-variant="brand"]').trigger("click");
    await flushPromises();
  };
  await flushPromises();
  return { dialog, primary, ipc };
}

it("shows the exact destination, asks before transmission and returns only the edited text", async () => {
  let finish!: (value: string) => void;
  const { dialog, primary, ipc } = await voice((cmd, args) => {
    if (cmd === "prepare_dictation") return "first";
    if (cmd === "record_dictation") return new Promise<string>((resolve) => (finish = resolve));
    if (cmd === "end_dictation" && args.transcribe) finish("original");
  });
  expect(ipc.mock.calls.map(([cmd]) => cmd)).toEqual(["desktop_preferences"]);
  expect(dialog.text()).toContain(speech.endpoint + "/audio/transcriptions");
  expect(dialog.text()).toContain("speech-model");
  await primary();
  expect(ipc).toHaveBeenCalledWith("prepare_dictation", {
    target: preferences.voice,
    endpoint: speech.endpoint,
  });
  expect(dialog.text()).toContain("Recording");
  expect(ipc).not.toHaveBeenCalledWith("end_dictation", expect.anything());
  await primary();
  expect(ipc).toHaveBeenCalledWith("end_dictation", { id: "first", transcribe: true });
  expect(dialog.emitted("use")).toBeUndefined();
  await dialog.get("textarea").setValue("edited");
  await primary();
  expect(dialog.emitted("use")).toEqual([["edited"]]);
  expect(ipc.mock.calls.map(([cmd]) => cmd)).not.toContain("send_chat");
});

it("doesn't open the microphone if the account revision changed", async () => {
  const { dialog, ipc } = await voice(vi.fn(), 1);
  expect(dialog.get('[role="alert"]').text()).toContain("account changed");
  expect(dialog.find('[data-variant="brand"]').exists()).toBe(false);
  expect(ipc).toHaveBeenCalledTimes(1);
});

it("discards a late permission grant without recording", async () => {
  let finish!: (value: string) => void;
  const { dialog, primary, ipc } = await voice((cmd) => {
    if (cmd === "prepare_dictation") return new Promise<string>((resolve) => (finish = resolve));
  });
  await primary();
  await dialog.trigger("cancel");
  finish("late");
  await flushPromises();
  expect(ipc).toHaveBeenCalledWith("end_dictation", { id: "late", transcribe: false });
  expect(ipc).not.toHaveBeenCalledWith("record_dictation", expect.anything());
});

it("cancels the active request and ignores a transcript received after discard", async () => {
  let finish!: (value: string) => void;
  const { dialog, primary, ipc } = await voice((cmd) => {
    if (cmd === "prepare_dictation") return "grant";
    if (cmd === "record_dictation") return new Promise<string>((resolve) => (finish = resolve));
  });
  await primary();
  await primary();
  await dialog.trigger("cancel");
  expect(ipc).toHaveBeenLastCalledWith("end_dictation", { id: "grant", transcribe: false });
  finish("private text");
  await flushPromises();
  expect(dialog.emitted("use")).toBeUndefined();
  expect(dialog.find("textarea").exists()).toBe(false);
});

it.each(["No microphone found.", "Microphone access denied.", "Server offline."])(
  "keeps voice failure recoverable on %s",
  async (message) => {
    const { dialog, primary } = await voice((cmd) => {
      if (cmd === "prepare_dictation") return "session";
      if (cmd === "record_dictation") return Promise.reject(message);
    });
    await primary();
    expect(dialog.get('[role="alert"]').text()).toBe(message);
    expect(dialog.get('[data-variant="brand"]').text()).toContain("Start recording");
    expect(dialog.emitted("use")).toBeUndefined();
  },
);

it("handles conflicts, saves a replacement and allows disabling the shortcut", async () => {
  let active: string | null = null;
  mockIPC((cmd, args) => {
    if (cmd === "desktop_preferences") return desktop;
    if (cmd === "save_desktop_preferences") {
      const input = (args as unknown as Arguments).input;
      if (input.shortcut?.endsWith("Space")) return Promise.reject("Shortcut conflict");
      active = input.shortcut;
      return { ...desktop, preferences: input, active: !!active };
    }
  });
  const settings = mount(DesktopSettings, setup());
  await flushPromises();
  await settings.get("input[type=checkbox]").setValue(true);
  await settings.get("form").trigger("submit");
  await flushPromises();
  expect(settings.get('[role="alert"]').text()).toContain("conflict");
  await settings.get('[aria-label="Shortcut key"]').setValue("J");
  await settings.get("form").trigger("submit");
  await flushPromises();
  expect(active).toBe("CommandOrControl+Shift+J");
  expect(settings.get('[role="status"]').text()).toContain("Shortcut active");
  await settings.get("input[type=checkbox]").setValue(false);
  await settings.get("form").trigger("submit");
  await flushPromises();
  expect(active).toBeNull();
  expect(await settings.vm.canLeave()).toBe(true);
});

it("explains unsupported sessions and permits voice edits independently", async () => {
  mockIPC(() => ({ ...desktop, available: false }));
  const settings = mount(DesktopSettings, setup());
  await flushPromises();
  expect(settings.get('[role="alert"]').text()).toContain("unavailable");
  expect(settings.get("input[type=checkbox]").attributes("disabled")).toBeDefined();
  expect(settings.get('[aria-label="Transcription model"]').attributes("disabled")).toBeUndefined();
});
