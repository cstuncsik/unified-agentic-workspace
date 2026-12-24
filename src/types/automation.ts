import type { ArtifactRef } from "./artifact";
import type { Usage } from "./chat";
import type { Action, RunOptions } from "./tools";

export interface Timing {
  zone: string;
  time: string;
  date: string | null;
  weekdays: number[];
  skipMissed: boolean;
}

export type Mode = "readOnly" | "ask" | "preapproved" | "unrestricted";
export interface Plan {
  name: string;
  prompt: string;
  timing: Timing;
  notification: { enabled: boolean; quietStart: string | null; quietEnd: string | null };
  chatId: string | null;
  append: boolean;
  accountId: string;
  revision: number;
  model: string;
  agent: string | null;
  tools: RunOptions;
  mode: Mode;
  sources: string[];
  artifact: ArtifactRef | null;
  rules: { tool: string; argumentsText: string }[];
}

export interface Schedule {
  id: string;
  version: number;
  plan: Plan;
  state: "enabled" | "paused" | "disabled" | "finished";
  next: number | null;
}

export interface Occurrence {
  id: string;
  scheduleId: string;
  version: number;
  mode: Mode;
  kind: "scheduled" | "manual" | "retry";
  status:
    | "waiting"
    | "running"
    | "approval"
    | "completed"
    | "stopped"
    | "failed"
    | "uncertain"
    | "skipped";
  due: number;
  missed: number;
  started: number | null;
  finished: number | null;
  chatId: string | null;
  error: string | null;
  output: string;
  usage: Usage | null;
  actions: Action[];
  stopRequested: boolean;
}

export interface Automations {
  scheduler: string;
  schedules: Schedule[];
  runs: Occurrence[];
}

export type AutomationAction = "pause" | "resume" | "disable" | "run" | "retry" | "stop";
