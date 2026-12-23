import type { Provider } from "../stores/providers";

export interface Usage {
  input: number | null;
  output: number | null;
  estimated: boolean;
  inputEstimated: boolean;
  outputEstimated: boolean;
  cost: number | null;
  priceDate: string | null;
}

interface Destination {
  accountId: string;
  accountName: string;
  revision: number;
  provider: Provider;
  endpoint: string;
  model: string;
  reasoning: string | null;
}

export interface Turn extends Destination {
  inherited: boolean;
  promptOnly: boolean;
  promptExcluded: boolean;
  replyExcluded: boolean;
  runId: string;
  prompt: string;
  text: string;
  status: "pending" | "streaming" | "completed" | "stopped" | "failed" | "interrupted";
  error: string | null;
  variants: string[];
  usage: Usage;
}

export interface Draft {
  text: string;
  selection: string;
  review: boolean;
}

export interface Chat {
  id: string;
  draft: Draft;
  turns: Turn[];
  usage: Usage;
}

export interface RecentChat {
  id: string;
  preview: string;
  parentId: string | null;
  relation: "root" | "child" | "fork";
  forkPoint: string | null;
  starred: boolean;
  archived: boolean;
  expanded: boolean;
  selected: boolean;
  status: Turn["status"] | null;
}

export interface SearchHit {
  id: string;
  snippet: string;
  runId: string | null;
}

export type ChatChange =
  | { kind: "rename"; title: string }
  | { kind: "star" | "archive" | "expand"; value: boolean }
  | { kind: "delete" };

export interface Send {
  preserveDraft?: boolean;
  freshFrom?: string | null;
  reviewDraft: boolean;
  chatId: string | null;
  head: string | null;
  replace: string | null;
  prompt: string;
  accountId: string;
  revision: number;
  model: string;
  reasoning: string | null;
}

export interface Review extends Destination {
  history: { id: string; role: "user" | "assistant"; content: string }[];
  prompt: string;
}

export type Update = Chat | { runId: string; text: string };
