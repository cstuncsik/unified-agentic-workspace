import { shallowReactive } from "vue";
import type { Chat, Draft } from "../types/chat";
import type { Limits } from "../types/tools";
import { saveDraft } from "../api/chat";

// The draft's opaque selection used to contain only the model key. Store
// numeric limits with it, never a server, tool choice or permission.
const limited = "limits-v1:";
function readSelection(value: string): { selection: string; limits?: Limits } {
  if (!value.startsWith(limited)) return { selection: value };
  try {
    const { selection, limits } = JSON.parse(value.slice(limited.length));
    if (
      typeof selection === "string" &&
      [limits.seconds, limits.requests, limits.concurrency, limits.children, limits.depth].every(
        Number.isSafeInteger,
      ) &&
      (limits.spendUsd === null || Number.isFinite(limits.spendUsd))
    )
      return { selection, limits };
  } catch {
    // Fail closed if the stored selection is damaged.
  }
  throw "Couldn’t restore the limits saved with this draft.";
}

// Only the visible chat, in-progress edits and live runs retain a snapshot.
export function chatSession(chat: Chat | null = null, draft = chat?.draft) {
  const state = shallowReactive({
    chat,
    text: draft?.text ?? "",
    review: draft?.review ?? false,
    ...readSelection(draft?.selection ?? ""),
    editing: null as { runId: string; text: string; selection: string } | null,
    error: "",
    recoveryError: "",
    stopping: false,
  });

  // Start immediately. If typing outpaces SQLite, coalesce intermediate
  // keystrokes, keeping one writer per draft and flushing before navigation.
  let writing: Promise<void> | undefined;
  let queued: Draft | undefined;
  const failed = "Couldn’t save the draft. Check your storage and try again.";

  function write() {
    if (!queued || writing) return;
    const next = queued;
    queued = undefined;
    writing = saveDraft(state.chat?.id ?? null, next)
      .catch(() => {
        state.error = failed;
        queued ??= next;
      })
      .finally(() => {
        writing = undefined;
        if (queued !== next) write();
      });
  }

  function setDraft(text: string, review = state.review) {
    state.text = text;
    state.review = Boolean(text && review);
    const selection = state.editing?.selection ?? state.selection;
    queued = {
      text,
      review: state.review,
      selection:
        text && state.limits
          ? limited + JSON.stringify({ selection, limits: state.limits })
          : selection,
    };
    write();
  }

  async function flush() {
    write();
    while (writing) await writing;
    if (queued) throw failed;
  }

  return { state, setDraft, flush };
}
export type ChatSession = ReturnType<typeof chatSession>;
