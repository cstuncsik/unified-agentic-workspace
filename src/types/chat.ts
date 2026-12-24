import type { Action, Activity, Budget, RunOptions, ToolReview } from "./tools";
import type { Provider } from "../stores/providers";
import type { ArtifactRef } from "./artifact";

export interface Usage {
  input: number | null;
  output: number | null;
  estimated: boolean;
  inputEstimated: boolean;
  outputEstimated: boolean;
  cost: number | null;
  priceDate: string | null;
}

export interface Destination {
  accountId: string;
  accountName: string;
  revision: number;
  provider: Provider;
  endpoint: string;
  model: string;
  reasoning: string | null;
}

export interface Turn extends Destination {
  parentRunId?: string | null;
  parentChatId?: string | null;
  budget?: Budget | null;
  calls?: Action[];
  activity?: Activity | null;
  sources: {
    label: string;
    kind: string;
    version: number;
    artifactId?: string;
    sourceId?: string;
  }[];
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
  checkoutId?: string | null;
  activity?: Activity | null;
  projectId: string | null;
  temporary: boolean;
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
  artifact?: ArtifactRef;
  tools?: RunOptions;
  preserveDraft?: boolean;
  fresh?: boolean;
  freshFrom?: string | null;
  freshReplace?: string | null;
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

export interface ContextPart {
  id: string;
  role: "user" | "assistant" | "system";
  content: string;
  version: number;
  kind:
    | "history"
    | "instructions"
    | "memory"
    | "file"
    | "passage"
    | "tool"
    | "artifact"
    | "delegatedArtifact";
  label: string;
  bytes: number;
  image: string | null;
  imageBytes: number;
  issue: string | null;
}

export interface Review extends Destination {
  delegatedPrompt?: { runId: string; source: { label: string; version: number } };
  tools?: ToolReview | null;
  projectName: string | null;
  history: ContextPart[];
  bytes: number;
  limit: number;
  imageBytes: number;
  imageLimit: number;
  excluded: string[];
  prompt: string;
}

export type Update = Chat | { runId: string; text: string };
