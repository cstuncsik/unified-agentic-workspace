import type { Mode, Occurrence, Plan, Timing } from "../types/automation";

export const modes: Record<Mode, string> = {
  readOnly: "Read-only",
  ask: "Ask",
  preapproved: "Preapproved",
  unrestricted: "Unrestricted",
};

export const runStates: Record<Occurrence["status"], string> = {
  waiting: "Waiting",
  running: "Running",
  approval: "Needs approval",
  completed: "Completed",
  stopped: "Stopped",
  failed: "Failed",
  uncertain: "Outcome uncertain",
  skipped: "Skipped",
};

export function active(run: Occurrence) {
  return ["waiting", "running", "approval"].includes(run.status);
}

export const days = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
export const weekdays = [1, 2, 3, 4, 5];

export function repeat(timing: Timing) {
  if (timing.date !== null) return "Once";
  if (timing.weekdays.length === days.length) return "Daily";
  if (timing.weekdays.join() === weekdays.join()) return "Weekdays";
  return "Weekly";
}

export function when(timing: Timing) {
  const frequency =
    timing.date ||
    (repeat(timing) === "Weekly"
      ? timing.weekdays.map((day) => days[day - 1].slice(0, 3)).join(", ")
      : repeat(timing));
  return `${frequency} at ${timing.time} · ${timing.zone}`;
}

// Use the schedule’s wall clock even while travelling. The native time zone
// database can know names missing from the current webview’s Intl data.
export function stamp(epoch: number, zone: string) {
  const date = new Date(epoch * 1000);
  try {
    return date.toLocaleString([], {
      year: "numeric",
      month: "short",
      day: "numeric",
      hour: "2-digit",
      minute: "2-digit",
      timeZone: zone,
      timeZoneName: "short",
    });
  } catch {
    return date.toISOString();
  }
}

export function newPlan(): Plan {
  return {
    name: "",
    prompt: "",
    timing: {
      zone: Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC",
      time: "08:00",
      date: null,
      weekdays: [...weekdays],
      skipMissed: false,
    },
    notification: { enabled: false, quietStart: null, quietEnd: null },
    chatId: null,
    append: false,
    accountId: "",
    revision: 0,
    model: "",
    agent: null,
    tools: {
      mcp: false,
      delegate: false,
      searchId: null,
      limits: { seconds: 300, requests: 12, concurrency: 3, depth: 2, children: 6, spendUsd: null },
    },
    mode: "readOnly",
    sources: [],
    artifact: null,
    rules: [],
  };
}
