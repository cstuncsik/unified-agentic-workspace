import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils";
import { createPinia } from "pinia";
import { afterEach, expect, it, vi } from "vitest";
import GithubSettings from "../src/components/github/GithubSettings.vue";
import PullBadge from "../src/components/github/PullBadge.vue";
import PullRequestLink from "../src/components/github/PullRequestLink.vue";
import { useGithub } from "../src/stores/github";
import type { Pull } from "../src/api/github";

const updated = "2026-12-18T16:32:00Z";
const pull: Pull = {
  repository: "uaw/showcase",
  number: 42,
  state: "draft",
  title: "<img src=bad> Add notes",
  head: "a".repeat(40),
  updated,
  checks: { label: "3 passed", updated },
  reviews: { label: "1 approved", updated },
};
const linked = { login: "ana", pulls: { c: pull } };
const props = { chatId: "c", checkoutId: "worktree" };

enableAutoUnmount(afterEach);
afterEach(() => {
  clearMocks();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

it.each(["draft", "open", "closed", "merged"])(
  "shows %s, accessible dated status on hover and focus, and opens by checked identity",
  async (state) => {
    const ipc = vi.fn((cmd: string) => (cmd === "github_status" ? linked : { ...pull, state }));
    mockIPC(ipc);
    const wrapper = mount(PullBadge, {
      attachTo: document.body,
      props,
      global: { plugins: [createPinia()] },
    });
    await flushPromises();
    const button = wrapper.get("button");
    expect(button.attributes("aria-label")).toContain(`${state} pull request #42`);
    expect(button.attributes("data-state")).toBe(state);
    for (const action of ["mouseenter", "focus"]) {
      await button.trigger(action);
      const tip = document.querySelector("[role='tooltip']")!;
      expect(tip.id).toBe(button.attributes("aria-describedby"));
      expect(tip.textContent).toContain("1 approved");
      expect(tip.textContent).toContain("3 passed");
      expect(tip.textContent).toContain("2026");
      expect(tip.textContent).toContain("aaaaaaaa");
      expect(tip.querySelector("img")).toBeNull();
      expect(tip.textContent).toContain("<img src=bad>");
      await button.trigger("keydown.esc");
      expect(document.querySelector("[role=tooltip]")).toBeNull();
    }
    await button.trigger("click");
    expect(ipc).toHaveBeenCalledWith("open_github", {
      chatId: "c",
      repository: "uaw/showcase",
      number: 42,
    });
  },
);

it("observes visible rows only, backs off offline, revalidates on focus and drops subscriptions on unmount", async () => {
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval", "Date"] });
  let observe!: (entries: { isIntersecting: boolean }[]) => void;
  vi.stubGlobal(
    "IntersectionObserver",
    class {
      constructor(callback: typeof observe) {
        observe = callback;
      }
      observe() {}
      disconnect() {}
    },
  );
  const ipc = vi.fn((cmd: string) => {
    if (cmd === "github_status") return linked;
    throw "Offline. Couldn’t reach GitHub.";
  });
  mockIPC(ipc);
  const wrapper = mount(PullBadge, { props, global: { plugins: [createPinia()] } });
  expect(ipc).not.toHaveBeenCalled();
  observe([{ isIntersecting: true }]);
  await flushPromises();
  expect(ipc).toHaveBeenCalledTimes(2);
  await wrapper.get("button").trigger("focus");
  expect(document.querySelector("[role=tooltip]")?.textContent).toContain("Offline");
  await vi.advanceTimersByTimeAsync(60_000);
  expect(ipc).toHaveBeenCalledTimes(2);
  await vi.advanceTimersByTimeAsync(60_000);
  expect(ipc).toHaveBeenCalledTimes(3);
  window.dispatchEvent(new Event("focus"));
  await flushPromises();
  expect(ipc).toHaveBeenCalledTimes(4);
  wrapper.unmount();
  window.dispatchEvent(new Event("focus"));
  expect(ipc).toHaveBeenCalledTimes(4);
});

it("refreshes reviews independently when checks fail, allows manual association and discards stale completions", async () => {
  let resolve!: (value: Pull) => void;
  const ipc = vi.fn((cmd: string, args: any) => {
    if (cmd === "github_status") return linked;
    if (args.checkoutId === "other") return Promise.reject("No matching pull request.");
    if (args.part === "checks") return Promise.reject("Unauthorized.");
    if (cmd === "link_github")
      return new Promise<Pull>((done) => {
        resolve = done;
      });
    return pull;
  });
  mockIPC(ipc);
  const pinia = createPinia();
  const wrapper = mount(PullRequestLink, { props, global: { plugins: [pinia] } });
  await flushPromises();
  expect(wrapper.text()).toContain("Unauthorized");
  expect(ipc).toHaveBeenLastCalledWith("refresh_github", { ...props, part: "reviews" });
  ipc.mockClear();
  await wrapper.get('[aria-label="Refresh reviews"]').trigger("click");
  await flushPromises();
  expect(ipc).toHaveBeenCalledTimes(1);
  expect(ipc).toHaveBeenCalledWith("refresh_github", { ...props, part: "reviews" });
  await wrapper.get('[aria-expanded="false"]').trigger("click");
  const url = "https://github.com/uaw/showcase/pull/45";
  await wrapper.get("input").setValue(url);
  await wrapper.get("form").trigger("submit");
  expect(ipc).toHaveBeenCalledWith("link_github", { ...props, url });
  await wrapper.setProps({ checkoutId: "other" });
  resolve({ ...pull, number: 45 });
  await flushPromises();
  expect(useGithub(pinia).rows.c.pull).toBeUndefined();
  expect(wrapper.text()).toContain("No matching");
});

it("does no external lookup until the user explicitly connects and drops private details on disconnect", async () => {
  const ipc = vi.fn((cmd: string) =>
    cmd === "github_status" ? { login: null, pulls: {} } : cmd === "connect_github" ? "ana" : pull,
  );
  mockIPC(ipc);
  const global = { plugins: [createPinia()] };
  const settings = mount(GithubSettings, { global });
  const badge = mount(PullBadge, { props, global });
  await flushPromises();
  expect(ipc.mock.calls.map(([cmd]) => cmd)).toEqual(["github_status"]);
  await settings.get("input").setValue("dummy-token");
  await settings.get("form").trigger("submit");
  await flushPromises();
  expect(settings.text()).toContain("Connected as ana");
  expect(badge.find("button").exists()).toBe(true);
  expect(JSON.stringify(global.plugins[0].state.value)).not.toContain("dummy-token");
  await settings.get("form").trigger("submit");
  await flushPromises();
  expect(badge.find("button").exists()).toBe(false);
  expect(ipc).toHaveBeenLastCalledWith("disconnect_github", {});
});

it("deduplicates visible PRs and backs off a failing endpoint without delaying other fields", async () => {
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval", "Date"] });
  const parts: string[] = [];
  mockIPC((cmd, args) => {
    if (cmd === "github_status") return { login: "ana", pulls: { c: pull, d: pull } };
    const part = String((args as Record<string, string>).part);
    parts.push(part);
    if (part === "reviews") throw "Unauthorized.";
    return pull;
  });
  const global = { plugins: [createPinia()] };
  mount(PullBadge, { global, props });
  mount(PullBadge, { global, props: { ...props, chatId: "d" } });
  await flushPromises();
  expect(parts).toEqual(["pull", "checks", "reviews"]);
  parts.length = 0;
  await vi.advanceTimersByTimeAsync(60_000);
  expect(parts).toEqual(["pull", "checks"]);
  expect(useGithub(global.plugins[0]).rows.d.errors.reviews).toContain("Unauthorized");
  parts.length = 0;
  await vi.advanceTimersByTimeAsync(60_000);
  expect(parts).toEqual(["pull", "checks", "reviews"]);
});
