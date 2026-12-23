import { Channel, invoke } from "@tauri-apps/api/core";
import { defineStore } from "pinia";
import { reactive } from "vue";

interface Plan {
  id: string;
  label: string;
  identity: string;
  program: string;
  args: string[];
  version: string;
  method: string;
  fingerprint: string;
}
export interface Inspection {
  plan: Plan;
  path: string;
  settings: string[];
  snapshot: string;
}
export interface Report {
  inspected: Inspection;
  headless: boolean;
  structured: boolean;
  restricted: boolean;
  cancellation: boolean;
  resume: boolean;
  limitation: string;
}
type Event = "waiting" | "running" | { output: number[] };
type Write = (data: Uint8Array) => void;

export function inspect(chat: string, id: string) {
  return invoke<Inspection>("inspect_agent", { chat, id });
}
export function probe(chat: string, inspection: Inspection, trusted: boolean) {
  return invoke<Report>("probe_agent", { chat, inspection, trusted });
}

export const useAgents = defineStore("terminals", () => {
  // The terminal stays attached when the inspector closes. Keep only a bounded
  // screen buffer outside reactive state, clear it when the process exits.
  const screens = new Map<string, { chunks: Uint8Array[]; bytes: number; write?: Write }>();
  const sessions = reactive<
    Record<
      string,
      { status: "starting" | "waiting" | "running" | "stopping"; label: string; path: string }
    >
  >({});
  const errors = reactive<Record<string, string>>({});

  function attach(chat: string, write: Write) {
    const screen = screens.get(chat);
    if (!screen) return;
    screen.chunks.forEach(write);
    screen.write = write;
    return () => {
      if (screen.write === write) screen.write = undefined;
    };
  }

  async function launch(chat: string, inspection: Inspection, consent: boolean) {
    if (!consent || sessions[chat]) return;
    errors[chat] = "";
    sessions[chat] = { status: "starting", label: inspection.plan.label, path: inspection.path };
    const screen: { chunks: Uint8Array[]; bytes: number; write?: Write } = { chunks: [], bytes: 0 };
    screens.set(chat, screen);
    const channel = new Channel<Event>();
    channel.onmessage = (message) => {
      const session = sessions[chat];
      if (!session || screens.get(chat) !== screen) return;
      if (typeof message === "string") {
        if (session.status !== "stopping") session.status = message;
        return;
      }
      const bytes = new Uint8Array(message.output);
      screen.write?.(bytes);
      screen.chunks.push(bytes);
      screen.bytes += bytes.length;
      while (screen.bytes > 65536 || screen.chunks.length > 512) {
        screen.bytes -= screen.chunks.shift()!.length;
      }
    };
    try {
      await invoke("start_terminal", { chat, inspection, consent, channel });
    } catch (e) {
      errors[chat] = typeof e === "string" ? e : "Terminal unavailable. Check the installation.";
    } finally {
      screens.delete(chat);
      delete sessions[chat];
    }
  }
  async function stop(chat: string) {
    const session = sessions[chat];
    if (!session) return;
    const previous = session.status;
    session.status = "stopping";
    try {
      await invoke("stop_terminal", { chat });
    } catch {
      if (sessions[chat] === session) {
        session.status = previous;
        errors[chat] = "Couldn’t stop the terminal. Check its status and try again.";
      }
    }
  }
  return { sessions, errors, launch, attach, stop };
});
