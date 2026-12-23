import { invoke } from "@tauri-apps/api/core";

export interface Checkout {
  id: string;
  path: string;
  branch: string | null;
  repository: string;
  kind: "primary" | "user" | "managed";
  common: string;
  gitDir: string;
  identity: string;
}

export interface Entry {
  checkout: Checkout;
  references: number;
  ownership: { busy: boolean; recovery: string | null };
  missing: boolean;
}

export interface Workspace {
  selected: string | null;
  entries: Entry[];
  warning: string | null;
  inspection: { status: string; patch: string | null; branches: Branch[] } | null;
}

interface Branch {
  name: string;
  tip: string;
}
export type Scope = { chat: string } | { project: string };
export type Change =
  | { type: "attach"; path: string }
  | { type: "choose"; id: string }
  | { type: "detach" }
  | { type: "create"; base: Branch; name: string }
  | { type: "remove"; id: string; path: string; branch: string }
  | { type: "recover"; id: string; token: string };

export const workspace = (scope: Scope, inspect = false, diff = false) =>
  invoke<Workspace>("workspace", { scope, inspect, diff });

export const changeCheckout = (scope: Scope, expected: string | null, change: Change) =>
  invoke<void>("change_checkout", { scope, expected, change });
