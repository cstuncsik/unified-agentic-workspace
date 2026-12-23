import { shallowReactive } from "vue";
import type { Chat, Draft } from "../types/chat";
import { saveDraft } from "../api/chat";

// Only the visible chat, in-progress edits and live runs retain a snapshot.
export function chatSession(chat: Chat | null = null, draft = chat?.draft) {
  const state = shallowReactive({
    chat,
    text: draft?.text ?? "",
    review: draft?.review ?? false,
    selection: draft?.selection ?? "",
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
    queued = { text, review: state.review, selection: state.selection };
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
