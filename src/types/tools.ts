/** Public metadata only. Secrets travel directly from the editor to the OS keychain. */
export interface Server {
  endpoint: string;
  args: string[];
  env: Record<string, string>;
  secretEnv: string | null;
}

export interface Tool {
  name: string;
  description: string;
  schema: object;
}

export type Permission = "off" | "ask" | "readOnly" | "preapproved";

export interface DiscoveredTool extends Tool {
  fingerprint: string;
  readOnly: boolean;
  permission: Permission;
  arguments: object | null;
}

export interface Integration {
  id: string;
  revision: number;
  name: string;
  kind: "mcp" | "search";
  server: Server;
  hasKey: boolean;
  protocol: string;
  tools: DiscoveredTool[];
}

export interface Limits {
  seconds: number;
  requests: number;
  concurrency: number;
  depth: number;
  children: number;
  spendUsd: number | null;
}

export interface RunOptions {
  coding?: {
    checkout: string;
    mode: "inspect" | "edit" | "execute";
    alternate: string | null;
    agent: string | null;
  };
  searchId: string | null;
  mcp: boolean;
  delegate: boolean;
  limits: Limits;
}

export interface ToolReview {
  options: RunOptions;
  definitions: Tool[];
  destinations: string[];
  policy: number;
}

export interface Budget {
  limits: Limits;
  requestLimit?: number;
  seconds?: number;
  requests: number;
  children: number;
  depth: number;
  deadline: string;
  reservedUsd: number;
}

export interface Action {
  id: string;
  name: string;
  label: string;
  destination: string;
  scope: string;
  arguments: object;
  status:
    | "approval"
    | "waiting"
    | "denied"
    | "running"
    | "completed"
    | "failed"
    | "stopped"
    | "uncertain"
    | "expired";
  result: string;
  citations: { url: string; title: string }[];
  childChatId: string | null;
  childRunId: string | null;
  canApprove: boolean;
  policy: number;
}

export type Activity = "writer" | "waiting" | "approval" | "running";
