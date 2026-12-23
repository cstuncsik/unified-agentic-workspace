import { defineStore } from "pinia";
import { reactive, ref } from "vue";
import * as api from "../api/github";
import type { Part, Pull } from "../api/github";

interface Row {
  checkout: string;
  pull?: Pull;
  busy: boolean;
  errors: Partial<Record<Part | "open" | "link", string>>;
  due: number;
  backoff: Partial<Record<Part, { minutes: number; until: number }>>;
}

const minute = 60_000;
const message = (e: unknown) => (typeof e === "string" ? e : "Couldn’t reach GitHub.");
const same = (a: Pull | undefined, b: Pull) =>
  a?.repository === b.repository && a.number === b.number;

export const useGithub = defineStore("github", () => {
  const login = ref<string | null>(null);
  const rows = reactive<Record<string, Row>>({});
  const visible = new Map<string, number>();
  const error = ref("");
  let timer: number | undefined;
  let ready: Promise<void> | undefined;
  let epoch = 0;
  let polling = 0;
  let cache: Record<string, Pull> = {};

  function load() {
    const request = epoch;
    return (ready ??= api
      .status()
      .then((status) => {
        if (request !== epoch) return;
        login.value = status.login;
        cache = status.pulls;
        for (const [chat, row] of Object.entries(rows)) row.pull = cache[chat];
      })
      .catch(() => {
        error.value = "Couldn’t read GitHub settings.";
        ready = undefined;
      }));
  }

  async function configure(token?: string) {
    error.value = "";
    try {
      if (token) login.value = await api.connect(token);
      else {
        await api.disconnect();
        login.value = null;
      }
      ++epoch;
      cache = {};
      for (const [id, row] of Object.entries(rows)) rows[id] = empty(row.checkout);
      poll(true);
      return true;
    } catch (e) {
      error.value = message(e);
      return false;
    }
  }

  function empty(checkout: string): Row {
    return { checkout, busy: false, errors: {}, due: 0, backoff: {} };
  }

  function observe(chat: string, checkout: string) {
    if (rows[chat]?.checkout !== checkout) {
      if (rows[chat]) delete cache[chat];
      rows[chat] = { ...empty(checkout), pull: cache[chat] };
    }
    visible.set(chat, (visible.get(chat) ?? 0) + 1);
    if (!timer) {
      timer = window.setInterval(() => poll(), 10_000);
      window.addEventListener("focus", focus);
      document.addEventListener("visibilitychange", focus);
    }
    void load().then(() => poll());
    return () => {
      const count = (visible.get(chat) ?? 1) - 1;
      if (count) visible.set(chat, count);
      else visible.delete(chat);
      if (!visible.size) {
        clearInterval(timer);
        timer = undefined;
        window.removeEventListener("focus", focus);
        document.removeEventListener("visibilitychange", focus);
      }
    };
  }

  function focus() {
    poll(true);
  }
  function poll(force = false) {
    if (!login.value || document.hidden) return;
    const seen = new Set<string>();
    for (const id of visible.keys()) {
      const row = rows[id];
      if (row.pull) {
        const key = row.pull.repository + "#" + row.pull.number;
        if (seen.has(key)) continue;
        seen.add(key);
      }
      if (force) row.due = 0;
      if (row.busy || row.due > Date.now() || polling >= 3) continue;
      ++polling;
      void refresh(id, undefined, undefined, !force).finally(() => {
        --polling;
        poll();
      });
    }
  }

  async function refresh(chat: string, part?: Part, url?: string, automatic = false) {
    const row = rows[chat];
    if (!row || row.busy || !login.value) return false;
    const current = () => rows[chat] === row;
    row.busy = true;
    delete row.errors.open;
    delete row.errors.link;
    const request = async (kind: Part) => {
      const retry = row.backoff[kind];
      if (automatic && retry && retry.until > Date.now()) return false;
      try {
        const next =
          url && kind === "pull"
            ? await api.link(chat, row.checkout, url)
            : await api.refresh(chat, row.checkout, kind);
        if (!current()) return false;
        for (const [id, other] of Object.entries(rows)) {
          if (id !== chat && !same(other.pull, next)) continue;
          if (!same(other.pull, next) || other.pull?.head !== next.head) {
            other.errors = {};
            other.backoff = {};
          }
          cache[id] = other.pull = next;
          delete other.errors[kind];
          delete other.backoff[kind];
        }
        return true;
      } catch (e) {
        if (!current()) return false;
        if (url && kind === "pull") {
          row.errors.link = message(e);
          return false;
        }
        const minutes = Math.min(16, 2 * (retry?.minutes ?? 1));
        for (const other of Object.values(rows)) {
          if (other !== row && (!row.pull || !same(other.pull, row.pull))) continue;
          other.errors[kind] = message(e);
          other.backoff[kind] = { minutes, until: Date.now() + minutes * minute };
        }
        return false;
      }
    };
    const ok = await request(part ?? "pull");
    // Separate reads and cache timestamps. An unavailable Checks API must not
    // prevent a successful review update, or replace it with an older value.
    if (ok && !part && current()) {
      await request("checks");
      if (current()) await request("reviews");
    }
    row.busy = false;
    if (!part) row.due = row.backoff.pull?.until ?? Date.now() + minute;
    return ok;
  }

  async function open(id: string) {
    const row = rows[id];
    if (!row?.pull) return;
    delete row.errors.open;
    try {
      await api.open(id, row.pull);
    } catch (e) {
      row.errors.open = message(e);
    }
  }
  return { rows, login, error, load, configure, observe, refresh, open };
});
