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
  runId: string;
  prompt: string;
  text: string;
  status: "pending" | "streaming" | "completed" | "stopped" | "failed" | "interrupted";
  error: string | null;
  variants: string[];
  usage: Usage;
}

export interface Chat {
  id: string;
  turns: Turn[];
  usage: Usage;
}

export interface RecentChat {
  id: string;
  preview: string;
}

export interface Send {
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
