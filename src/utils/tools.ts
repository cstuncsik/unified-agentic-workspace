import type { Action } from "../types/tools";
import type { Usage } from "../types/chat";

// Keep invisible formatting controls from disguising executable arguments
// or changing the apparent direction of an adjacent field in the review.
export function literal(value: string): string {
  return value.replace(
    /[\u061C\u200E\u200F\u202A-\u202E\u2066-\u2069]/g,
    (c) => "\\u" + c.charCodeAt(0).toString(16).padStart(4, "0"),
  );
}

export function toolJson(value: unknown) {
  return literal(JSON.stringify(value, null, 2));
}

// Only the engine’s validated delegation envelope gets a structured preview.
// Keep the complete portable transfer available below the preview.
export function delegated(call: Action) {
  if (call.name !== "delegate" || !call.canApprove) return;
  const args = call.arguments as {
    message: string;
    checkout?: string;
    agent?: { label: string; identity: string; program: string; args: string[] };
    request: { seconds: number; requests: number; goal: string };
    destinations: string[];
  };
  if (typeof args.message !== "string" || !args.request || !Array.isArray(args.destinations))
    return;
  return args;
}

export function findings(call: Action): { findings: string; usage: Usage } | undefined {
  if (!call.canApprove || (call.name !== "delegate" && call.name !== "handoff")) return;
  try {
    const data = call.name === "handoff" ? call.arguments : JSON.parse(call.result);
    if (typeof data?.findings === "string" && data.usage) return data;
  } catch {
    // Interrupted and denied delegations have a plain-text outcome.
  }
}
