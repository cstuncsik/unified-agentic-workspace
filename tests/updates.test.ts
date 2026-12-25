/// <reference types="vitest/jsdom" />
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import type { Channel } from "@tauri-apps/api/core";
import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils";
import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { useUpdater } from "../src/composables/useUpdater";
import { useChatStore } from "../src/stores/chat";
import { useArtifactsStore } from "../src/stores/artifacts";
import UpdateSettings from "../src/components/UpdateSettings.vue";
import UpdateBanner from "../src/components/UpdateBanner.vue";
import { readFileSync } from "node:fs";
const css = readFileSync("src/shell.css", "utf8");

enableAutoUnmount(afterEach);
const build = {
  version: "1.0.0-rc.1",
  enabled: true,
  channel: "preview",
  dataRoot: "/example/io.n8n.uaw",
};
const offer = { version: "1.0.0-rc.2", notes: 'Fixes <a href="file:///test">offline checks</a>' };
beforeEach(() => {
  setActivePinia(createPinia());
  vi.stubGlobal("localStorage", jsdom.window.localStorage);
  localStorage.clear();
});
afterEach(() => {
  clearMocks();
  vi.unstubAllGlobals();
});

it("shows legacy data and avoids all network checks on a rehearsal build", async () => {
  const calls: string[] = [];
  mockIPC((cmd) => {
    calls.push(cmd);
    return { ...build, enabled: false };
  });
  const updates = useUpdater();
  await updates.startup();
  expect(calls).toEqual([]);
  const panel = mount(UpdateSettings, { props: { unsaved: false } });
  await flushPromises();
  expect(panel.text()).toContain(build.dataRoot);
  const guidance = panel.get('section[tabindex="0"]');
  expect(guidance.attributes("aria-labelledby")).toBe(guidance.get("h4").attributes("id"));
  expect(guidance.attributes("aria-describedby")).toBe(guidance.get("p").attributes("id"));
  expect(panel.find("button").exists()).toBe(false);
  await updates.checkForUpdate();
  expect(calls).toEqual(["update_status"]);
});

it("checks only after channel-specific opt in and never interprets release markup", async () => {
  const calls: string[] = [];
  mockIPC((cmd) => {
    calls.push(cmd);
    return cmd === "update_status" ? build : offer;
  });
  const panel = mount(UpdateSettings, { props: { unsaved: true } });
  const banner = mount(UpdateBanner);
  await flushPromises();
  localStorage.setItem("uaw.v1.updateChecks", "stable");
  const updates = useUpdater();
  await updates.startup();
  expect(calls).not.toContain("check_update");
  await panel.get("input").setValue(true);
  await updates.startup();
  await flushPromises();
  expect(calls.filter((c) => c === "check_update")).toHaveLength(1);
  expect(panel.get("pre").text()).toBe(offer.notes);
  expect(panel.find("a").exists()).toBe(false);
  expect(panel.get('[data-testid="install-update"]').attributes("disabled")).toBeDefined();
  expect(banner.get('[role="status"]').text()).toContain(offer.version);
  await banner.get('[aria-label="Dismiss update"]').trigger("click");
  expect(banner.find('[role="status"]').exists()).toBe(false);
  expect(calls).not.toContain("install_update");
});

it("clears stale offers, reports failure and recovers on the next check", async () => {
  const updates = useUpdater();
  const panel = mount(UpdateSettings, { props: { unsaved: false } });
  mockIPC((cmd) => (cmd === "check_update" ? offer : build));
  await updates.load();
  await updates.checkForUpdate();
  expect(updates.available).toEqual(offer);
  mockIPC(() => {
    throw "Update unavailable";
  });
  await updates.checkForUpdate();
  expect(updates.available).toBeUndefined();
  expect(panel.get('[role="alert"]').text()).toContain("unavailable");
  mockIPC(() => null);
  await updates.checkForUpdate();
  expect(panel.get('[role="status"]').text()).toContain("latest");
  expect(panel.find('[role="alert"]').exists()).toBe(false);
});

it("won’t restart over failed drafts, edits, pending reviews or artifact saves", async () => {
  const updates = useUpdater();
  updates.available = offer;
  const chat = useChatStore();
  const calls: string[] = [];
  mockIPC((cmd) => {
    calls.push(cmd);
    throw "Full disk";
  });
  chat.draft = "private draft";
  await updates.installAndRestart();
  expect(chat.draft).toBe("private draft");
  expect(updates.error).toContain("draft");
  chat.artifact = { artifactId: "a", revisionId: "r", title: "Unsaved", number: 1 };
  await updates.installAndRestart();
  expect(updates.error).toContain("attachments");
  chat.artifact = null;
  mockIPC((cmd) => calls.push(cmd));
  useArtifactsStore().start();
  await updates.installAndRestart();
  expect(updates.error).toContain("artifact");
  expect(calls).not.toContain("install_update");
  expect(updates.installing).toBe(false);
});

it("reports download progress and allows recovery after a rejected installation", async () => {
  let finish!: () => void;
  const versions: string[] = [];
  mockIPC((cmd, args) => {
    if (cmd === "update_status") return build;
    if (cmd === "check_update") return offer;
    const { version, progress } = args as {
      version: string;
      progress: Channel<{ received: number; total: number }>;
    };
    versions.push(version);
    progress.onmessage({ received: 12, total: 50 });
    return new Promise<void>((_, reject) => {
      finish = () => reject("Update verification failed");
    });
  });
  const updates = useUpdater();
  const panel = mount(UpdateSettings, { props: { unsaved: false } });
  await flushPromises();
  await updates.checkForUpdate();
  const installing = updates.installAndRestart();
  await flushPromises();
  expect(panel.get("progress").attributes("value")).toBe("12");
  await updates.installAndRestart();
  finish();
  await installing;
  expect(panel.find("progress").exists()).toBe(false);
  expect(updates.error).toContain("verification");
  expect(versions).toEqual([offer.version]);
  mockIPC(() => null);
  await updates.installAndRestart();
  expect(panel.get('[role="status"]').text()).toContain("Restarting");
});

// Sample normal-sized shell text and keyboard focus against both major
// surfaces using the WCAG sRGB luminance equation. Native rendering is separate.
function luminance(hex: string) {
  const [r, g, b] = hex
    .slice(1)
    .match(/../g)!
    .map((pair) => {
      const n = parseInt(pair, 16) / 255;
      return n <= 0.04045 ? n / 12.92 : ((n + 0.055) / 1.055) ** 2.4;
    });
  return r * 0.2126 + g * 0.7152 + b * 0.0722;
}
it.each(["light", "dark"])("checks %s shell text, captions, links and focus contrast", (theme) => {
  const color = (name: string) =>
    css.split("--re-rn-" + theme + "-" + name + ": ")[1].split(";")[0];
  const accent = css.match(/--accent: light-dark\((#\w+), (#\w+)\)/)![theme === "light" ? 1 : 2];
  for (const bg of [color("bg"), color("bg-subtle"), color("bg-muted")]) {
    for (const fg of [color("text"), color("text-muted"), color("text-subtle"), accent]) {
      const [a, b] = [luminance(bg), luminance(fg)].sort((a, b) => a - b);
      expect((b + 0.05) / (a + 0.05), fg + " over " + bg).toBeGreaterThanOrEqual(4.5);
    }
  }
});
